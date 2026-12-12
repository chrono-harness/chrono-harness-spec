//! Evaluate a finite receiver-declared scope. The caller authenticates observations.
use crate::catalog::{Result, unique_json};
use crate::catalog_policy::{may_reuse, observation, path_ready, same_premises};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Options {
    /// Receiver's claim scopes, trusted observation identities and alternatives.
    #[arg(long)]
    policy: PathBuf,
    /// A complete snapshot of the retained observations, including objections.
    #[arg(long)]
    records: PathBuf,
    /// Evaluation time, as Unix seconds.
    #[arg(long)]
    at: u64,
    /// Simulate the loss of these receipts without rewriting history.
    #[arg(long)]
    withdraw: Vec<String>,
}

// verus-boundary 6d445a371d74f63ba4083e001aee6c54cc1c8ab7461f83fb471d135e6d481feb Reads the caller's selected policy and original observations with duplicate-key rejection.
pub(crate) fn file(path: &Path) -> Result<Value> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    unique_json(&data).map_err(|e| format!("{}: {e}", path.display()))
}

// verus-boundary 7742653674dfd0ad667ad298e30f2fa66e45932dbbd02d4a28c20d35f671f02a Reads one mandatory protocol identifier.
pub(crate) fn name<'a>(v: &'a Value, field: &str) -> Result<&'a str> {
    v[field]
        .as_str()
        .filter(|s| !s.is_empty() && s.trim() == *s)
        .ok_or_else(|| format!("invalid {field}"))
}

// verus-boundary 71ba3d22a45f87c53eef9efe22d46c378370a33d2d2196aee2cb8cdf6b44fd08 Parses the claim prerequisites as an ordered union of nonempty conjunctions.
fn paths(row: &Value) -> Result<Vec<Vec<String>>> {
    let mut alternatives = Vec::new();
    for path in row["any"].as_array().ok_or("expected any array")? {
        let items = path
            .as_array()
            .filter(|x| !x.is_empty())
            .ok_or("empty or invalid supporting path")?;
        alternatives.push(
            items
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(str::to_owned)
                        .ok_or("invalid premise".to_string())
                })
                .collect::<Result<Vec<_>>>()?,
        );
    }
    Ok(alternatives)
}

#[derive(Default)]
struct Claim {
    support: BTreeSet<String>,
    objections: BTreeSet<String>,
    rejected: BTreeMap<String, String>,
    alternatives: Vec<Vec<String>>,
}

// verus-boundary 1deea19de634bab56d2061cdb1f89a8a02c231324369eeb4a916930acf3e25a9 Maps retained record IDs to the receiver's scope and authority, including targeted corrections.
fn admit(
    policy: &Value,
    records: &Value,
    at: u64,
    withdraw: &BTreeSet<String>,
) -> Result<BTreeMap<String, Claim>> {
    let mut claims = BTreeMap::new();
    let rules = policy
        .as_object()
        .filter(|x| !x.is_empty())
        .ok_or("empty policy")?;
    let facts = records.as_object().ok_or("expected records by id")?;
    for id in withdraw {
        if !facts.contains_key(id) {
            return Err(format!("unknown receipt {id}"));
        }
    }
    for (key, rule) in rules {
        if key.is_empty() {
            return Err("empty claim".into());
        }
        for tag in ["object", "revision", "purpose"] {
            name(rule, tag)?;
        }
        let trusted = rule["sources"].as_array().ok_or("invalid sources")?;
        if trusted.iter().any(|s| s.as_str().is_none_or(str::is_empty)) {
            return Err(format!("invalid authority for {key}"));
        }
        claims.insert(
            key.clone(),
            Claim {
                alternatives: paths(rule)?,
                ..Default::default()
            },
        );
    }
    let mut corrections = BTreeMap::new();
    for (id, record) in facts {
        if id.is_empty() {
            return Err("empty receipt id".into());
        }
        let claim = name(record, "claim")?;
        let rule = rules
            .get(claim)
            .ok_or_else(|| format!("{id}: unknown claim {claim}"))?;
        let target = claims.get_mut(claim).unwrap();
        let source = name(record, "source")?;
        let locator = name(record, "locator")?;
        let mut scope = true;
        for tag in ["object", "revision", "purpose"] {
            scope &= name(record, tag)? == rule[tag];
        }
        let issued = record["issued"].as_u64().ok_or("invalid issued time")?;
        let expires = record["expires"].as_u64().ok_or("invalid expiry")?;
        if expires <= issued {
            return Err(format!("{id}: empty time interval"));
        }
        let readable = record["readable"].as_bool().ok_or("invalid readability")?;
        let trusted = rule["sources"]
            .as_array()
            .unwrap()
            .contains(&record["source"]);
        let kind = name(record, "kind")?;
        if !matches!(kind, "supports" | "refutes" | "corrects") {
            return Err(format!("invalid receipt kind {kind}"));
        }
        let verdict = observation(
            trusted,
            scope && issued <= at,
            kind != "refutes",
            at < expires,
            readable,
            withdraw.contains(id),
            false,
        );
        match verdict {
            1 if kind == "corrects" => {
                let old = name(record, "target")?;
                let original = &records[old];
                if original["kind"] == "refutes"
                    && original["claim"] == claim
                    && original["source"] == source
                    && original["issued"].as_u64().is_some_and(|t| t < issued)
                    && ["object", "revision", "purpose"]
                        .iter()
                        .all(|s| original[*s] == record[*s])
                {
                    corrections.insert(old.to_string(), id.clone());
                } else {
                    target
                        .rejected
                        .insert(id.clone(), "unbound correction".into());
                }
            }
            1 => {
                target.support.insert(id.clone());
            }
            2 => {
                target.objections.insert(id.clone());
            }
            _ => {
                target.rejected.insert(
                    id.clone(),
                    format!("out of scope or unavailable at {locator}"),
                );
            }
        }
    }
    for (old, correction) in corrections {
        let key = name(&records[&old], "claim")?;
        let target = claims.get_mut(key).unwrap();
        target.objections.remove(&old);
        target
            .rejected
            .insert(old, format!("corrected by {correction}"));
    }
    Ok(claims)
}

