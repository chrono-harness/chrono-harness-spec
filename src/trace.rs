//! Read original CI records without replaying producers or following arbitrary paths.
use crate::catalog::{Catalogs, Result, unique_json, valid_oid};
use crate::catalog_policy::{
    TraceContract, TraceSource, archive_state, first_difference, independent_report,
    terminal_process, trace_source,
};
use crate::catalog_policy::{
    archive_revisions, archive_scope, collection_manifest, collection_path, earlier_report,
    gathered_archive, operation_receipt, producer_attempt, read_member, unique_report,
};
use crate::catalog_policy::{
    first_matching, producer_identity, resolved_trace, run_identity, selected_operation,
    standalone_failure, standalone_identity, trace_candidate, trace_direction, trace_input,
    without_operation,
};
use crate::concepts;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(clap::Args, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// Narrow the query to a pinned catalog criterion.
    #[arg(long)]
    criterion: Option<String>,
    #[arg(long)]
    repository: String,
    #[arg(long)]
    candidate: Option<String>,
    #[arg(long)]
    run: u64,
    /// Attempt confirmed from the collection artifact, independent of the producer.
    #[arg(long)]
    collection_attempt: u64,
    #[arg(long)]
    unit: Option<String>,
    #[arg(long, conflicts_with = "collection")]
    job_id: Option<u64>,
    #[arg(long, conflicts_with = "collection")]
    failure_id: Option<String>,
    /// Extracted collection artifact, rooted at gather.json.
    #[arg(long,requires_all=["candidate","original","unit"])]
    collection: Option<PathBuf>,
    /// Independently received unit check.json.
    #[arg(long, requires = "collection")]
    original: Option<PathBuf>,
    /// Reverse the query from this recorded effective input identity.
    #[arg(long)]
    input: Option<String>,
}

struct Archive<'a> {
    repository: &'a str,
    candidate: &'a str,
    run: u64,
    collection_attempt: u64,
    unit: &'a str,
    collection: &'a Path,
    original: &'a Path,
    input: Option<&'a str>,
}

// verus-boundary 13ee6bafa041d7dbbd8f62e42d16ceec5632446ced09ad6cbebbe41945246b8c Computes the digest of actual bytes using the SHA-256 library.
pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// verus-boundary fa6874cea8fa5a7806a5f7ed16bf28f2fdb73126b9329f28258fee855c157465 Supply matching JSON rows with their array locators to unique_report.
fn row<'a>(list: &'a Value, unit: &str, source: &str) -> Result<(usize, &'a Value)> {
    let mut matches = list
        .as_array()
        .ok_or_else(|| format!("{source}: expected array"))?
        .iter()
        .enumerate()
        .filter(|(_, v)| v["unit"] == unit);
    unique_report(matches.next(), matches.next().is_some())
        .map_err(|reason| format!("{source}: {reason} {unit}"))
}

// verus-boundary fdb65a75fa530ce194b3f6b643f65a81afe9ac2f510962a4f71f137dc6324146 Hash supplied bytes and serialize first_difference and archive_state with the manifest digest.
fn compare(original: &[u8], copy: &[u8], expected: &Value) -> Value {
    let a = sha(original);
    let b = sha(copy);
    let first = first_difference(original, copy);
    json!({"state":archive_state(first, expected == &a),
           "expected":expected,"original_sha256":a,"copy_sha256":b,
           "original_bytes":original.len(),"copy_bytes":copy.len(),"first_difference":first})
}

// verus-boundary 26c8bc873cda7fcbd805db0dcef9f56d6ea4c2ac30df80bb056cd168d1fcc200 Supply path components, canonical containment and file reads to read_member.
fn member(root: &Path, relative: &Path) -> Result<Vec<u8>> {
    let base = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let describe = |e| format!("{}: {e}", relative.display());
    read_member(
        relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_))),
        || format!("invalid member {}", relative.display()),
        || {
            let file = base.join(relative).canonicalize().map_err(describe)?;
            let inside = file.starts_with(&base);
            Ok((file, inside))
        },
        |file| std::fs::read(file).map_err(describe),
    )
}

// verus-boundary 3e16caef0237b98fca25f75196802e08fec0011069a41029e2474b1809292b25 Decode the production locator and serialize the reuse observation from producer_attempt.
fn attempt(unit: &Value, run: u64, name: &str, digest: &Value) -> Result<Value> {
    let a = unit["attempt"]
        .as_u64()
        .filter(|&a| a > 0)
        .ok_or("missing production attempt")?;
    let latest = unit["latest_job_attempt"].as_u64();
    let extended = unit.get("latest_job_attempt").is_some()
        || unit.get("artifact").is_some()
        || unit.get("report_sha256").is_some();
    let reused = producer_attempt(
        run,
        unit["run"] == run,
        a,
        latest,
        extended,
        unit["artifact"] == format!("chrono-unit-{name}-{run}-{a}"),
        &unit["report_sha256"] == digest,
    )?;
    Ok(
        json!({"attempt":a,"latest_job_attempt":latest,"reused":reused,"job":unit["job_id"],"job_status":unit["conclusion"],"artifact":unit["artifact"]}),
    )
}

