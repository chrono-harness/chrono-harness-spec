//! Evaluate a finite receiver-declared scope. The caller authenticates observations.
use crate::catalog::{Result, unique_json};
use crate::catalog_policy::{
    Observation, Origin, adoption_identity, advance_queue, bound_correction, claim_status,
    covers_graph, fresh_origin, live_trace, missing_premises, observation, origin,
    original_verdict, path_ready, reassess, receipt_name, receipt_scope, reuse_evaluation,
    same_premises, valid_interval,
};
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
    records: Option<PathBuf>,
    /// Select a claim and verify the receiver's declared purpose.
    #[arg(long, requires = "purpose")]
    claim: Option<String>,
    #[arg(long, requires = "claim")]
    purpose: Option<String>,
    /// Evaluation time, as Unix seconds.
    #[arg(long)]
    at: Option<u64>,
    /// Recompute changed facts relative to an earlier evaluation time.
    #[arg(long)]
    since: Option<u64>,
    /// Simulate the loss of these receipts without rewriting history.
    #[arg(long)]
    withdraw: Vec<String>,
}

// verus-boundary 6d445a371d74f63ba4083e001aee6c54cc1c8ab7461f83fb471d135e6d481feb Reads the caller's selected policy and original observations with duplicate-key rejection.
pub(crate) fn file(path: &Path) -> Result<Value> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    unique_json(&data).map_err(|e| format!("{}: {e}", path.display()))
}

// verus-boundary f090f063d04154db72fe14bcecc6ca2fa8536d125861d63148d60b26f12bfd1f Read a JSON string and pass its original and trimmed forms to receipt_name.
pub(crate) fn name<'a>(v: &'a Value, field: &str) -> Result<&'a str> {
    v[field]
        .as_str()
        .filter(|s| receipt_name(s, s.trim()))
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

// verus-boundary 25c7a02afa382cd0e1acdefcb023143d756282ca22e11285fe8fc422127d6750 Bind JSON observations to receipt_scope, valid_interval, observation and bound_correction before updating claim maps.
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
        // A mismatch must not hide a malformed later field.
        let scope = receipt_scope(
            name(record, "object")? == rule["object"],
            name(record, "revision")? == rule["revision"],
            name(record, "purpose")? == rule["purpose"],
        );
        let issued = record["issued"].as_u64().ok_or("invalid issued time")?;
        let expires = record["expires"].as_u64().ok_or("invalid expiry")?;
        if !valid_interval(issued, expires) {
            return Err(format!("{id}: empty time interval"));
        }
        let readable = record["readable"].as_bool().ok_or("invalid readability")?;
        let trusted = rule["sources"]
            .as_array()
            .unwrap()
            .contains(&record["source"]);
        let kind = name(record, "kind")?;
        match observation(
            kind,
            trusted,
            scope,
            issued,
            expires,
            at,
            readable,
            withdraw.contains(id),
        ) {
            Observation::InvalidKind => return Err(format!("invalid receipt kind {kind}")),
            Observation::Correction => {
                let old = name(record, "target")?;
                let original = &records[old];
                if bound_correction(
                    original["kind"] == "refutes",
                    original["claim"] == claim,
                    original["source"] == source,
                    receipt_scope(
                        original["object"] == record["object"],
                        original["revision"] == record["revision"],
                        original["purpose"] == record["purpose"],
                    ),
                    original["issued"].as_u64(),
                    issued,
                ) {
                    corrections.insert(old.to_string(), id.clone());
                } else {
                    target
                        .rejected
                        .insert(id.clone(), "unbound correction".into());
                }
            }
            Observation::Support => {
                target.support.insert(id.clone());
            }
            Observation::Objection => {
                target.objections.insert(id.clone());
            }
            Observation::Unavailable => {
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

// verus-boundary f67ce62c73e891d08545bfc161c110d8448e1cfb594d978e5c4111ca8143b756 Map named prerequisites and queue storage to advance_queue and covers_graph.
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
            let (remaining, enqueue) =
                advance_queue(*left).ok_or_else(|| format!("extra prerequisite for {child}"))?;
            *left = remaining;
            if enqueue {
                ready.insert(*child);
            }
        }
    }
    if !covers_graph(sorted.len(), claims.len()) {
        return Err("circular claim dependency".into());
    }
    Ok(sorted)
}

