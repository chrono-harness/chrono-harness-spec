//! Decide within the caller's explicit finite scope. Never executes a proposed action.
use crate::catalog::Result;
use crate::catalog_policy::{self, Premise, TableDecision};
use crate::evidence::{self, file, name};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(clap::Args)]
#[group(id = "decision")]
pub struct Options {
    #[arg(long)]
    case: PathBuf,
    /// Comparable cost window from the host.
    #[arg(long)]
    window: PathBuf,
    #[command(flatten)]
    evidence: evidence::Options,
}

// verus-boundary 17233f7acec5fabcfb86c0b3aea97da341da69abb9b618d065936a95e938601a Supplies the JSON rules field and both native policy evaluators to select_case and serializes the assessment.
pub fn query(catalogs: &mut crate::catalog::Catalogs<'_>, opts: &Options) -> Result<Value> {
    let assessment = evidence::query(catalogs, &opts.evidence)?;
    let case = file(&opts.case)?;
    let window = file(&opts.window)?;
    let mut answer = catalog_policy::select_case(
        case.get("rules").is_some(),
        || joint(&case, &window, &assessment),
        || {
            let mut comparison = decide(&case, &window, &assessment["claims"], false)?;
            comparison["scope_source"] = json!("caller-table");
            Ok(comparison)
        },
    )?;
    answer["assessment"] = assessment;
    Ok(answer)
}