// verus-boundary 21b9912a1c05b55e8318936260009c02170b6833556d17bc842eeaeff47e25f2 Indexes named prerequisites from the receiver file. Kahn order rejects self-support and missing names.
fn order(claims: &BTreeMap<String, Claim>) -> Result<Vec<String>> {
    let mut count = BTreeMap::new();
    let mut uses: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
    let mut ready = BTreeSet::new();
    for (key, claim) in claims {
        let deps: BTreeSet<_> = claim.alternatives.iter().flatten().collect();
        count.insert(key, deps.len());
        if deps.is_empty() {
            ready.insert(key);
        }
        for dep in deps {
            if !claims.contains_key(dep) {
                return Err(format!("{key}: missing premise {dep}"));
            }
            uses.entry(dep).or_default().push(key);
        }
    }
    let mut sorted = Vec::new();
    while let Some(k) = ready.pop_first() {
        sorted.push(k.clone());
        for child in uses.get(k).into_iter().flatten() {
            let left = count.get_mut(*child).unwrap();
            *left -= 1;
            if *left == 0 {
                ready.insert(*child);
            }
        }
    }
    if sorted.len() != claims.len() {
        return Err("circular claim dependency".into());
    }
    Ok(sorted)
}

// verus-boundary b96ca329a95f3f6d8a8de90903a6edec649c0ab1c57d5f652d1fa5e0276a76d8 Projects complete paths, blocked premises and original IDs into the public report.
fn evaluate(
    claims: &BTreeMap<String, Claim>,
    sorted: &[String],
    baseline: Option<&Value>,
) -> Value {
    let mut rows = json!({});
    let mut changed = BTreeSet::new();
    let mut visited = Vec::new();
    for key in sorted {
        let claim = &claims[key];
        let receipts = json!({"support":claim.support,"objections":claim.objections,"rejected":claim.rejected});
        if let Some(base) = baseline {
            if receipts == base["claims"][key]["receipts"]
                && claim.alternatives.iter().all(|path| {
                    let prior: Vec<_> = path
                        .iter()
                        .map(|d| base["claims"][d]["reusable"] == true)
                        .collect();
                    let now: Vec<_> = path.iter().map(|d| rows[d]["reusable"] == true).collect();
                    same_premises(&prior, &now)
                })
            {
                rows[key] = base["claims"][key].clone();
                continue;
            }
        }
        visited.push(key);
        let mut complete = Vec::new();
        let mut missing = Vec::new();
        for path in &claim.alternatives {
            let available: Vec<_> = path.iter().map(|id| rows[id]["reusable"] == true).collect();
            if path_ready(&available) {
                complete.push(path)
            } else {
                missing.push(
                    path.iter()
                        .zip(&available)
                        .filter_map(|(id, ok)| (!ok).then_some(id))
                        .collect::<Vec<_>>(),
                )
            }
        }
        let support = !claim.support.is_empty() || !complete.is_empty();
        let opposed = !claim.objections.is_empty();
        let status = match (support, opposed) {
            (false, false) => "unknown",
            (true, false) => "supported",
            (true, true) => "conflict",
            (false, true) => "refuted",
        };
        rows[key] = json!({"receipts":receipts,"complete":complete,"missing":missing,"status":status,"reusable":may_reuse(support,opposed)});
        if let Some(base) = baseline {
            if base["claims"][key] != rows[key] {
                changed.insert(key.clone());
            }
        }
    }
    json!({"claims":rows,"changed":changed,"evaluated":visited})
}

