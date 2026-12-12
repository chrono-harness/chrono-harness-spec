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

// verus-boundary 758ac8850dd062c2a3d6123bcdfe477e2c13c51d1e5fcb5863c974f7976ab000 Passes the receiver's fixed catalog context and declared observation inputs to the decision engine.
pub fn query(catalogs: &mut crate::catalog::Catalogs<'_>, opts: &Options) -> Result<Value> {
    let assessment = evidence::query(catalogs, &opts.evidence)?;
    let mut answer = decide(
        &file(&opts.case)?,
        &file(&opts.window)?,
        &assessment["claims"],
    )?;
    answer["assessment"] = assessment;
    Ok(answer)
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

// verus-boundary 33ff8051150d133f756d3f6e6a87704eb18c06753ef286a037f82e3808755323 Decodes each table row and reports a single-variable witness. The stop predicate is checked by can_stop.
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
    if can_stop(covered, &choices) {
        output["decision"] = json!("stop");
        output["action"] = json!(rows.values().next().unwrap());
        output["reason"] = json!("same admissible first choice in every outcome");
        return Ok(output);
    }
    let budget = window["remaining_ms"]
        .as_u64()
        .filter(|_| window["status"] == "comparable" && window["workload"] == workload);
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
        if matches!((budget,cost),(Some(b),Some(c)) if b>0 && c<=b) {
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
        assert_eq!(decide(&t, &w, &json!({})).unwrap()["action"], "hold");
        t["outcomes"].as_array_mut().unwrap().pop();
        assert_eq!(
            decide(&t, &w, &facts).unwrap()["reason"],
            "incomplete scope"
        );
        t["outcomes"][0] = t["outcomes"][1].clone();
        assert!(decide(&t, &w, &facts).is_err());
    }
}