// verus-boundary 2ff9ec2b19f495b62151999b6b01f60186e9218c2f7f5d696bd49f3916cf3e12 Pass native receipt field comparisons to operation_receipt and retain process outcomes and locators.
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
        if !operation_receipt(
            op["operation"].is_string(),
            !receipt.is_null(),
            receipt["operation"] == op["operation"],
        ) {
            return Err(format!("operation mismatch at tests/executed/{i}"));
        }
        out.push(json!({"source":format!("check.json#/tests/executed/{i}"),"operation":op["operation"],"status":op["status"],"original":op["original"],
            "process_exit":process["exit_code"],"failure":process["failure"],"stderr_sha256":process["stderr_sha256"],"plan":receipt["plan"],"tool_sha256":process["sha256"]}));
    }
    Ok(out)
}

// verus-boundary 7324211185fa0152f9ceda46d8df589f0694dd4c62c6bbe3dfa2dfc7ed344a6d Supply decoded JSON, hashes and path components to collection_manifest, collection_path, archive_revisions and archive_scope and join reports.
fn inspect(opts: &Archive<'_>) -> Result<Value> {
    let read = |name: &str| member(&opts.collection, Path::new(name));
    let gather = unique_json(&read("gather.json")?)?;
    let g = &gather["result"];
    if !gathered_archive(
        gather["schema"] == "chrono-ci-gather/v1",
        gather["repository"] == opts.repository,
        valid_oid(&opts.candidate),
        g["candidate"] == opts.candidate,
        g["status"] == "gathered-unjudged",
        g["base"].as_str().is_some_and(valid_oid),
    ) {
        return Err(
            "gather.json: expected matching repository, candidate, base and completed gathering"
                .into(),
        );
    }
    let raw = read("manifest.json")?;
    let manifest = collection_manifest(g["manifest_sha256"] == sha(&raw), || {
        let value = unique_json(&raw)?;
        let ci = value["schema"] == "chrono-ci-collection/v1";
        let full = value["schema"] == "chrono-full-collection/v1";
        Ok((value, ci, full))
    })?;
    let (i, u) = row(&g["units"], &opts.unit, "gather.json#/result/units")?;
    let (j, r) = row(&manifest["reports"], &opts.unit, "manifest.json#/reports")?;
    let mut producer = attempt(u, opts.run, &opts.unit, &r["sha256"])?;
    let earlier = earlier_report(
        producer["attempt"].as_u64(),
        producer["latest_job_attempt"].as_u64(),
        opts.collection_attempt,
    )
    .ok_or("attempt later than collection")?;
    producer["collection_attempt"] = json!(opts.collection_attempt);
    producer["from_earlier_attempt"] = json!(earlier);
    let path = r["path"].as_str().ok_or("missing report path")?;
    let prefix = g["manifest_path"]
        .as_str()
        .and_then(|p| p.strip_suffix("manifest.json"))
        .ok_or("missing manifest path")?;
    let rel = collection_path(
        path.strip_prefix(prefix).map(|rel| {
            let suffix = format!("/{}/{}/{}/check.json", opts.unit, opts.run, producer["attempt"]);
            (rel, rel.ends_with(&suffix))
        }),
        |rel| format!("wrong unit or run binding at {rel}"),
    )?;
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
    if !archive_revisions(
        unit["base"] == g["base"],
        unit["candidate"] == g["candidate"],
        aggregate["base"] == g["base"],
        aggregate["candidate"] == g["candidate"],
    ) {
        return Err("check.json: base or candidate mismatch".into());
    }
    if !archive_scope(
        unit["execution_scope"]["unit"] == opts.unit,
        unit["execution_scope"]["kind"] == "unit",
        aggregate["execution_scope"]["kind"] == "collect",
        aggregate["execution_scope"]["manifest"] == g["manifest_path"],
        r["runner_sha256"].is_string() && unit["runner"]["sha256"] == r["runner_sha256"],
        r["judge_sha256"].is_string() && unit["judge_sha256"] == r["judge_sha256"],
    ) {
        return Err("check.json: unit, scope or tool identity mismatch".into());
    }
    let input = &unit["effective_inputs"]["identity"];
    if !trace_input(opts.input.is_some(), opts.input.is_some_and(|v| input == v), false) {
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

// verus-boundary f18ef82688c1ef49c99adee97e77a4f8a479e830ec300bc5cfa8781989bf52cf Supplies parsed records to first_matching and trace_registered, dispatches archive or live requests and serializes trace_direction and observations.
pub fn query(catalogs: &mut Catalogs<'_>, opts: &Options, host: &dyn concepts::Host) -> Result<Value> {
    let mut graph = concepts::trace_catalog(catalogs, opts.criterion.as_deref())?;
    let trace = if let Some(collection) = &opts.collection {
        let archive = Archive {
            repository: &opts.repository,
            candidate: opts.candidate.as_deref().ok_or("missing candidate")?,
            run: opts.run,
            collection_attempt: opts.collection_attempt,
            unit: opts.unit.as_deref().ok_or("missing unit")?,
            collection,
            original: opts.original.as_deref().ok_or("missing original")?,
            input: opts.input.as_deref(),
        };
        inspect(&archive).unwrap_or_else(|reason| json!({"state":"unverified","reason":reason}))
    } else {
        let independent = first_matching(graph["entries"].as_array().unwrap(), |e| {
            e["contracts"][0]["contract"] == "report-bytes/v1" && e["incomplete"] == false
        }).is_some();
        live(host, opts, independent)?
    };
    let mut selected = json!("unknown");
    for item in graph["entries"].as_array_mut().unwrap() {
        let entries = item["contracts"].as_array().unwrap();
        let result =
            if !crate::catalog_policy::trace_registered(entries.len(), item["incomplete"] != false)
            {
                json!({"state":"unknown","reason":"missing, incomplete or ambiguous registration"})
            } else {
                assess(entries[0]["contract"].as_str().unwrap(), &trace)
            };
        if opts.criterion.is_some() {
            selected = result["state"].clone()
        }
        item["observation"] = result;
    }
    Ok(
        json!({"schema":"chrono-trace/v1","criterion":opts.criterion,"run":opts.run,"candidate":opts.candidate.as_deref().or_else(||trace["judgment"]["candidate"].as_str()),"repository":opts.repository,"unit":opts.unit,
        "direction":trace_direction(opts.input.is_some(), opts.failure_id.is_some(), opts.criterion.is_some()),
        "trace":trace,"catalog":graph,"criterion_verdict":selected}),
    )
}

// verus-boundary 97d5eec71ac1ee4a4505a5880edd5b8fae381462bbb7453bd4feb7898c07386c Decode units and operations for trace_source, trace_order, terminal_process and independent_report and retain the original JSON pointers.
fn assess(contract: &str, trace: &Value) -> Value {
    let unknown = |reason: &str| json!({"state":"unknown","reason":reason});
    let standalone = trace["standalone"].is_object();
    let source = match trace_source(
        contract,
        trace.get("state").is_some(),
        trace["state"].as_str().unwrap_or_default(),
        trace["status"] == "resolved",
        standalone,
    ) {
        Err(reason) => return unknown(reason),
        Ok(TraceSource::ArchiveMatch) => {
            return json!({"state":"observed","source":"/trace/comparison","scope":"supplied bytes only"});
        }
        Ok(TraceSource::ArchiveConflict) => {
            return json!({"state":"conflict","source":"/trace/comparison"});
        }
        Ok(TraceSource::Live(source)) => source,
    };
    let units = if standalone {
        std::slice::from_ref(trace)
    } else if let Some(list) = trace["units"].as_array().filter(|l| !l.is_empty()) {
        list
    } else {
        return unknown("missing producer");
    };
    let mut sources = vec![];
    for (i, u) in units.iter().enumerate() {
        let path = if standalone {
            "/trace".to_owned()
        } else {
            format!("/trace/units/{i}")
        };
        match source {
            TraceContract::Attempts => {
                let (Some(p), Some(l), Some(c)) = (
                    u["attempt"].as_u64(),
                    u["latest_job_attempt"].as_u64(),
                    trace["attempt"].as_u64(),
                ) else {
                    return unknown(&format!("{path}: missing attempt"));
                };
                if !crate::catalog_policy::trace_order(p, l, c) {
                    return json!({"state":"conflict","source":path,"reason":"attempt order"});
                }
                sources.push(path);
            }
            TraceContract::Process => {
                for (j, op) in u["operations"].as_array().into_iter().flatten().enumerate() {
                    let p = &op["process"];
                    if terminal_process(
                        p["state"] == "observed",
                        op["operation"].is_string(),
                        p["declared_stdin_sha256"].is_string(),
                        p["exit_code"].is_number(),
                        p["exit_signal"].is_number(),
                        p["failure_code"].is_string(),
                    ) {
                        sources.push(format!("{path}/operations/{j}/process"));
                    }
                }
            }
            TraceContract::Bytes => match independent_report(
                u["report_bytes_equal"].as_bool(),
                u["original_report_sha256"].is_string(),
                u["report_sha256"].is_string(),
                u["original_report_sha256"] == u["report_sha256"],
            ) {
                Some(false) => {
                    return json!({"state":"conflict","source":format!("{path}/original_report_sha256")});
                }
                None => return unknown(&format!("{path}: missing independent original")),
                Some(true) => sources.push(format!("{path}/report_bytes_equal")),
            },
        }
    }
    if sources.is_empty() {
        return unknown("missing operation receipt");
    }
    json!({"state":"observed","sources":sources,"scope":"only the linked records, not universal acceptance or inferred reads"})
}

// verus-boundary 1382788f9ea5d75979c79ac6b9fb8d72e1355824cb2ecacee1332b2558489730 Reads native CI response fields for run_identity, resolved_trace, trace_candidate and producer filters, retaining original diagnostics.
fn live(host: &dyn concepts::Host, opts: &Options, independent: bool) -> Result<Value> {
    let mut request =
        json!({"repository":opts.repository,"run_id":opts.run,"attempt":opts.collection_attempt});
    if independent {
        request["verify_originals"] = json!(true)
    }
    if let Some(unit) = &opts.unit {
        request["unit"] = json!(unit)
    }
    if let Some(job) = opts.job_id {
        request["job_id"] = json!(job)
    }
    if let Some(failure) = &opts.failure_id {
        request["failure_id"] = json!(failure)
    }
    let mut result = unique_json(&host.call("chrono-ci", &["trace-run-v1"], Some(&request))?)?;
    if !run_identity(
        result["schema"] == "chrono-ci-trace/v1",
        result["repository"] == opts.repository,
        result["run_id"] == opts.run,
        result["attempt"] == opts.collection_attempt,
    ) {
        return Err("wrong run or producer response".into());
    }
    if !resolved_trace(result["status"].as_str().unwrap_or_default())? {
        return Ok(result);
    }
    trace_candidate(
        result["judgment"]["candidate"].as_str().filter(|v| valid_oid(v)),
        opts.candidate.as_deref(),
    )?;
    if let Some(native) = result.get("standalone").filter(|v| !v.is_null()) {
        if !standalone_identity(
            native["attempt"] == opts.collection_attempt,
            opts.unit.is_some(),
            native["report_sha256"].is_string(),
            native["request_id"].is_string(),
            opts.job_id.is_none_or(|id| native["job_id"] == id),
            !result["collection"].is_null(),
            !result["manifest"].is_null(),
            result["units"].as_array().is_some_and(Vec::is_empty),
        ) {
            return Err("mismatched standalone report".into());
        }
        let operations = result["operations"]
            .as_array_mut()
            .ok_or("missing standalone operations")?;
        operations.retain(|op| selected(op, opts, false));
        if !operations.is_empty() {
            return Ok(result);
        }
        let resolved = without_operation(opts.input.is_some(), opts.failure_id.is_some(), || {
            opts.failure_id.as_ref().is_some_and(|id| {
                let judgment = &result["judgment"];
                let failure = &judgment["failure"];
                let mut matches = judgment["results"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter(|(_, row)| row["id"] == *id && row["status"] == "failed");
                let Some((index, row)) = matches.next() else {
                    return false;
                };
                standalone_failure(
                    matches.next().is_none(),
                    failure["result"] == *row,
                    failure["source"] == format!("check.json#/response/results/{index}"),
                )
            })
        });
        if !resolved {
            result["status"] = json!("missing");
            result["diagnostics"] = json!(["no matching standalone operation"]);
        }
        return Ok(result);
    }
    let units = result["units"]
        .as_array_mut()
        .ok_or("missing unit evidence")?;
    let mut seen = std::collections::BTreeSet::new();
    for unit in units.iter() {
        let key = unit["unit"].as_str().ok_or("missing unit name")?;
        if !producer_identity(
            seen.insert(key),
            opts.unit.as_deref().is_none_or(|u| u == key),
            opts.job_id.is_none_or(|job| unit["job_id"] == job),
            unit["attempt"].as_u64(),
            opts.collection_attempt,
        ) {
            return Err(format!("ambiguous or mismatched producer: {key}"));
        }
    }
    units.retain_mut(|u| {
        let unit_match = trace_input(
            opts.input.is_some(),
            opts.input
                .as_ref()
                .is_some_and(|id| u["inputs"]["request_digest"] == *id),
            opts.input
                .as_ref()
                .is_some_and(|id| u["inputs"]["identity"] == *id),
        );
        let mut operation_match = false;
        if let Some(ops) = u["operations"].as_array_mut() {
            ops.retain(|op| {
                let keep = selected(op, opts, unit_match);
                operation_match |= keep;
                keep
            });
        }
        operation_match || unit_match
    });
    if units.is_empty() {
        result["status"] = json!("missing");
        result["diagnostics"] = json!(["no matching unit input"]);
    }
    Ok(result)
}

// verus-boundary 54b9556888c3cad197e9f305317bad1a33fd876343b571502f513db2cc5d19f0 Compare native stdin digests and operation fields for trace_input and selected_operation.
fn selected(op: &Value, opts: &Options, unit_match: bool) -> bool {
    let process = &op["process"];
    let input = trace_input(
        opts.input.is_some(),
        opts.input
            .as_ref()
            .is_some_and(|id| process["stdin_write"]["sha256"] == *id),
        opts.input
            .as_ref()
            .is_some_and(|id| process["declared_stdin_sha256"] == *id),
    );
    selected_operation(
        unit_match,
        input,
        opts.failure_id.is_some(),
        opts.failure_id
            .as_ref()
            .is_some_and(|id| op["operation"] == *id),
        op["status"] == "passed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_inspection_binds_both_reports_before_exposing_operations() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("collection");
        let original = temp.path().join("original.json");
        let copy = root.join("downloads/x/4/1/check.json");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        let candidate = "a".repeat(40);
        let base = "b".repeat(40);
        let opts = Archive {
            repository: "org/repo",
            candidate: &candidate,
            run: 4,
            collection_attempt: 2,
            unit: "x",
            collection: &root,
            original: &original,
            input: Some("snapshot"),
        };
        let unit = json!({
            "candidate":candidate,"base":base,"execution_scope":{"kind":"unit","unit":"x"},
            "runner":{"sha256":"r"},"judge_sha256":"j",
            "effective_inputs":{"identity":"snapshot","completeness_proven":true},
            "tests":{"executed":[{"operation":"verify","status":"failed",
                "receipt":{"operation":"verify","process":{"exit_code":7}}}]}
        });
        let aggregate = json!({"candidate":candidate,"base":base,"status":"failed",
            "execution_scope":{"kind":"collect","manifest":"bundle/manifest.json"}});
        let manifest = json!({"schema":"chrono-ci-collection/v1","reports":[{"unit":"y"},
            {"unit":"x","path":"bundle/downloads/x/4/1/check.json","runner_sha256":"r","judge_sha256":"j"}]});
        let write = |unit: &Value, aggregate: &Value, mut manifest: Value| {
            let bytes = serde_json::to_vec(unit).unwrap();
            let digest = sha(&bytes);
            std::fs::write(&original, &bytes).unwrap();
            std::fs::write(&copy, &bytes).unwrap();
            std::fs::write(root.join("check.json"), aggregate.to_string()).unwrap();
            manifest["reports"][1]["sha256"] = json!(digest);
            let raw = serde_json::to_vec(&manifest).unwrap();
            let gather = json!({"schema":"chrono-ci-gather/v1","repository":"org/repo",
                "result":{"candidate":candidate,"base":base,"status":"gathered-unjudged",
                    "manifest_path":"bundle/manifest.json","manifest_sha256":sha(&raw),
                    "units":[{"unit":"x","attempt":1,"run":4,"latest_job_attempt":2,
                        "artifact":"chrono-unit-x-4-1","report_sha256":digest}]}});
            std::fs::write(root.join("manifest.json"), raw).unwrap();
            std::fs::write(root.join("gather.json"), gather.to_string()).unwrap();
        };
        for schema in ["chrono-ci-collection/v1", "chrono-full-collection/v1"] {
            let mut m = manifest.clone();
            m["schema"] = json!(schema);
            write(&unit, &aggregate, m);
            let result = inspect(&opts).unwrap();
            assert_eq!(result["state"], "equal");
            assert_eq!(result["producer"]["reused"], true);
            assert_eq!(result["producer"]["from_earlier_attempt"], true);
            assert_eq!(result["sources"]["report"], "manifest.json#/reports/1");
            assert_eq!(result["operations"][0]["process_exit"], 7);
            assert_eq!(result["judgment"]["aggregate_status"], "failed");
        }
        assert!(inspect(&Archive { input: None, ..opts }).is_ok());
        assert_eq!(
            inspect(&Archive { input: Some("other"), ..opts }).unwrap_err(),
            "wrong effective_inputs.identity: obtain matching input snapshot"
        );
        std::fs::write(&copy, b"other").unwrap();
        std::fs::remove_file(root.join("check.json")).unwrap();
        let conflict = inspect(&opts).unwrap();
        assert_eq!(conflict["state"], "conflict");
        assert_eq!(conflict["comparison"]["first_difference"], 0);
        assert!(conflict.get("operations").is_none());
        std::fs::write(root.join("manifest.json"), b"{").unwrap();
        assert_eq!(inspect(&opts).unwrap_err(), "manifest.json SHA-256 conflicts with gather.json");
        for key in ["base", "candidate"] {
            for change_unit in [true, false] {
                let (mut u, mut a) = (unit.clone(), aggregate.clone());
                let changed = if change_unit { &mut u } else { &mut a };
                changed[key] = json!("c".repeat(40));
                write(&u, &a, manifest.clone());
                assert_eq!(inspect(&opts).unwrap_err(), "check.json: base or candidate mismatch");
            }
        }
        for (ptr, value, expected) in [
            ("/schema", "unsupported", "unsupported collection manifest"),
            ("/reports/1/path", "other/downloads/x/4/1/check.json", "report not in manifest directory"),
            ("/reports/1/path", "bundle/downloads/x/4/2/check.json", "wrong unit or run binding at downloads/x/4/2/check.json"),
            ("/reports/1/runner_sha256", "j", "check.json: unit, scope or tool identity mismatch"),
            ("/reports/1/judge_sha256", "r", "check.json: unit, scope or tool identity mismatch"),
        ] {
            let mut m = manifest.clone();
            *m.pointer_mut(ptr).unwrap() = json!(value);
            write(&unit, &aggregate, m);
            assert_eq!(inspect(&opts).unwrap_err(), expected);
        }
    }

    #[test]
    fn archive_member_checks_the_resolved_path_before_reading() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("collection");
        let outside = temp.path().join("collection-old");
        std::fs::create_dir_all(root.join("reports")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(root.join("reports/check.json"), b"observed").unwrap();
        std::fs::write(outside.join("check.json"), b"unrelated").unwrap();
        let read = |name: &str| member(&root, Path::new(name));
        assert_eq!(read("reports/check.json").unwrap(), b"observed");
        for invalid in [
            "../collection-old/check.json",
            "missing/../check.json",
            "/report",
        ] {
            assert_eq!(
                read(invalid).unwrap_err(),
                format!("invalid member {invalid}")
            );
        }
        assert!(read("absent").unwrap_err().starts_with("absent: "));
        assert!(read("reports").unwrap_err().starts_with("reports: "));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&outside, root.join("outside")).unwrap();
            symlink("reports", root.join("inside")).unwrap();
            assert_eq!(
                read("outside/check.json").unwrap_err(),
                "archive path escapes collection"
            );
            assert_eq!(read("inside/check.json").unwrap(), b"observed");
        }
    }
    #[test]
    fn trace_query_keeps_aggregate_findings_separate_from_named_operations() {
        struct Reader;
        impl crate::catalog::FixedCatalogReader for Reader {
            fn read(&self, _: &str, _: &str, _: Option<&Path>) -> Result<Vec<u8>> {
                panic!("unexpected remote catalog")
            }
        }
        struct Host(Value, Value);
        impl concepts::Host for Host {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                assert_eq!(tool, "chrono-ci");
                assert_eq!(args, ["trace-run-v1"]);
                assert_eq!(input, Some(&self.0));
                Ok(self.1.to_string().into_bytes())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let spec = dir.path().join("spec");
        std::fs::create_dir(&spec).unwrap();
        let doc = json!({"schema":2,"repository":crate::catalog::MAIN,
            "requirements":[{"id":"main/collect","title":"Collect reports","behavior":"Preserve originals",
                "acceptance":["Show status"],"requires":[]}],"deliveries":[]});
        let criterion = format!("main/collect@{}:criterion:{}", concepts::label(&doc),
            concepts::label(&doc["requirements"][0]["acceptance"][0]));
        std::fs::write(spec.join("sources.json"), r#"{"schema":1,"repositories":{}}"#).unwrap();
        std::fs::write(spec.join("catalog.json"), doc.to_string()).unwrap();
        let mut catalogs = Catalogs::open(&spec, None, &[], &Reader).unwrap();
        let rev = "c".repeat(40);
        let mut options: Options = serde_json::from_value(json!({
            "repository":"o/r","run":12,"collection_attempt":2,"job_id":231
        })).unwrap();
        let mut host = Host(
            json!({"repository":"o/r","run_id":12,"attempt":2,"job_id":231}),
            json!({"schema":"chrono-ci-trace/v1","repository":"o/r","run_id":12,"attempt":2,
                "status":"resolved","judgment":{"candidate":rev,"findings":[{"code":"E_RECEIPT"}]},
                "units":[{"unit":"a","attempt":1,"job_id":231,"operations":[
                    {"operation":"read","status":"passed"},
                    {"operation":"write","status":"failed","process":{"declared_stdin_sha256":"s"}}]}]}),
        );
        let run = query(&mut catalogs, &options, &host).unwrap();
        assert_eq!(run["direction"], "run-to-condition");
        assert_eq!(run["candidate"], rev);
        options.criterion = Some(criterion.clone());
        let view = query(&mut catalogs, &options, &host).unwrap();
        assert_eq!(view["direction"], "condition-to-input");
        assert_eq!(view["catalog"]["entries"][0]["criterion"], criterion);
        assert_eq!(view["catalog"]["entries"][0]["observation"]["state"], "unknown");
        assert_eq!(view["criterion_verdict"], "unknown");
        options.failure_id = Some("E_RECEIPT".into());
        host.0["failure_id"] = json!("E_RECEIPT");
        let finding = query(&mut catalogs, &options, &host).unwrap();
        assert_eq!(finding["direction"], "failure-to-condition");
        assert_eq!(finding["trace"]["judgment"], host.1["judgment"]);
        assert_eq!(finding["trace"]["units"][0]["operations"], json!([]));
        options.failure_id = Some("write".into());
        host.0["failure_id"] = json!("write");
        options.input = Some("s".into());
        let failed = query(&mut catalogs, &options, &host).unwrap();
        assert_eq!(failed["direction"], "input-to-condition");
        assert_eq!(failed["trace"]["units"][0]["operations"], json!([host.1["units"][0]["operations"][1]]));
        options.input = Some("other".into());
        assert_eq!(query(&mut catalogs, &options, &host).unwrap()["trace"]["status"], "missing");
        options.criterion = Some("main/collect".into());
        assert_eq!(query(&mut catalogs, &options, &host).unwrap_err(),
            "expected an exact pinned criterion: main/collect");
    }

    struct Ci(Value);
    impl concepts::Host for Ci {
        fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
            assert_eq!((tool, args), ("chrono-ci", &["trace-run-v1"][..]));
            assert_eq!(
                input.unwrap(),
                &json!({"repository":"o/r","run_id":12,"attempt":2,"unit":"u","verify_originals":true})
            );
            Ok(self.0.to_string().into_bytes())
        }
    }
    #[test]
    fn reverse_input_matches_receipt_and_rejects_wrong_run_or_unit() {
        let mut opts = Options {
            criterion: None,
            repository: "o/r".into(),
            candidate: None,
            run: 12,
            collection_attempt: 2,
            unit: Some("u".into()),
            job_id: None,
            failure_id: None,
            collection: None,
            original: None,
            input: Some("a".repeat(64)),
        };
        let mut host = Ci(
            json!({"schema":"chrono-ci-trace/v1","repository":"o/r","run_id":12,"attempt":2,"status":"resolved","judgment":{"candidate":"c".repeat(40)},"units":[{"unit":"u","attempt":1,"operations":[{"operation":"one","process":{"stdin_write":{"sha256":"a".repeat(64)}}},{"operation":"other"}]}]}),
        );
        let view = live(&host, &opts, true).unwrap();
        assert_eq!(view["units"][0]["operations"].as_array().unwrap().len(), 1);
        assert_eq!(view["units"][0]["operations"][0]["operation"], "one");
        let mut duplicate = Ci(host.0.clone());
        duplicate.0["units"]
            .as_array_mut()
            .unwrap()
            .push(host.0["units"][0].clone());
        assert!(
            live(&duplicate, &opts, true)
                .unwrap_err()
                .contains("ambiguous")
        );
        for bad in [Value::Null, json!(0), json!(3)] {
            let mut wrong = Ci(host.0.clone());
            wrong.0["units"][0]["attempt"] = bad;
            assert!(live(&wrong, &opts, true).unwrap_err().contains("producer"));
        }
        opts.input = Some("b".repeat(64));
        assert_eq!(live(&host, &opts, true).unwrap()["status"], "missing");
        host.0["units"][0]["inputs"] = json!({"identity":"b".repeat(64)});
        let via_unit = live(&host, &opts, true).unwrap();
        assert_eq!(
            via_unit["units"][0]["operations"].as_array().unwrap().len(),
            2
        );
        opts.candidate = Some("e".repeat(40));
        assert!(live(&host, &opts, true).unwrap_err().contains("candidate"));
        let mut incomplete = Ci(host.0.clone());
        incomplete.0["judgment"] = Value::Null;
        incomplete.0["diagnostics"] = json!(["original report unavailable"]);
        assert_eq!(live(&incomplete, &opts, true).unwrap_err(), "missing candidate identity");
        for status in ["transport", "conflict", "missing"] {
            incomplete.0["status"] = json!(status);
            assert_eq!(live(&incomplete, &opts, true).unwrap(), incomplete.0);
        }
        for status in [Value::Null, json!("pass")] {
            incomplete.0["status"] = status;
            assert_eq!(live(&incomplete, &opts, true).unwrap_err(), "unsupported CI trace state");
        }
        opts.candidate = Some("c".repeat(40));
        assert_eq!(live(&host, &opts, true).unwrap(), via_unit);
        opts.candidate = None;
        host.0["units"][0]["unit"] = json!("other");
        assert!(live(&host, &opts, true).unwrap_err().contains("producer"));
        host.0["attempt"] = json!(1);
        assert!(live(&host, &opts, true).unwrap_err().contains("run"));
    }
    #[test]
    fn standalone_judgment_can_fail_before_any_process() {
        struct Standalone(Value);
        impl concepts::Host for Standalone {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                assert_eq!((tool, args), ("chrono-ci", &["trace-run-v1"][..]));
                assert_eq!(
                    input.unwrap(),
                    &json!({"repository":"o/r","run_id":12,"attempt":2,"failure_id":"ci.inventory"})
                );
                Ok(self.0.to_string().into_bytes())
            }
        }
        let mut opts = Options {
            criterion: None,
            repository: "o/r".into(),
            candidate: None,
            run: 12,
            collection_attempt: 2,
            unit: None,
            job_id: None,
            failure_id: Some("ci.inventory".into()),
            collection: None,
            original: None,
            input: None,
        };
        let failed = json!({"id":"ci.inventory","status":"failed","exit_code":null});
        let mut host = Standalone(
            json!({"schema":"chrono-ci-trace/v1","repository":"o/r","run_id":12,
            "attempt":2,"status":"resolved","standalone":{"attempt":2,"report_sha256":"a".repeat(64),"request_id":"r"},
            "units":[],"operations":[],"judgment":{"candidate":"c".repeat(40),"results":[failed],
                "failure":{"source":"check.json#/response/results/0","result":failed}}}),
        );
        assert_eq!(live(&host, &opts, false).unwrap(), host.0);
        let mut wrong = Standalone(host.0.clone());
        wrong.0["judgment"]["failure"]["source"] = json!("check.json#/response/results/1");
        assert_eq!(live(&wrong, &opts, false).unwrap()["status"], "missing");
        wrong.0["collection"] = json!({});
        assert!(
            live(&wrong, &opts, false)
                .unwrap_err()
                .contains("standalone")
        );
        opts.input = Some("b".repeat(64));
        assert_eq!(live(&host, &opts, false).unwrap()["status"], "missing");
        opts.input = None;
        host.0["judgment"]["failure"]["result"]["id"] = json!("other");
        assert_eq!(live(&host, &opts, false).unwrap()["status"], "missing");
        host.0["judgment"]["failure"]["result"] = failed.clone();
        host.0["judgment"]["results"] = json!([failed, failed]);
        assert_eq!(live(&host, &opts, false).unwrap()["status"], "missing");
        host.0["judgment"]["results"] = json!([failed]);
        host.0["operations"] = json!([{"operation":"ci.inventory","status":"failed","process":{"declared_stdin_sha256":"b".repeat(64)}}]);
        opts.input = Some("b".repeat(64));
        assert_eq!(
            live(&host, &opts, false).unwrap()["operations"],
            host.0["operations"]
        );
    }
    #[test]
    fn failure_selector_requires_a_named_nonpassing_operation() {
        let opts = Options {
            criterion: None,
            repository: "o/r".into(),
            candidate: None,
            run: 12,
            collection_attempt: 2,
            unit: None,
            job_id: None,
            failure_id: Some("build".into()),
            collection: None,
            original: None,
            input: Some("x".into()),
        };
        let mut op =
            json!({"operation":"build","status":"passed","process":{"declared_stdin_sha256":"x"}});
        assert!(!selected(&op, &opts, true));
        op["status"] = json!("failed");
        assert!(selected(&op, &opts, false));
        op["process"]["declared_stdin_sha256"] = json!("y");
        assert!(!selected(&op, &opts, false));
        assert!(selected(&op, &opts, true));
        op["operation"] = json!("test");
        assert!(!selected(&op, &opts, true));
    }

    #[test]
    fn standalone_failure_preserves_process_without_implying_collection() {
        let report = json!({"status":"resolved","standalone":{"attempt":1},"units":[],"operations":[{"operation":"verify","process":{"state":"observed","declared_stdin_sha256":"a".repeat(64),"exit_code":1}}]});
        assert_eq!(
            assess("process/v1", &report)["sources"][0],
            "/trace/operations/0/process"
        );
        for contract in ["report-bytes/v1", "attempts/v1"] {
            assert_eq!(assess(contract, &report)["state"], "unknown");
        }
    }
    #[test]
    fn bytes_must_match_each_other_and_the_publication() {
        let wanted = json!(sha(b"abc"));
        assert_eq!(compare(b"abc", b"abc", &wanted)["state"], "equal");
        assert_eq!(compare(b"abc", b"axc", &wanted)["first_difference"], 1);
        assert_eq!(compare(b"abc", b"ab", &wanted)["first_difference"], 2);
        assert_eq!(compare(b"ab", b"ab", &wanted)["state"], "conflict");
        assert_eq!(compare(b"", b"", &json!(sha(b"")))["state"], "equal");
        assert_eq!(compare(b"", b"a", &wanted)["first_difference"], 0);
        assert_eq!(compare(b"ab", b"abc", &wanted)["first_difference"], 2);
        assert_eq!(compare(b"abc", b"xbz", &wanted)["first_difference"], 0);
    }
    #[test]
    fn original_digest_and_independent_equality_are_both_required() {
        let observed =
            json!({"report_bytes_equal":true,"original_report_sha256":"d","report_sha256":"d"});
        let state = |unit: Value| {
            assess(
                "report-bytes/v1",
                &json!({"status":"resolved","units":[unit]}),
            )["state"]
                .clone()
        };
        assert_eq!(state(observed.clone()), "observed");
        for (field, value, expected) in [
            ("original_report_sha256", Value::Null, "unknown"),
            ("original_report_sha256", json!("other"), "conflict"),
            ("report_bytes_equal", Value::Null, "unknown"),
            ("report_bytes_equal", json!(false), "conflict"),
        ] {
            let mut unit = observed.clone();
            unit[field] = value;
            assert_eq!(state(unit), expected);
        }
    }
    #[test]
    fn a_declaration_without_a_terminal_result_is_unknown() {
        let mut trace = json!({"status":"resolved","standalone":{},
            "operations":[{"operation":"build","process":{"state":"observed","declared_stdin_sha256":"d"}}]});
        assert_eq!(assess("process/v1", &trace)["state"], "unknown");
        for (field, value) in [
            ("exit_code", json!(0)),
            ("exit_signal", json!(2)),
            ("failure_code", json!("timeout")),
        ] {
            trace["operations"][0]["process"][field] = value;
            assert_eq!(assess("process/v1", &trace)["state"], "observed");
            assert_eq!(assess("attempts/v1", &trace)["state"], "unknown");
            assert_eq!(assess("report-bytes/v1", &trace)["state"], "unknown");
            trace["operations"][0]["process"][field] = Value::Null;
        }
    }
    #[test]
    fn a_unique_row_preserves_the_original_index() {
        let rows = json!([{"unit":"a"},{"unit":"b"}]);
        let (index, selected) = row(&rows, "b", "manifest").unwrap();
        assert_eq!(index, 1);
        assert_eq!(selected, &rows[1]);
        assert_eq!(
            row(&rows, "c", "manifest").unwrap_err(),
            "manifest: missing c"
        );
        let repeated = json!([{"unit":"b"},{"unit":"b"}]);
        assert_eq!(
            row(&repeated, "b", "manifest").unwrap_err(),
            "manifest: duplicate b"
        );
    }
    #[test]
    fn neither_job_nor_producer_can_postdate_collection() {
        assert_eq!(earlier_report(None, Some(1), 1), None);
        assert_eq!(earlier_report(Some(1), Some(3), 2), None);
        assert_eq!(earlier_report(Some(3), None, 2), None);
        assert_eq!(earlier_report(Some(2), None, 2), Some(false));
        assert_eq!(earlier_report(Some(1), Some(2), 2), Some(true));
        let mut unit = json!({"attempt":1,"run":4,"latest_job_attempt":1,"artifact":"chrono-unit-x-4-1","report_sha256":"d"});
        assert_eq!(
            attempt(&unit, 4, "x", &json!("d")).unwrap()["reused"],
            false
        );
        unit["artifact"] = json!("chrono-unit-x-4-2");
        assert!(attempt(&unit, 4, "x", &json!("d")).is_err());
        unit.as_object_mut().unwrap().remove("latest_job_attempt");
        assert!(attempt(&unit, 4, "x", &json!("d")).is_err());
    }
    #[test]
    fn neither_tool_identity_can_replace_the_other() {
        assert!(archive_scope(true, true, true, true, true, true));
        assert!(!archive_scope(true, true, true, true, false, true));
        assert!(!archive_scope(true, true, true, true, true, false));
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

    #[test]
    fn only_report_bytes_follow_the_archive_comparison() {
        let mut archive = json!({"state":"equal","comparison":{"state":"equal"}});
        assert_eq!(assess("report-bytes/v1", &archive)["state"], "observed");
        for other in ["process/v1", "attempts/v1", "unknown/v2"] {
            assert_eq!(assess(other, &archive)["state"], "unknown");
        }
        archive["state"] = json!("conflict");
        assert_eq!(assess("report-bytes/v1", &archive)["state"], "conflict");
    }

    #[test]
    fn production_attempts_and_processes_do_not_prove_original_bytes() {
        let mut t = json!({"status":"resolved","attempt":2,"units":[{"unit":"a","attempt":1,"latest_job_attempt":2,"operations":[{"operation":"build","process":{"state":"observed","exit_code":1,"stdin_read":"unknown","declared_stdin_sha256":"a".repeat(64)}}]}]});
        assert_eq!(assess("attempts/v1", &t)["state"], "observed");
        assert_eq!(assess("process/v1", &t)["state"], "observed");
        assert_eq!(assess("report-bytes/v1", &t)["state"], "unknown");
        t["units"][0]["attempt"] = json!(3);
        assert_eq!(assess("attempts/v1", &t)["state"], "conflict");
        t["units"][0]["operations"] = json!([]);
        assert_eq!(assess("process/v1", &t)["state"], "unknown");
        t["status"] = json!("transport");
        assert_eq!(assess("attempts/v1", &t)["state"], "unknown");
    }
}
