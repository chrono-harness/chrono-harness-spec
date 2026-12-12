//! Read original CI records without replaying producers or following arbitrary paths.
use crate::catalog::{Catalogs, Result, unique_json, valid_oid};
use crate::concepts;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Options {
    /// Full ID of a condition of ci/collect-original-reports.
    #[arg(long)]
    criterion: String,
    #[arg(long)]
    repository: String,
    #[arg(long)]
    candidate: String,
    #[arg(long)]
    run: u64,
    /// Attempt confirmed from the collection artifact, independent of the producer.
    #[arg(long)]
    collection_attempt: u64,
    #[arg(long)]
    unit: String,
    /// Extracted collection artifact, rooted at gather.json.
    #[arg(long)]
    collection: PathBuf,
    /// Independently received unit check.json.
    #[arg(long)]
    original: PathBuf,
    /// Reverse the query from this recorded effective input identity.
    #[arg(long)]
    input: Option<String>,
}

// verus-boundary 13ee6bafa041d7dbbd8f62e42d16ceec5632446ced09ad6cbebbe41945246b8c Computes the digest of actual bytes using the SHA-256 library.
pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// verus-boundary aae56a3e28efb0f0f12813aa426c3f9ffc91a2e49acd411e2040cec88adf1f11 Selects a unique named record and preserves its array locator.
fn row<'a>(list: &'a Value, unit: &str, source: &str) -> Result<(usize, &'a Value)> {
    let mut matches = list
        .as_array()
        .ok_or_else(|| format!("{source}: expected array"))?
        .iter()
        .enumerate()
        .filter(|(_, v)| v["unit"] == unit);
    let hit = matches
        .next()
        .ok_or_else(|| format!("{source}: missing {unit}"))?;
    if matches.next().is_some() {
        return Err(format!("{source}: duplicate {unit}"));
    }
    Ok(hit)
}

// verus-boundary 58c1edadcd0b15a394acfa0795cc4ca85f07ad75b79f392e499acabf1c78cd5e Compares the two supplied files to a manifest digest and locates the first differing byte.
fn compare(original: &[u8], copy: &[u8], expected: &Value) -> Value {
    let a = sha(original);
    let b = sha(copy);
    let first = if original == copy {
        None
    } else {
        Some(
            original
                .iter()
                .zip(copy)
                .position(|(x, y)| x != y)
                .unwrap_or(original.len().min(copy.len())),
        )
    };
    json!({"state":if first.is_none() && expected==&a {"equal"}else{"conflict"},
           "expected":expected,"original_sha256":a,"copy_sha256":b,
           "original_bytes":original.len(),"copy_bytes":copy.len(),"first_difference":first})
}

// verus-boundary 53e21789741c1961633753cef30cbeaca223563f4e9df810db2bd3374a3c03e2 Resolves only a manifest-selected path under the specified extracted archive.
fn member(root: &Path, relative: &Path) -> Result<Vec<u8>> {
    let base = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    if relative
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!("invalid member {}", relative.display()));
    }
    let file = base
        .join(relative)
        .canonicalize()
        .map_err(|e| format!("{}: {e}", relative.display()))?;
    if !file.starts_with(base) {
        return Err("archive path escapes collection".into());
    }
    std::fs::read(file).map_err(|e| format!("{}: {e}", relative.display()))
}

// verus-boundary 1abbdeec541f9706d00b4585e0a3da08616448a4d70c5f01d33feef4eac3be47 Reads the two versions of the native production locator, without assigning the current job identity to an older upload.
fn attempt(unit: &Value, run: u64, name: &str, digest: &Value) -> Result<Value> {
    let a = unit["attempt"]
        .as_u64()
        .filter(|&a| a > 0)
        .ok_or("missing production attempt")?;
    if run == 0 || unit["run"] != run {
        return Err("wrong run in gather units".into());
    }
    let latest = unit["latest_job_attempt"].as_u64();
    if unit.get("latest_job_attempt").is_some()
        || unit.get("artifact").is_some()
        || unit.get("report_sha256").is_some()
    {
        if latest.is_none_or(|n| n < a)
            || unit["artifact"] != format!("chrono-unit-{name}-{run}-{a}")
            || &unit["report_sha256"] != digest
        {
            return Err("producer attempt, artifact or digest mismatch".into());
        }
    }
    Ok(
        json!({"attempt":a,"latest_job_attempt":latest,"reused":latest.map(|n|n>a),"job":unit["job_id"],"job_status":unit["conclusion"],"artifact":unit["artifact"]}),
    )
}

