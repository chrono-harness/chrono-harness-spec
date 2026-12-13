//! Decide within the caller's explicit finite scope. Never executes a proposed action.
use crate::catalog::Result;
use crate::catalog_policy::can_stop;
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

// verus-boundary 7a7740d28bba88439900db912d1873562aa9cf130568f631d8040ee988747526 Loads the receiver assessment, selected decision input and external measurement window.
pub fn query(catalogs: &mut crate::catalog::Catalogs<'_>, opts: &Options) -> Result<Value> {
    let assessment = evidence::query(catalogs, &opts.evidence)?;
    let case = file(&opts.case)?;
    let window = file(&opts.window)?;
    let mut answer = if case.get("rules").is_some() {
        joint(&case, &window, &assessment)?
    } else {
        let mut comparison = decide(&case, &window, &assessment["claims"])?;
        comparison["scope_source"] = json!("caller-table");
        comparison
    };
    answer["assessment"] = assessment;
    Ok(answer)
}

// verus-boundary f62e3184ce7bbc4d24e7576f4868e69a48b7b9a5c1b6fde60e08ec58b909b4fd Decodes receiver JSON into scope_authorized and enumerates the declared Boolean rule predicates.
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
        if case["risk"][action].as_u64().is_some_and(|v| v <= limit) {
            actions[action] = requirements.clone();
        } else {
            risk_blocked.push(action)
        }
    }
    let rules = case["rules"].as_array().ok_or("expected rules")?;
    let mut axes = BTreeSet::new();
    let mut fixed = BTreeMap::new();
    for rule in rules {
        for action in strings(&rule["prefer"])? {
            if case["actions"].get(action).is_none() {
                return Err(format!("unknown action {action}"));
            }
        }
        for (key, value) in rule["when"].as_object().ok_or("expected conjunction")? {
            if !value.is_boolean() || key.is_empty() {
                return Err("invalid Boolean predicate".into());
            }
            match claims[key]["status"].as_str() {
                Some("supported") if claims[key]["reusable"] == true => {
                    fixed.insert(key, true);
                }
                Some("refuted") => {
                    fixed.insert(key, false);
                }
                Some("unknown") => {
                    axes.insert(key);
                }
                _ => return Ok(hold(&format!("missing or conflicting premise {key}"))),
            }
        }
    }
    let axes: Vec<_> = axes.into_iter().collect();
    let Some(count) = 1usize
        .checked_shl(axes.len() as u32)
        .filter(|v| *v <= 65536)
    else {
        return Ok(hold("joint domain exceeds supported size"));
    };
    let mut domains = json!({});
    let mut costs = json!({});
    for key in &axes {
        domains[*key] = json!(["false", "true"]);
        let sample = &window["evidence"][*key];
        if sample["cost_ms"].as_u64().is_some_and(|c| c > 0)
            && sample["sources"].as_array().is_some_and(|s| {
                !s.is_empty()
                    && s.iter()
                        .all(|id| id.as_str().is_some_and(|s| !s.is_empty()))
            })
        {
            costs[*key] = sample["cost_ms"].clone();
        }
    }
    let mut outcomes = Vec::new();
    for mask in 0..count {
        let mut facts = json!({});
        for (i, k) in axes.iter().enumerate() {
            facts[*k] = json!((mask & (1 << i) != 0).to_string());
        }
        let Some(rule) = rules.iter().find(|r| {
            r["when"].as_object().unwrap().iter().all(|(k, v)| {
                let actual = fixed.get(k).copied().unwrap_or_else(|| facts[k] == "true");
                v == actual
            })
        }) else {
            return Ok(hold("uncovered joint assignment"));
        };
        let prefer: Vec<_> = strings(&rule["prefer"])?
            .into_iter()
            .filter(|a| actions.get(a).is_some())
            .collect();
        outcomes.push(json!({"facts":facts,"prefer":prefer}));
    }
    let table = json!({"goal":goal,"owner":owner,"workload":workload,"closed":true,"domains":domains,"actions":actions,"outcomes":outcomes,"cost_ms":costs});
    let mut result = decide(&table, window, claims)?;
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
    if result["decision"] == "acquire" {
        let cost = result["witness"]["cost_ms"].as_u64().unwrap();
        result["opportunity"] = json!({"cost_ms":cost,"remaining_after_ms":budget-cost});
    }
    Ok(result)
}

// verus-boundary 4dcb58c14cc71adb4141ba663c0d5d6ff460769023b8b7cd45a2a993d4edd65f Parses an explicit domain or preference order, rejecting duplicates rather than changing their weight.
fn strings(v: &Value) -> Result<Vec<&str>> {
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    for value in v.as_array().ok_or("expected a string array")? {
        let s = value
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("expected nonempty string")?;
        if !seen.insert(s) {
            return Err(format!("duplicate entry {s}"));
        }
        ordered.push(s);
    }
    Ok(ordered)
}

// verus-boundary 2562476d8d493eb6161836c3eeab7a70a224ca602d0a14a8968d780cfd396307 Projects the selected rows, measured costs and outcomes into can_stop and affordable and renders the supporting witnesses.
fn decide(case: &Value, window: &Value, claims: &Value) -> Result<Value> {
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
        let best = order.into_iter().find(|a| allowed.contains_key(a));
        if rows.insert(tuple, best).is_some() {
            return Err("duplicate outcome".into());
        }
    }
    let covered = case["closed"] == true && expected == rows.len();
    let choices: Vec<_> = rows.values().map(|a| a.map_or(0, |k| allowed[k])).collect();
    let mut output = json!({"goal":goal,"owner":owner,"policy":case,"window":window,
        "expected":expected,"observed":rows.len(),"blocked":blocked,"decision":"hold",
        "reopen_on":["scope","evidence","window","preferences"]});
    if !covered {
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
    let budget = window["remaining_ms"].as_u64().unwrap_or(0);
    if !crate::catalog_policy::usable_window(
        window["status"] == "comparable",
        window["workload"] == workload,
        budget,
    ) {
        output["reason"] = json!("incomparable or exhausted budget");
        return Ok(output);
    }
    if can_stop(covered, expected, &choices) {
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
            let witness = json!({"fact":axis,"cost_ms":cost,"from":tuple,"to":other,"choices":[choice,rows[&other]]});
            if best.as_ref().is_none_or(|(c, _): &(Option<u64>, Value)| {
                cost.is_some() && (c.is_none() || cost < *c)
            }) {
                best = Some((cost, witness));
            }
            break;
        }
    }
    if let Some((cost, witness)) = best {
        output["reason"] = json!("preferred action depends on unresolved facts");
        output["witness"] = witness;
        if crate::catalog_policy::affordable(
            window["status"] == "comparable",
            window["workload"] == workload,
            budget,
            cost.unwrap_or(0),
        ) {
            output["decision"] = json!("acquire");
        }
    } else {
        output["reason"] = json!("no admissible action");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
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