// verus-boundary 67faf58610a673aae4ab27d702b5146014f392d52cf4ebc98432a356b802c337 Binds receiver and observation files to the evaluation time and requested withdrawals.
pub fn query(opts: &Options) -> Result<Value> {
    let policy = file(&opts.policy)?;
    let records = file(&opts.records)?;
    let original = admit(&policy, &records, opts.at, &BTreeSet::new())?;
    let sorted = order(&original)?;
    let base = evaluate(&original, &sorted, None);
    let mut result = if opts.withdraw.is_empty() {
        base
    } else {
        let updated = admit(
            &policy,
            &records,
            opts.at,
            &opts.withdraw.iter().cloned().collect(),
        )?;
        evaluate(&updated, &sorted, Some(&base))
    };
    result["at"] = json!(opts.at);
    result["withdraw"] = json!(opts.withdraw);
    result["scope"] = policy;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Value, Value) {
        let mut policy = json!({});
        let mut records = json!({});
        for key in ["a", "b", "c", "d", "output"] {
            policy[key] = json!({"object":"report","revision":"one","purpose":"reuse","sources":["owner"],"any":[]});
            if key != "output" {
                records[key] = json!({"object":"report","revision":"one","purpose":"reuse","claim":key,"source":"owner","locator":key,"kind":"supports","issued":1,"expires":9,"readable":true});
            }
        }
        policy["output"]["any"] = json!([["a", "b"], ["c", "d"]]);
        (policy, records)
    }
    #[test]
    fn same_truth_table_preserves_a_fixed_path() {
        assert!(!path_ready(&[]));
        assert!(!same_premises(&[], &[true]));
        for before in 0..16 {
            for after in 0..16 {
                let values = |m: usize| (0..4).map(|i| (m & (1 << i)) != 0).collect::<Vec<_>>();
                let (x, y) = (values(before), values(after));
                assert_eq!(same_premises(&x, &y), before == after);
                assert_eq!(path_ready(&y), after == 15);
            }
        }
    }
    #[test]
    fn each_complete_alternative_survives_independently() {
        let (policy, records) = setup();
        let initial = admit(&policy, &records, 2, &BTreeSet::new()).unwrap();
        let sorted = order(&initial).unwrap();
        let base = evaluate(&initial, &sorted, None);
        for mask in 0..16 {
            let lost: BTreeSet<_> = ["a", "b", "c", "d"]
                .into_iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, v)| v.to_owned())
                .collect();
            let after = admit(&policy, &records, 2, &lost).unwrap();
            let partial = evaluate(&after, &sorted, Some(&base));
            assert_eq!(partial["claims"], evaluate(&after, &sorted, None)["claims"]);
            assert_eq!(
                partial["claims"]["output"]["reusable"],
                mask & 3 == 0 || mask & 12 == 0
            );
            assert_eq!(
                partial["evaluated"].as_array().unwrap().len(),
                lost.len() + usize::from(mask != 0)
            );
        }
    }
    #[test]
    fn a_lost_objection_requires_a_bound_correction() {
        let (policy, mut records) = setup();
        records["bad"] = records["a"].clone();
        records["bad"]["kind"] = json!("refutes");
        records["bad"]["readable"] = json!(false);
        let check = |records: &Value| {
            let facts = admit(&policy, records, 3, &BTreeSet::from(["bad".into()])).unwrap();
            evaluate(&facts, &order(&facts).unwrap(), None)["claims"]["a"]["status"].clone()
        };
        assert_eq!(check(&records), "conflict");
        records["fix"] = records["a"].clone();
        records["fix"]["kind"] = json!("corrects");
        records["fix"]["target"] = json!("bad");
        records["fix"]["issued"] = json!(2);
        assert_eq!(check(&records), "supported");
        records["fix"]["source"] = json!("other");
        assert_eq!(check(&records), "conflict");
    }
    #[test]
    fn reject_cycles_and_out_of_scope_support() {
        let (mut policy, mut records) = setup();
        records["a"]["purpose"] = json!("other");
        records["b"]["revision"] = json!("two");
        records["c"]["source"] = json!("other");
        records["d"]["expires"] = json!(2);
        let facts = admit(&policy, &records, 2, &BTreeSet::new()).unwrap();
        assert!(facts.values().all(|c| c.support.is_empty()));
        policy["a"]["any"] = json!([["output"]]);
        assert!(order(&admit(&policy, &records, 2, &BTreeSet::new()).unwrap()).is_err());
    }
}