// verus-boundary d2946029f2f6365ae13cd199b6024b41c456ad2928bbf68ef77fb5c365b0bf13 Observe receipts and path availability in declaration order for reuse_evaluation, path_ready, missing_premises and claim_status. Serialize changed rows.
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
            if reuse_evaluation(receipts == base["claims"][key]["receipts"], || {
                claim.alternatives.iter().all(|path| {
                    let prior: Vec<_> = path
                        .iter()
                        .map(|d| base["claims"][d]["reusable"] == true)
                        .collect();
                    let now: Vec<_> = path.iter().map(|d| rows[d]["reusable"] == true).collect();
                    same_premises(&prior, &now)
                })
            }) {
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
                missing.push(missing_premises(path, &available))
            }
        }
        let (status, reusable) = claim_status(
            !claim.support.is_empty(),
            !complete.is_empty(),
            !claim.objections.is_empty(),
        );
        rows[key] = json!({"receipts":receipts,"complete":complete,"missing":missing,"status":status,"reusable":reusable});
        if let Some(base) = baseline {
            if base["claims"][key] != rows[key] {
                changed.insert(key.clone());
            }
        }
    }
    json!({"claims":rows,"changed":changed,"evaluated":visited})
}

// verus-boundary aead6042314c5b78529a81b6447adde3dd0ceea7e37b00d88b8c9abe3d705ab2 Decode typed field comparisons for live_trace and adoption_identity and serialize original_verdict.
fn project(claim: &str, rule: &Value, loc: &Value, answer: &Value) -> Result<Value> {
    let request = &loc["request"];
    let source = name(loc, "source")?;
    let condition = name(request, "criterion")?;
    let revision = name(rule, "revision")?;
    let object = name(rule, "object")?;
    let reader = origin(source).ok_or_else(|| format!("{claim}: unsupported origin {source}"))?;
    let (identity, state) = match reader {
        Origin::Trace => (
            live_trace(
                request["candidate"] == revision,
                answer["candidate"] == revision,
                request["repository"].is_string() && request["repository"] == answer["repository"],
                request["run"].is_u64() && request["run"] == answer["run"],
                request["collection_attempt"].is_u64()
                    && request["collection_attempt"] == answer["trace"]["attempt"],
                request["unit"].is_string() && request["unit"] == answer["unit"],
                request.get("collection").is_some(),
            ),
            &answer["criterion_verdict"],
        ),
        Origin::Adoption => (
            adoption_identity(
                request["host_commit"] == revision,
                answer["host_commit"] == revision,
                answer["asset"] == request["asset"],
                answer["report_sha256"].is_string()
                    && answer["report_sha256"] == loc["report_sha256"],
            ),
            &answer["state"],
        ),
    };
    let (refutes, readable) = original_verdict(
        reader,
        state.as_str().unwrap_or_default(),
        identity,
        condition == object,
        answer["criterion"] == object,
    );
    Ok(
        json!({"claim":claim,"object":object,"revision":revision,"purpose":rule["purpose"],"source":source,
        "locator":format!("{source}:{condition}"),"issued":loc["issued"],"expires":loc["expires"],
        "kind":if refutes {"refutes"}else{"supports"},"readable":readable}),
    )
}

// verus-boundary 754b7d4b248a305949d55a1e5c6abe10f19c3e276d246f49f12f726d3f150f9b Look up retained keys for fresh_origin and use the live trace or GitHub adoption reader, preserving failures for projection.
fn originals(
    catalogs: &mut crate::catalog::Catalogs<'_>,
    policy: &Value,
    records: &mut Value,
) -> Result<Value> {
    let mut originals = json!({});
    for (claim, rule) in policy.as_object().ok_or("expected claims")? {
        let Some(locators) = rule.get("origins") else {
            continue;
        };
        for (id, locator) in locators.as_object().ok_or("expected named origins")? {
            if !fresh_origin(id, records.get(id).is_some()) {
                return Err(format!("duplicate or empty origin {id}"));
            }
            let parse = |e: serde_json::Error| format!("{id}: {e}");
            let q = &locator["request"];
            let result = match origin(name(locator, "source")?) {
                Some(Origin::Trace) => crate::trace::query(
                    catalogs,
                    &serde_json::from_value(q.clone()).map_err(parse)?,
                    &crate::concepts::Local(Path::new(".")),
                ),
                Some(Origin::Adoption) => crate::releases::adoption(
                    catalogs,
                    &serde_json::from_value(q.clone()).map_err(parse)?,
                    &crate::releases::GITHUB,
                ),
                None => return Err(format!("{id}: unsupported origin")),
            }
            .unwrap_or_else(|reason| json!({"reason":reason}));
            records[id] = project(claim, rule, locator, &result)?;
            originals[id] = result;
        }
    }
    Ok(originals)
}