// verus-boundary 05c1cf5f31e72f6945d62c34b9a0b21d4eb3d46e4bf6c71d26bc087e42e78c32 Decodes recorded operations and process outcomes without copying arguments, logs or environment variables.
fn operations(report: &Value) -> Result<Vec<Value>> {
    let mut out = vec![];
    for (i, op) in report["tests"]["executed"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let receipt = &op["receipt"];
        let process = &receipt["process"];
        if !op["operation"].is_string()
            || (!receipt.is_null() && receipt["operation"] != op["operation"])
        {
            return Err(format!("operation mismatch at tests/executed/{i}"));
        }
        out.push(json!({"source":format!("check.json#/tests/executed/{i}"),"operation":op["operation"],"status":op["status"],"original":op["original"],
            "process_exit":process["exit_code"],"failure":process["failure"],"stderr_sha256":process["stderr_sha256"],"plan":receipt["plan"],"tool_sha256":process["sha256"]}));
    }
    Ok(out)
}

// verus-boundary 40460d0cdbb9fedeae9b56f809ed0b04543e5008071f36536570aacb69c623ee Joins gather, manifest and runner reports by the supplied fixed run and endpoint identities. The caller authenticates the archives.
fn inspect(opts: &Options) -> Result<Value> {
    let read = |name: &str| member(&opts.collection, Path::new(name));
    let gather = unique_json(&read("gather.json")?)?;
    let g = &gather["result"];
    if gather["schema"] != "chrono-ci-gather/v1"
        || gather["repository"] != opts.repository
        || !valid_oid(&opts.candidate)
        || g["candidate"] != opts.candidate
        || g["status"] != "gathered-unjudged"
        || !g["base"].as_str().is_some_and(valid_oid)
    {
        return Err(
            "gather.json: expected matching repository, candidate, base and completed gathering"
                .into(),
        );
    }
    let raw = read("manifest.json")?;
    if g["manifest_sha256"] != sha(&raw) {
        return Err("manifest.json SHA-256 conflicts with gather.json".into());
    }
    let manifest = unique_json(&raw)?;
    if manifest["schema"] != "chrono-ci-collection/v1"
        && manifest["schema"] != "chrono-full-collection/v1"
    {
        return Err("unsupported collection manifest".into());
    }
    let (i, u) = row(&g["units"], &opts.unit, "gather.json#/result/units")?;
    let (j, r) = row(&manifest["reports"], &opts.unit, "manifest.json#/reports")?;
    let mut producer = attempt(u, opts.run, &opts.unit, &r["sha256"])?;
    if producer["attempt"]
        .as_u64()
        .is_none_or(|a| a > opts.collection_attempt)
        || producer["latest_job_attempt"]
            .as_u64()
            .is_some_and(|n| n > opts.collection_attempt)
    {
        return Err("attempt later than collection".into());
    }
    producer["collection_attempt"] = json!(opts.collection_attempt);
    producer["from_earlier_attempt"] = json!(
        producer["attempt"]
            .as_u64()
            .is_some_and(|n| n < opts.collection_attempt)
    );
    let path = r["path"].as_str().ok_or("missing report path")?;
    let prefix = g["manifest_path"]
        .as_str()
        .and_then(|p| p.strip_suffix("manifest.json"))
        .ok_or("missing manifest path")?;
    let rel = path
        .strip_prefix(prefix)
        .ok_or("report not in manifest directory")?;
    if !rel.ends_with(&format!(
        "/{}/{}/{}/check.json",
        opts.unit, opts.run, producer["attempt"]
    )) {
        return Err(format!("wrong unit or run binding at {rel}"));
    }
    let original = std::fs::read(&opts.original).map_err(|e| {
        format!(
            "{}: {e}, retrieve original for attempt {}",
            opts.original.display(),
            producer["attempt"]
        )
    })?;
    let copy = read(rel)?;
    let comparison = compare(&original, &copy, &r["sha256"]);
    let mut result = json!({"state":comparison["state"],"producer":producer,"gather":g["status"],"comparison":comparison,
        "sources":{"job":format!("gather.json#/result/units/{i}"),"manifest_sha256":g["manifest_sha256"],
         "report":format!("manifest.json#/reports/{j}"),"copy":path,"original":opts.original}});
    if comparison["state"] != "equal" {
        return Ok(result);
    }
    let unit = unique_json(&original)?;
    let aggregate = unique_json(&read("check.json")?)?;
    for report in [&unit, &aggregate] {
        if report["candidate"] != g["candidate"] || report["base"] != g["base"] {
            return Err("check.json: base or candidate mismatch".into());
        }
    }
    if unit["execution_scope"]["unit"] != opts.unit
        || unit["execution_scope"]["kind"] != "unit"
        || aggregate["execution_scope"]["kind"] != "collect"
        || aggregate["execution_scope"]["manifest"] != g["manifest_path"]
        || !r["runner_sha256"].is_string()
        || unit["runner"]["sha256"] != r["runner_sha256"]
        || !r["judge_sha256"].is_string()
        || unit["judge_sha256"] != r["judge_sha256"]
    {
        return Err("check.json: unit, scope or tool identity mismatch".into());
    }
    let input = &unit["effective_inputs"]["identity"];
    if opts
        .input
        .as_ref()
        .is_some_and(|expected| input != expected)
    {
        return Err("wrong effective_inputs.identity: obtain matching input snapshot".into());
    }
    result["input"] = json!({"identity":input,"complete":unit["effective_inputs"]["completeness_proven"],"context":unit["request"]["context"],"request":unit["request"]["request_id"]});
    result["operations"] = json!(operations(&unit)?);
    result["judgment"] = json!({"unit_status":unit["status"],"aggregate_status":aggregate["status"],"source":"check.json#/status",
        "acceptance":aggregate["unit_evidence"]["acceptance"],"input_closure":aggregate["unit_evidence"]["input_closure"]});
    result["scope"] = json!(
        "report bytes only; individual causal attribution requires the operation input receipt"
    );
    Ok(result)
}