// verus-boundary 085f554b7d9b91ae79eac94ebf031e3c1d505fec7055b4bd1b3ae10d4372bef9 Decode JSON claims, risks and costs, map names to first_rule slots, enumerate outcomes and format the joint report.
fn joint(case: &Value, window: &Value, assessment: &Value) -> Result<Value> {
    let goal = name(case, "goal")?;
    let owner = name(case, "owner")?;
    let scope = name(case, "scope")?;
    let workload = name(case, "workload")?;
    let resolution = name(case, "resolution")?;
    let claims = &assessment["claims"];
    let grant = &assessment["scope"][scope];
    let digest = crate::trace::sha(case.to_string().as_bytes());
    let hold = |reason: &str| json!({"decision":"hold","reason":reason,"goal":goal,"policy":case,"window":window,"scope_sha256":digest,"reopen_on":["scope","evidence","window","preferences"]});
    if !crate::catalog_policy::scope_authorized(
        grant["purpose"] == "define-scope",
        grant["object"] == goal,
        grant["revision"] == digest,
        grant["sources"] == json!([owner]),
        claims[scope]["reusable"] == true,
        claims[scope]["receipts"]["support"]
            .as_array()
            .is_some_and(|v| !v.is_empty()),
    ) {
        return Ok(hold(
            "missing receiver authority for this goal and rule digest",
        ));
    }
    let budget = window["remaining_ms"].as_u64().unwrap_or(0);
    if !crate::catalog_policy::usable_window(
        window["status"] == "comparable",
        window["workload"] == workload,
        budget,
    ) {
        return Ok(hold("incomparable or exhausted budget"));
    }
    let limit = case["risk_limit"].as_u64().ok_or("missing risk limit")?;
    let mut actions = json!({});
    let mut risk_blocked = vec![];
    for (action, requirements) in case["actions"].as_object().ok_or("expected actions")? {
        strings(requirements)?;
        if catalog_policy::risk_allowed(case["risk"][action].as_u64(), limit) {
            actions[action] = requirements.clone();
        } else {
            risk_blocked.push(action)
        }
    }
    let rules = case["rules"].as_array().ok_or("expected rules")?;
    let mut preferences = Vec::with_capacity(rules.len());
    let mut conditions = Vec::with_capacity(rules.len());
    let mut axes = BTreeSet::new();
    let mut fixed = BTreeMap::new();
    for rule in rules {
        let order = strings(&rule["prefer"])?;
        for &action in &order {
            if case["actions"].get(action).is_none() {
                return Err(format!("unknown action {action}"));
            }
        }
        preferences.push(
            order
                .into_iter()
                .filter(|&a| actions.get(a).is_some())
                .collect::<Vec<_>>(),
        );
        let mut condition = Vec::new();
        for (key, value) in rule["when"].as_object().ok_or("expected conjunction")? {
            let Some(wanted) = value.as_bool().filter(|_| !key.is_empty()) else {
                return Err("invalid Boolean predicate".into());
            };
            condition.push((key, wanted));
            let status = &claims[key]["status"];
            match catalog_policy::premise(
                status == "supported",
                claims[key]["reusable"] == true,
                status == "refuted",
                status == "unknown",
            ) {
                Premise::Fixed(value) => {
                    fixed.insert(key, value);
                }
                Premise::Vary => {
                    axes.insert(key);
                }
                Premise::Hold => return Ok(hold(&format!("missing or conflicting premise {key}"))),
            }
        }
        conditions.push(condition);
    }
    let axes: Vec<_> = axes.into_iter().collect();
    let Some(count) = catalog_policy::joint_count(axes.len()) else {
        return Ok(hold("joint domain exceeds supported size"));
    };
    // The first slots vary by assignment. Fixed slots keep their decoded values.
    let slots: BTreeMap<_, _> = axes
        .iter()
        .copied()
        .chain(fixed.keys().copied())
        .enumerate()
        .map(|(i, key)| (key, i))
        .collect();
    let mut values = vec![false; axes.len()];
    values.extend(fixed.values().copied());
    let predicates: Vec<Vec<_>> = conditions
        .into_iter()
        .map(|rule| {
            rule.into_iter()
                .map(|(key, value)| (slots[key], value))
                .collect()
        })
        .collect();
    let mut domains = json!({});
    let mut costs = json!({});
    for key in &axes {
        domains[*key] = json!(["false", "true"]);
        let sample = &window["evidence"][*key];
        let sources: Vec<_> = sample["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|id| id.as_str().is_some_and(|s| !s.is_empty()))
            .collect();
        if catalog_policy::measured_cost(sample["cost_ms"].as_u64(), &sources) {
            costs[*key] = sample["cost_ms"].clone();
        }
    }
    let mut outcomes = Vec::new();
    for mask in 0..count {
        let mut facts = json!({});
        for (i, k) in axes.iter().enumerate() {
            values[i] = catalog_policy::assignment_bit(mask, i);
            facts[*k] = json!(values[i].to_string());
        }
        let Some(index) = catalog_policy::first_rule(&predicates, &values) else {
            return Ok(hold("uncovered joint assignment"));
        };
        outcomes.push(json!({"facts":facts,"prefer":preferences[index]}));
    }
    let table = json!({"goal":goal,"owner":owner,"workload":workload,"closed":true,"domains":domains,"actions":actions,"outcomes":outcomes,"cost_ms":costs});
    let mut result = decide(&table, window, claims, true)?;
    result["policy"] = case.clone();
    result["scope_sha256"] = json!(digest);
    result["scope_source"] = json!("receiver-grant");
    result["risk_blocked"] = json!(risk_blocked);
    result["resolution"] = json!(resolution);
    result["axes"] = json!(axes);
    result["fixed"] = json!(fixed);
    let discarded: Vec<_> = case["actions"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| result["action"] != k.as_str())
        .collect();
    result["alternatives"] = json!(discarded);
    Ok(result)
}

// verus-boundary 8ab347e1126e94b580743c047fc94dc45105d6c1a50abe8687e70aee0df61419 Supplies trimmed strings and ordered set insertion to decision_entry and renders the first invalid item.
fn strings(v: &Value) -> Result<Vec<&str>> {
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    for value in v.as_array().ok_or("expected a string array")? {
        use catalog_policy::EntryError;
        let raw = value.as_str().map(|s| (s, s.trim()));
        match catalog_policy::decision_entry(raw, |s| seen.insert(s)) {
            Ok(s) => ordered.push(s),
            Err(EntryError::Empty) => return Err("expected nonempty string".into()),
            Err(EntryError::Duplicate(s)) => return Err(format!("duplicate entry {s}")),
        }
    }
    Ok(ordered)
}

// verus-boundary 936dc5b1aa3db70c06417f826f14a1319bc8d6b052281e1a7f92a6326fd7295a Feeds JSON and ordered maps to first_matching, table_decision, prefer_witness and acquisition_balance and renders the choice and witness.
fn decide(case: &Value, window: &Value, claims: &Value, opportunity: bool) -> Result<Value> {
    let goal = name(case, "goal")?;
    let owner = name(case, "owner")?;
    let workload = name(case, "workload")?;
    let domains = case["domains"].as_object().ok_or("expected domains")?;
    let mut expected = 1usize;
    let mut axes = BTreeMap::new();
    for (k, v) in domains {
        let values = strings(v)?;
        if k.is_empty() || values.is_empty() {
            return Err("empty decision domain".into());
        }
        expected = expected
            .checked_mul(values.len())
            .ok_or("joint domain too large")?;
        axes.insert(k, values);
    }
    let mut allowed = BTreeMap::new();
    let mut blocked = BTreeMap::new();
    for (action, reqs) in case["actions"].as_object().ok_or("expected actions")? {
        let mut missing = Vec::new();
        for claim in strings(reqs)? {
            if claims[claim]["reusable"] != true {
                missing.push(claim);
            }
        }
        if missing.is_empty() {
            allowed.insert(action.as_str(), allowed.len() + 1);
        } else {
            blocked.insert(action, missing);
        }
    }
    let mut rows = BTreeMap::new();
    let mut intersection: BTreeSet<_> = allowed.keys().copied().collect();
    for row in case["outcomes"].as_array().ok_or("expected outcomes")? {
        let facts = row["facts"].as_object().ok_or("expected facts")?;
        if facts.len() != axes.len() {
            return Err("incomplete outcome assignment".into());
        }
        let mut tuple = Vec::new();
        for (key, values) in &axes {
            let value = name(&row["facts"], key)?;
            if !values.contains(&value) {
                return Err(format!("outside domain {key}"));
            }
            tuple.push(value);
        }
        let order = strings(&row["prefer"])?;
        for action in &order {
            if case["actions"].get(action).is_none() {
                return Err(format!("unknown action {action}"));
            }
        }
        intersection.retain(|a| order.contains(a));
        let best = catalog_policy::first_matching(&order, |a| allowed.contains_key(a)).copied();
        if rows.insert(tuple, best).is_some() {
            return Err("duplicate outcome".into());
        }
    }
    let choices: Vec<_> = rows.values().map(|a| a.map_or(0, |k| allowed[k])).collect();
    let budget = window["remaining_ms"].as_u64().unwrap_or(0);
    let comparable = window["status"] == "comparable";
    let same_work = window["workload"] == workload;
    let decision = catalog_policy::table_decision(
        case["closed"] == true,
        expected,
        &choices,
        comparable,
        same_work,
        budget,
    );
    let mut output = json!({"goal":goal,"owner":owner,"policy":case,"window":window,
        "expected":expected,"observed":rows.len(),"blocked":blocked,"decision":"hold",
        "reopen_on":["scope","evidence","window","preferences"]});
    if matches!(decision, TableDecision::Incomplete) {
        output["reason"] = json!("incomplete scope");
        return Ok(output);
    }
    output["common"] = json!(intersection);
    if let Some((first, action)) = rows.first_key_value() {
        if let Some((other, second)) = rows
            .iter()
            .filter(|(_, a)| *a != action)
            .min_by_key(|(tuple, _)| tuple.iter().zip(first).filter(|(a, b)| a != b).count())
        {
            let changed: Vec<_> = axes
                .keys()
                .zip(first.iter().zip(other))
                .filter_map(|(k, (a, b))| (a != b).then_some(k))
                .collect();
            output["joint"] =
                json!({"facts":changed,"from":first,"to":other,"choices":[action,second]});
        }
    }
    if matches!(decision, TableDecision::Unusable) {
        output["reason"] = json!("incomparable or exhausted budget");
        return Ok(output);
    }
    if matches!(decision, TableDecision::Stop) {
        output["decision"] = json!("stop");
        output["action"] = json!(rows.values().next().unwrap());
        output["reason"] = json!("same admissible first choice in every outcome");
        return Ok(output);
    }
    let mut best = None;
    for (idx, (axis, values)) in axes.iter().enumerate() {
        for (tuple, choice) in &rows {
            let mut other = tuple.clone();
            other[idx] = values[0];
            if rows[&other] == *choice {
                continue;
            }
            let cost = case["cost_ms"][axis.as_str()].as_u64();
            if crate::catalog_policy::prefer_witness(best.as_ref().map(|(c, _)| *c), cost) {
                let witness = json!({"fact":axis,"cost_ms":cost,"from":tuple,"to":other,"choices":[choice,rows[&other]]});
                best = Some((cost, witness));
            }
            break;
        }
    }
    if let Some((cost, witness)) = best {
        output["reason"] = json!("preferred action depends on unresolved facts");
        output["witness"] = witness;
        let cost = cost.unwrap_or(0);
        if let Some(balance) =
            catalog_policy::acquisition_balance(comparable, same_work, budget, cost)
        {
            output["decision"] = json!("acquire");
            if opportunity {
                output["opportunity"] = json!({"cost_ms":cost,"remaining_after_ms":balance});
            }
        }
    } else {
        output["reason"] = json!("no admissible action");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_policy::can_stop;

    fn decide(case: &Value, window: &Value, claims: &Value) -> Result<Value> {
        super::decide(case, window, claims, false)
    }
    #[test]
    fn authorization_and_complete_choices_are_indispensable() {
        use crate::catalog_policy::{affordable, scope_authorized};
        for mask in 0..64 {
            assert_eq!(
                scope_authorized(
                    mask & 1 != 0,
                    mask & 2 != 0,
                    mask & 4 != 0,
                    mask & 8 != 0,
                    mask & 16 != 0,
                    mask & 32 != 0
                ),
                mask == 63
            );
        }
        assert!(can_stop(true, 4, &[1, 1, 1, 1]));
        assert!(!can_stop(true, 4, &[1, 1, 1]));
        assert!(!can_stop(true, 4, &[1, 1, 1, 2]));
        assert!(!can_stop(false, 4, &[1, 1, 1, 1]));
        assert!(!can_stop(true, 4, &[0, 0, 0, 0]));
        assert!(affordable(true, true, 2, 2));
        assert!(!affordable(true, false, 2, 1));
        assert!(!affordable(true, true, 2, 0));
        assert!(!affordable(true, true, 2, 3));
    }
    fn policy(case: &Value) -> Value {
        json!({"scope":{"domain":{"object":"finish","revision":crate::trace::sha(case.to_string().as_bytes()),"purpose":"define-scope","sources":["host"]}},
        "claims":{"domain":{"reusable":true,"receipts":{"support":["scope-file"]}},"verified":{"reusable":true},"a":{"status":"unknown"},"b":{"status":"unknown"}}})
    }

    #[test]
    fn joint_risk_is_inclusive_and_unknown_risk_cannot_authorize() {
        let mut case = json!({"goal":"finish","owner":"host","workload":"pair","scope":"domain",
            "risk_limit":0,"resolution":"one build","actions":{"ship":[],"defer":[]},
            "risk":{"ship":0,"defer":0},"rules":[{"when":{},"prefer":["ship","defer"]}]});
        let window = json!({"status":"comparable","workload":"pair","remaining_ms":1});
        for (risk, expected) in [
            (json!(0), "ship"),
            (json!(1), "defer"),
            (json!(-1), "defer"),
            (json!("0"), "defer"),
            (Value::Null, "defer"),
        ] {
            case["risk"]["ship"] = risk;
            let result = joint(&case, &window, &policy(&case)).unwrap();
            assert_eq!(result["action"], expected);
            assert_eq!(
                result["risk_blocked"],
                if expected == "ship" {
                    json!([])
                } else {
                    json!(["ship"])
                }
            );
        }
        case["risk"].as_object_mut().unwrap().remove("ship");
        case["risk_limit"] = json!(u64::MAX);
        assert_eq!(
            joint(&case, &window, &policy(&case)).unwrap()["action"],
            "defer"
        );
    }

    #[test]
    fn first_matching_rule_uses_fixed_facts_and_only_measured_affordable_costs() {
        let case = json!({"goal":"finish","owner":"host","workload":"pair","scope":"domain",
            "risk_limit":1,"resolution":"one build","actions":{"ship":[],"defer":[]},
            "risk":{"ship":1,"defer":0},"rules":[
                {"when":{"a":true,"b":false,"c":true},"prefer":["ship"]},
                {"when":{},"prefer":["defer"]}]});
        let mut assessment = policy(&case);
        assessment["claims"]["b"] = json!({"status":"refuted"});
        assessment["claims"]["c"] = json!({"status":"supported","reusable":true});
        let mut window = json!({"status":"comparable","workload":"pair","remaining_ms":2,
            "evidence":{"a":{"cost_ms":2,"sources":["meter"]}}});
        let answer = joint(&case, &window, &assessment).unwrap();
        assert_eq!(answer["axes"], json!(["a"]));
        assert_eq!(answer["fixed"], json!({"b":false,"c":true}));
        assert_eq!(answer["decision"], "acquire");
        assert_eq!(answer["opportunity"]["remaining_after_ms"], 0);
        for (cost, sources) in [
            (3, json!(["meter"])),
            (0, json!(["meter"])),
            (1, json!([])),
            (1, json!(["meter", ""])),
        ] {
            window["evidence"]["a"] = json!({"cost_ms":cost,"sources":sources});
            assert_eq!(
                joint(&case, &window, &assessment).unwrap()["decision"],
                "hold"
            );
        }
        assessment["claims"]["c"]["reusable"] = json!(false);
        assert_eq!(
            joint(&case, &window, &assessment).unwrap()["reason"],
            "missing or conflicting premise c"
        );
        assert_eq!(catalog_policy::joint_count(16), Some(65536));
        assert_eq!(catalog_policy::joint_count(17), None);
    }

    #[test]
    fn compare_generated_decisions_with_all_two_fact_truth_tables() {
        let window = json!({"status":"comparable","workload":"pair","remaining_ms":2,"evidence":{"a":{"cost_ms":2,"sources":["pa"]},"b":{"cost_ms":1,"sources":["pb"]}}});
        for mask in 0u32..16 {
            let mut rules = vec![];
            for k in 0..4 {
                if mask & (1 << k) != 0 {
                    rules.push(json!({"when":{"a":k&1!=0,"b":k&2!=0},"prefer":["defer"]}));
                }
            }
            rules.push(json!({"when":{},"prefer":["ship"]}));
            let case = json!({"goal":"finish","owner":"host","workload":"pair","scope":"domain","risk_limit":1,"resolution":"one build",
                "actions":{"ship":["verified"],"defer":[]},"risk":{"ship":1,"defer":0},"rules":rules});
            let v = joint(&case, &window, &policy(&case)).unwrap();
            if mask == 0 || mask == 15 {
                assert_eq!(v["decision"], "stop");
                assert_eq!(v["action"], if mask == 0 { "ship" } else { "defer" });
            } else {
                assert_eq!(v["decision"], "acquire");
                assert_eq!(
                    v["witness"]["fact"],
                    if mask & 3 == mask >> 2 { "a" } else { "b" }
                );
            }
            let mut missing = policy(&case);
            missing["claims"]["verified"]["reusable"] = json!(false);
            assert_ne!(joint(&case, &window, &missing).unwrap()["action"], "ship");
        }
    }
    #[test]
    fn joint_effect_needs_a_witness_and_an_affordable_observation() {
        let mut case = json!({"goal":"finish","owner":"host","workload":"pair","scope":"domain","risk_limit":3,"resolution":"one build",
         "actions":{"ship":["verified"],"defer":[]},"risk":{"ship":2,"defer":0},
         "rules":[{"when":{"a":true,"b":true},"prefer":["defer"]},{"when":{},"prefer":["ship","defer"]}]});
        let mut window = json!({"status":"comparable","workload":"pair","remaining_ms":3,"evidence":{"a":{"cost_ms":4,"sources":["first"]},"b":{"cost_ms":2,"sources":["second"]}}});
        let result = joint(&case, &window, &policy(&case)).unwrap();
        assert_eq!(result["decision"], "acquire");
        assert_eq!(result["expected"], 4);
        assert_eq!(result["witness"]["fact"], "b");
        assert_eq!(result["joint"]["facts"], json!(["a", "b"]));
        assert_eq!(
            result["opportunity"],
            json!({"cost_ms":2,"remaining_after_ms":1})
        );
        window["remaining_ms"] = json!(2);
        let exact = joint(&case, &window, &policy(&case)).unwrap();
        assert_eq!(exact["opportunity"]["remaining_after_ms"], 0);
        window["remaining_ms"] = json!(1);
        let short = joint(&case, &window, &policy(&case)).unwrap();
        assert_eq!(short["decision"], "hold");
        assert!(short.get("opportunity").is_none());
        window["remaining_ms"] = json!(0);
        assert_eq!(
            joint(&case, &window, &policy(&case)).unwrap()["decision"],
            "hold"
        );
        window["remaining_ms"] = json!(3);
        let old = policy(&case);
        case["risk_limit"] = json!(1);
        assert_eq!(joint(&case, &window, &old).unwrap()["decision"], "hold");
        let current = joint(&case, &window, &policy(&case)).unwrap();
        assert_eq!(current["action"], "defer");
        assert_eq!(current["decision"], "stop");
        case["rules"].as_array_mut().unwrap().pop();
        assert_eq!(
            joint(&case, &window, &policy(&case)).unwrap()["decision"],
            "hold"
        );
    }
    fn sample(mask: usize) -> Value {
        let mut rows = vec![];
        for x in 0..4 {
            let prefer = if mask & (1 << x) == 0 {
                ["send", "hold"]
            } else {
                ["hold", "send"]
            };
            rows.push(
                json!({"facts":{"a":(x%2).to_string(),"b":(x/2).to_string()},"prefer":prefer}),
            );
        }
        json!({"goal":"finish","workload":"pair","owner":"host","closed":true,"domains":{"b":["0","1"],"a":["0","1"]},"actions":{"send":["verified"],"hold":[]},"outcomes":rows,"cost_ms":{"a":2,"b":1}})
    }
    #[test]
    fn every_stop_requires_a_comparable_positive_window() {
        let rules = json!({"goal":"finish","owner":"host","workload":"pair","scope":"domain","risk_limit":1,"resolution":"one build",
            "actions":{"send":["verified"]},"risk":{"send":1},"rules":[{"when":{},"prefer":["send"]}]});
        let evidence = policy(&rules);
        for (status, workload, remaining, expected) in [
            ("comparable", "pair", json!(1), "stop"),
            ("comparable", "pair", json!(0), "hold"),
            ("unknown", "pair", json!(5), "hold"),
            ("comparable", "other", json!(5), "hold"),
            ("comparable", "pair", Value::Null, "hold"),
        ] {
            let window = json!({"status":status,"workload":workload,"remaining_ms":remaining});
            for answer in [
                joint(&rules, &window, &evidence).unwrap(),
                decide(&sample(0), &window, &evidence["claims"]).unwrap(),
            ] {
                assert_eq!(answer["decision"], expected, "{window}");
                if expected == "hold" {
                    assert!(answer.get("action").is_none());
                }
            }
        }
    }
    #[test]
    fn incomplete_scope_precedes_budget_and_stop_requires_an_admissible_choice() {
        let claims = json!({"verified":{"reusable":true}});
        let mut table = sample(0);
        let valid = json!({"status":"comparable","workload":"pair","remaining_ms":5});
        table["closed"] = json!(false);
        for window in [&json!({}), &valid] {
            let output = decide(&table, window, &claims).unwrap();
            assert_eq!(output["reason"], "incomplete scope");
            assert!(output.get("common").is_none());
            assert!(output.get("action").is_none());
        }
        table["closed"] = json!(true);
        for row in table["outcomes"].as_array_mut().unwrap() {
            row["prefer"] = json!(["send"]);
        }
        let blocked = decide(&table, &valid, &json!({})).unwrap();
        assert_eq!(blocked["reason"], "no admissible action");
        assert_eq!(blocked["decision"], "hold");
        assert!(blocked.get("witness").is_none());
        let stopped = decide(&table, &valid, &claims).unwrap();
        assert_eq!(stopped["decision"], "stop");
        assert_eq!(stopped["action"], "send");
        let exhausted = decide(&table, &json!({}), &claims).unwrap();
        assert_eq!(exhausted["reason"], "incomparable or exhausted budget");
        assert!(exhausted.get("common").is_some());
    }

    #[test]
    fn zero_cost_cannot_hide_an_obtainable_distinguishing_fact() {
        let mut table = sample(8);
        let facts = json!({"verified":{"reusable":true}});
        let window = json!({"status":"comparable","workload":"pair","remaining_ms":2});
        for (a, b, selected) in [(0, 2, "b"), (2, 0, "a"), (2, 2, "a")] {
            table["cost_ms"] = json!({"a":a,"b":b});
            let answer = decide(&table, &window, &facts).unwrap();
            assert_eq!(answer["decision"], "acquire", "{answer}");
            assert_eq!(answer["witness"]["fact"], selected);
            assert_eq!(answer["witness"]["cost_ms"], 2);
            assert!(answer.get("opportunity").is_none());
        }
        for costs in [json!({"a":0}), json!({"a":0,"b":3}), json!({})] {
            table["cost_ms"] = costs;
            assert_eq!(decide(&table, &window, &facts).unwrap()["decision"], "hold");
        }
    }
    #[test]
    fn all_binary_preferences_on_two_variables() {
        let facts = json!({"verified":{"reusable":true}});
        let window = json!({"status":"comparable","workload":"pair","remaining_ms":5});
        for mask in 0..16 {
            let table = sample(mask);
            let d = decide(&table, &window, &facts).unwrap();
            let expected = if mask == 0 || mask == 15 {
                "stop"
            } else {
                "acquire"
            };
            assert_eq!(d["decision"], expected);
            if expected == "acquire" {
                assert_eq!(
                    d["witness"]["fact"],
                    if (mask & 3) == (mask >> 2) { "a" } else { "b" }
                );
                assert_eq!(d["common"].as_array().unwrap().len(), 2);
            }
        }
    }
    #[test]
    fn missing_scope_evidence_and_cost_never_grant_permission() {
        let mut t = sample(8);
        let facts = json!({"verified":{"reusable":true}});
        let w = json!({"status":"comparable","workload":"pair","remaining_ms":0});
        assert_eq!(decide(&t, &w, &facts).unwrap()["decision"], "hold");
        assert_eq!(decide(&t, &json!({}), &facts).unwrap()["decision"], "hold");
        assert!(decide(&t, &w, &json!({})).unwrap().get("action").is_none());
        let valid = json!({"status":"comparable","workload":"pair","remaining_ms":1});
        assert_eq!(decide(&t, &valid, &json!({})).unwrap()["action"], "hold");
        t["outcomes"].as_array_mut().unwrap().pop();
        assert_eq!(
            decide(&t, &w, &facts).unwrap()["reason"],
            "incomplete scope"
        );
        t["outcomes"][0] = t["outcomes"][1].clone();
        assert!(decide(&t, &w, &facts).is_err());
    }
}