// verus-boundary 13dce26031028f3d5ad0936b7fc8f5a7f60fa216971eb3fd71396481389e55ba Reads time, purpose and policy files and uses retained_source and reassess to select records and reevaluation.
pub fn query(catalogs: &mut crate::catalog::Catalogs<'_>, opts: &Options) -> Result<Value> {
    let policy = file(&opts.policy)?;
    if let Some(claim) = &opts.claim {
        if name(&policy[claim], "purpose")? != opts.purpose.as_deref().ok_or("missing purpose")? {
            return Err(format!("{claim}: purpose mismatch"));
        }
    }
    let at = match opts.at {
        Some(t) => t,
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs(),
    };
    let since = opts.since.unwrap_or(at);
    let recompute = reassess(since, at, !opts.withdraw.is_empty())
        .ok_or("comparison starts after evaluation")?;
    let mut records = opts
        .records
        .as_deref()
        .map(file)
        .transpose()?
        .unwrap_or_else(|| json!({}));
    let retained = records.as_object().ok_or("expected records object")?;
    for (id, r) in retained {
        if !crate::catalog_policy::retained_source(r["source"].as_str()) {
            return Err(format!("{id}: live authorities require an original"));
        }
    }
    let declared = admit(&policy, &records, at, &BTreeSet::new())?;
    order(&declared)?;
    let observed = originals(catalogs, &policy, &mut records)?;
    let original = admit(&policy, &records, since, &BTreeSet::new())?;
    let sorted = order(&original)?;
    let base = evaluate(&original, &sorted, None);
    let mut result = if !recompute {
        base
    } else {
        let updated = admit(
            &policy,
            &records,
            at,
            &opts.withdraw.iter().cloned().collect(),
        )?;
        evaluate(&updated, &sorted, Some(&base))
    };
    if let Some(claim) = &opts.claim {
        result["decision"] =
            json!({"claim":claim,"purpose":opts.purpose,"answer":result["claims"][claim]})
    }
    result["at"] = json!(at);
    result["since"] = json!(since);
    result["withdraw"] = json!(opts.withdraw);
    result["scope"] = policy;
    result["originals"] = observed;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_claim_requires_the_declared_subject_and_version() {
        let scope =
            json!({"object":"c","revision":"a","purpose":"verify","sources":["trace"],"any":[]});
        let locator = json!({"source":"trace","issued":1,"expires":3,"request":{"criterion":"c","candidate":"a","repository":"o/r","run":22,"collection_attempt":1,"unit":"u"}});
        let mut response = json!({"criterion":"c","criterion_verdict":"observed","candidate":"a","repository":"o/r","run":22,"unit":"u","trace":{"attempt":1}});
        let inspect = |v: &Value| project("a", &scope, &locator, v).unwrap();
        assert_eq!(inspect(&response)["readable"], true);
        response["candidate"] = json!("other");
        assert_eq!(inspect(&response)["readable"], false);
        response["candidate"] = json!("a");
        response["criterion_verdict"] = json!("unknown");
        assert_eq!(inspect(&response)["readable"], false);
        response["criterion_verdict"] = json!("conflict");
        assert_eq!(inspect(&response)["kind"], "refutes");
        response["trace"]["attempt"] = json!(2);
        assert_ne!(inspect(&response)["kind"], "refutes");
        response["trace"]["attempt"] = json!(1);
        for key in ["repository", "run", "unit", "criterion"] {
            let mut missing = response.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert_eq!(inspect(&missing)["readable"], false);
        }
        let mut archive = locator.clone();
        archive["request"]["collection"] = json!("archive");
        let archived = project("a", &scope, &archive, &response).unwrap();
        assert_eq!(archived["readable"], false);
    }

    #[test]
    fn adoption_verdict_is_bound_to_the_received_report() {
        let rule = json!({"object":"c","revision":"h","purpose":"reuse"});
        let locator = json!({"source":"adoption","report_sha256":"d","issued":1,"expires":3,
            "request":{"criterion":"c","host_commit":"h","asset":"bin"}});
        let answer = json!({"criterion":"c","host_commit":"h","asset":"bin",
            "report_sha256":"d","state":"adopted"});
        let inspect = |v: &Value| project("a", &rule, &locator, v).unwrap();
        let positive = inspect(&answer);
        assert_eq!(positive["readable"], true);
        assert_eq!(positive["kind"], "supports");
        for key in [
            "criterion",
            "host_commit",
            "asset",
            "report_sha256",
            "state",
        ] {
            let mut wrong = answer.clone();
            wrong[key] = json!("other");
            assert_eq!(inspect(&wrong)["readable"], false);
        }
        let mut negative = answer;
        negative["state"] = json!("mismatch");
        assert_eq!(inspect(&negative)["kind"], "refutes");
        assert_eq!(inspect(&negative)["readable"], true);
        negative["report_sha256"] = Value::Null;
        assert_ne!(inspect(&negative)["kind"], "refutes");
        assert_eq!(inspect(&negative)["readable"], false);
        assert_eq!(inspect(&json!({"reason":"unavailable"}))["readable"], false);
    }

    #[test]
    fn assessment_rejects_duplicate_origins_and_reversed_intervals() {
        assert!(!fresh_origin("", false));
        assert!(!fresh_origin("r", true));
        assert!(fresh_origin("r", false));
        assert!(origin("ci").is_none());
        assert_eq!(reassess(4, 3, true), None);
        assert_eq!(reassess(4, 4, false), Some(false));
        assert_eq!(reassess(4, 4, true), Some(true));
        assert_eq!(reassess(4, 5, false), Some(true));
    }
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
    fn admission_checks_interval_before_kind_and_keeps_issued_objections() {
        let (policy, mut records) = setup();
        let empty = BTreeSet::new();
        let lost = BTreeSet::from(["a".to_owned()]);
        let admitted = |rows: &Value, time, withdrawn: &BTreeSet<String>| {
            let claims = admit(&policy, rows, time, withdrawn).unwrap();
            let a = &claims["a"];
            (a.support.contains("a"), a.objections.contains("a"))
        };
        assert_eq!(admitted(&records, 0, &empty), (false, false));
        assert_eq!(admitted(&records, 1, &empty), (true, false));
        assert_eq!(admitted(&records, 1, &lost), (false, false));
        assert_eq!(admitted(&records, 9, &empty), (false, false));
        records["a"]["kind"] = json!("refutes");
        records["a"]["readable"] = json!(false);
        assert_eq!(admitted(&records, 0, &lost), (false, false));
        assert_eq!(admitted(&records, 1, &lost), (false, true));
        assert_eq!(admitted(&records, 9, &lost), (false, true));
        records["a"]["kind"] = json!("other");
        assert_eq!(
            admit(&policy, &records, 0, &lost).err().as_deref(),
            Some("invalid receipt kind other")
        );
        records["a"]["expires"] = json!(1);
        assert_eq!(
            admit(&policy, &records, 0, &lost).err().as_deref(),
            Some("a: empty time interval")
        );
    }
    #[test]
    fn receipt_scope_cannot_hide_a_malformed_field_or_clear_another_objection() {
        let (policy, mut records) = setup();
        records["bad"] = records["a"].clone();
        records["bad"]["kind"] = json!("refutes");
        records["fix"] = records["a"].clone();
        records["fix"]["kind"] = json!("corrects");
        records["fix"]["target"] = json!("bad");
        records["fix"]["issued"] = json!(2);
        let empty = BTreeSet::new();
        for field in ["object", "revision", "purpose"] {
            let mut changed = records.clone();
            changed["fix"][field] = json!("different");
            let admitted = admit(&policy, &changed, 3, &empty).unwrap();
            assert!(admitted["a"].objections.contains("bad"));
            assert_eq!(
                admitted["a"].rejected["fix"],
                "out of scope or unavailable at a"
            );
            changed = records.clone();
            changed["bad"][field] = json!("different");
            let admitted = admit(&policy, &changed, 3, &empty).unwrap();
            assert_eq!(admitted["a"].rejected["fix"], "unbound correction");
            assert_eq!(
                admitted["a"].rejected["bad"],
                "out of scope or unavailable at a"
            );
        }
        let valid = admit(&policy, &records, 3, &empty).unwrap();
        assert_eq!(valid["a"].rejected["bad"], "corrected by fix");
        records["a"]["object"] = json!("different");
        records["a"]["purpose"] = Value::Null;
        assert_eq!(
            admit(&policy, &records, 3, &empty).err().as_deref(),
            Some("invalid purpose")
        );
        for bad in ["", " one", "one ", "one\t"] {
            records["a"]["revision"] = json!(bad);
            assert_eq!(
                admit(&policy, &records, 3, &empty).err().as_deref(),
                Some("invalid revision")
            );
        }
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
    fn out_of_order_correction_and_expiry_match_full_recomputation() {
        let (policy, mut records) = setup();
        records["fix"] = records["a"].clone();
        records["fix"]["kind"] = json!("corrects");
        records["fix"]["target"] = json!("bad");
        records["fix"]["issued"] = json!(4);
        records["fix"]["expires"] = json!(6);
        records["bad"] = records["a"].clone();
        records["bad"]["kind"] = json!("refutes");
        records["c"]["expires"] = json!(5);
        let initial = admit(&policy, &records, 2, &BTreeSet::new()).unwrap();
        let sorted = order(&initial).unwrap();
        let mut base = evaluate(&initial, &sorted, None);
        assert_eq!(base["claims"]["a"]["status"], "conflict");
        for (time, usable) in [(4, true), (5, true), (6, false)] {
            let facts = admit(&policy, &records, time, &BTreeSet::new()).unwrap();
            let local = evaluate(&facts, &sorted, Some(&base));
            assert_eq!(local["claims"], evaluate(&facts, &sorted, None)["claims"]);
            assert_eq!(local["claims"]["output"]["reusable"], usable);
            assert!(!local["evaluated"].as_array().unwrap().contains(&json!("d")));
            base = local;
        }
    }
    #[test]
    fn withdrawal_keeps_missing_occurrences_in_each_declared_path() {
        let (mut policy, records) = setup();
        policy["output"]["any"] = json!([["c", "a", "b", "c"], ["a", "d"], ["b", "a"]]);
        let initial = admit(&policy, &records, 2, &BTreeSet::new()).unwrap();
        let sorted = order(&initial).unwrap();
        let base = evaluate(&initial, &sorted, None);
        let original = &base["claims"]["output"];
        assert_eq!(original["complete"], policy["output"]["any"]);
        assert_eq!(original["missing"], json!([]));
        let lost = BTreeSet::from(["b".to_owned(), "c".to_owned()]);
        let remaining = admit(&policy, &records, 2, &lost).unwrap();
        let partial = evaluate(&remaining, &sorted, Some(&base));
        let row = &partial["claims"]["output"];
        assert_eq!(row["complete"], json!([["a", "d"]]));
        assert_eq!(row["missing"], json!([["c", "b", "c"], ["b"]]));
        assert_eq!(row["reusable"], true);
        assert_eq!(
            partial["claims"],
            evaluate(&remaining, &sorted, None)["claims"]
        );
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
    fn correction_requires_a_newer_matching_refutation() {
        let (mut policy, mut records) = setup();
        policy["a"]["sources"] = json!(["owner", "other"]);
        records["bad"] = records["a"].clone();
        records["bad"]["kind"] = json!("refutes");
        records["fix"] = records["a"].clone();
        records["fix"]["kind"] = json!("corrects");
        records["fix"]["target"] = json!("bad");
        records["fix"]["issued"] = json!(2);
        for (field, value) in [
            ("issued", json!(1)),
            ("source", json!("other")),
            ("target", json!("a")),
            ("target", json!("absent")),
            ("claim", json!("b")),
        ] {
            let mut changed = records.clone();
            changed["fix"][field] = value;
            let facts = admit(&policy, &changed, 3, &BTreeSet::new()).unwrap();
            assert_eq!(facts["a"].objections, BTreeSet::from(["bad".to_owned()]));
            let key = changed["fix"]["claim"].as_str().unwrap();
            assert_eq!(facts[key].rejected["fix"], "unbound correction");
        }
        let facts = admit(&policy, &records, 3, &BTreeSet::new()).unwrap();
        assert!(facts["a"].objections.is_empty());
    }

    #[test]
    fn direct_and_derived_support_do_not_override_an_objection() {
        for (direct, derived) in [(true, false), (false, true), (true, true)] {
            assert_eq!(claim_status(direct, derived, false), ("supported", true));
            assert_eq!(claim_status(direct, derived, true), ("conflict", false));
        }
        assert_eq!(claim_status(false, false, false), ("unknown", false));
        assert_eq!(claim_status(false, false, true), ("refuted", false));
        assert!(!reuse_evaluation(false, || panic!("changed receipts")));
        assert!(!reuse_evaluation(true, || false));
        assert!(reuse_evaluation(true, || true));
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