// verus-boundary be5e99a446df69ea32b1e8a22a170c30b0a3fa6d0bfdac430ea9a7d61ef8f7ec Resolves a pinned catalog condition and reports the scope of incoming product relationships separately from runner evidence.
pub fn query(catalogs: &mut Catalogs<'_>, opts: &Options) -> Result<Value> {
    if !opts.criterion.starts_with("ci/collect-original-reports@")
        || !opts
            .criterion
            .ends_with(":criterion:b635307fda9c28632122ecffb1627c751a4832de")
    {
        return Err("expected fixed ci/collect-original-reports byte-equality criterion".into());
    }
    let graph = concepts::query(
        catalogs,
        &concepts::Options {
            start: Some(opts.criterion.clone()),
            reverse: true,
            fragment: vec![],
            relation: vec!["acceptance".into(), "requires".into()],
        },
    )?;
    let trace =
        inspect(opts).unwrap_or_else(|reason| json!({"state":"unverified","reason":reason}));
    Ok(
        json!({"schema":"chrono-trace/v1","criterion":opts.criterion,"run":opts.run,"candidate":opts.candidate,"repository":opts.repository,"unit":opts.unit,
        "direction":if opts.input.is_some(){"input-to-condition"}else{"condition-to-input"},"trace":trace,"catalog":graph}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_must_match_each_other_and_the_publication() {
        let wanted = json!(sha(b"abc"));
        assert_eq!(compare(b"abc", b"abc", &wanted)["state"], "equal");
        assert_eq!(compare(b"abc", b"axc", &wanted)["first_difference"], 1);
        assert_eq!(compare(b"abc", b"ab", &wanted)["first_difference"], 2);
        assert_eq!(compare(b"ab", b"ab", &wanted)["state"], "conflict");
    }
    #[test]
    fn missing_production_fields_cannot_be_inferred_from_a_job() {
        let mut u = json!({"unit":"x","attempt":1,"run":4});
        assert_eq!(
            attempt(&u, 4, "x", &json!("d")).unwrap()["reused"],
            Value::Null
        );
        u["latest_job_attempt"] = json!(2);
        u["artifact"] = json!("chrono-unit-x-4-1");
        u["report_sha256"] = json!("d");
        assert_eq!(attempt(&u, 4, "x", &json!("d")).unwrap()["reused"], true);
        assert!(attempt(&u, 4, "x", &json!("z")).is_err());
        assert!(attempt(&u, 3, "x", &json!("d")).is_err());
        assert!(row(&json!([u, u]), "x", "m").is_err());
        u["attempt"] = json!(3);
        assert!(attempt(&u, 4, "x", &json!("d")).is_err());
    }
    #[test]
    fn independent_operation_failures_remain_distinct() {
        let mut r = json!({"tests":{"executed":[{"operation":"a","receipt":{"operation":"a","process":{"exit_code":1}}},{"operation":"b","receipt":{"operation":"b","process":{"exit_code":2}}}]}});
        let rows = operations(&r).unwrap();
        assert_eq!(rows[0]["process_exit"], 1);
        assert_eq!(rows[1]["process_exit"], 2);
        r["tests"]["executed"][1]["operation"] = json!("wrong");
        assert!(operations(&r).is_err());
    }
}
