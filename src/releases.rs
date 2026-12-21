use crate::catalog::{Catalogs, FixedCatalogReader, GitCatalogReader, PREFIX, valid_tag};
use crate::release_policy::{
    adoption_mismatch, adoption_state, bound_execution, execution_identity, historical_source,
    inherited_declaration, preview_positions, publication_case, published_identity,
    tag_destination, unique_match, version_destination,
};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
mod github;
#[cfg(test)]
mod tests;
use github::{CommandGithub, Github};
type Result<T> = std::result::Result<T, String>;

#[derive(clap::Args, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adoption {
    /// Requirement@release-commit:criterion:text-digest.
    #[arg(long)]
    criterion: String,
    #[arg(long)]
    tag: String,
    /// Exact public asset name.
    #[arg(long)]
    asset: String,
    /// Unpacked, independently received release binary.
    #[arg(long)]
    received: std::path::PathBuf,
    /// Consumer SHA authenticated by the caller from its run.
    #[arg(long)]
    host_commit: String,
    /// Native check.json of the authenticated consumer.
    #[arg(long)]
    report: std::path::PathBuf,
    /// Select an executed operation, or use the check runner itself.
    #[arg(long)]
    operation: Option<String>,
    /// Present the chain starting with the host entry point.
    #[arg(long)]
    #[serde(default)]
    reverse: bool,
}

// verus-boundary c318ef1040869939425058df641869c40d925cdb509d5c6237dddb1eca1bffbd Read native runner fields and operation locators and pass observed process results to bound_execution and unique_match.
fn used_tool(report: &Value, operation: Option<&str>) -> Result<Value> {
    let Some(op) = operation else {
        let r = &report["runner"];
        if r["version"].as_str().is_none_or(str::is_empty) {
            return Err("missing runner version".into());
        }
        return Ok(
            json!({"entry":r["path"],"sha256":r["sha256"],"version":r["version"],"source":"/runner"}),
        );
    };
    let mut hits = Vec::new();
    for pointer in ["/tests/executed", "/response/evidence/executed"] {
        for (i, row) in report
            .pointer(pointer)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if row["operation"] != op {
                continue;
            }
            let p = &row["receipt"]["process"];
            if !bound_execution(
                p["exit_code"].is_number(),
                row["receipt"]["operation"] == op,
            ) {
                return Err(format!("unbound operation {op}"));
            }
            hits.push(json!({"operation":op,"entry":p["executable"],"sha256":p["sha256"],"exit_code":p["exit_code"],"source":format!("{pointer}/{i}/receipt/process")}));
        }
    }
    if !unique_match(hits.len()) {
        return Err(format!(
            "expected one execution of {op}, found {}",
            hits.len()
        ));
    }
    Ok(hits.remove(0))
}

// verus-boundary 15cc8dbe7a7a85199b6fe30ea5a1c435926aa32889630f1b07b9bf22bd0dfebc Decode the request endpoint for request_commit and supply the two commit identities and file digests to execution_identity, adoption_mismatch and adoption_state.
fn join_asset(opts: &Adoption, asset: &Value, bytes: &[u8], report: &Value) -> Result<Value> {
    let digest = crate::trace::sha(bytes);
    let expected = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or("missing public asset digest")?;
    let request = report["request"]
        .get("candidate")
        .map(|endpoint| crate::release_policy::request_commit(endpoint, endpoint.get("commit")));
    let actual = report.get("candidate").or(request).unwrap_or(&Value::Null);
    let used = used_tool(report, opts.operation.as_deref())?;
    if !execution_identity(
        actual.is_string(),
        used["sha256"].is_string(),
        used["entry"].as_str().is_some_and(|s| !s.is_empty()),
    ) {
        return Err("missing consumer identity or executable receipt".into());
    }
    let mismatch = adoption_mismatch(
        actual == &opts.host_commit,
        request.is_none_or(|x| x == actual),
        digest == expected,
        used["sha256"] == expected,
        opts.operation.is_none(),
        used["version"] == opts.tag.trim_start_matches('v'),
    );
    Ok(
        json!({"state":adoption_state(mismatch),"reason":mismatch,"expected_sha256":expected,"received_sha256":digest,
        "execution":used,"host_commit":actual,"report":opts.report,"asset":opts.asset,"url":asset["browser_download_url"]}),
    )
}

// verus-boundary 144e8eb5965f1581cb4a403c0e18dbb130cc23f893f8d2f0796b1e47dcbe4dbd Read tag, public assets, criterion and host receipts, require unique_match and serialize the selected adoption path.
pub fn adoption(catalogs: &mut Catalogs<'_>, opts: &Adoption) -> Result<Value> {
    let (requirement, tail) = opts
        .criterion
        .split_once('@')
        .ok_or("expected fixed condition")?;
    let repo = crate::catalog::owner(requirement)?;
    if !valid_tag(&opts.tag) || !crate::catalog::valid_oid(&opts.host_commit) {
        return Err("expected exact release and host commit".into());
    }
    let tag = &opts.tag;
    let encoded = tag.replace('+', "%2B");
    let gh = &CommandGithub;
    let Some(metadata) = github::api(gh, &format!("repos/{repo}/releases/tags/{encoded}"), true)?
    else {
        return Ok(json!({"state":"unknown","reason":"release missing"}));
    };
    if metadata["draft"] != false {
        return Ok(json!({"state":"unknown","reason":"unpublished"}));
    }
    let commit = github::tag_commit(gh, &repo, tag, &encoded)?;
    let snapshot = github::catalog_at(gh, &GitCatalogReader, &repo, &commit)?;
    let release = evaluate(
        &repo,
        catalogs.load(&repo)?,
        tag,
        Some(&metadata),
        Some(&commit),
        &snapshot,
    )?;
    let Snapshot::Catalog(doc) = snapshot else {
        return Ok(json!({"state":"unknown","reason":"tag catalog unavailable","release":release}));
    };
    let found = doc["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["id"] == requirement)
        .flat_map(|r| r["acceptance"].as_array().into_iter().flatten())
        .find(|a| tail == format!("{commit}:criterion:{}", crate::concepts::label(a)));
    let Some(condition) = found else {
        return Ok(
            json!({"state":"mismatch","reason":"condition or tag commit","release":release}),
        );
    };
    let assets: Vec<_> = metadata["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["name"] == opts.asset)
        .collect();
    if !unique_match(assets.len()) {
        return Ok(
            json!({"state":"unknown","reason":"missing or ambiguous asset","release":release}),
        );
    }
    let check = || -> Result<Value> {
        let bytes = std::fs::read(&opts.received)
            .map_err(|e| format!("{}: {e}", opts.received.display()))?;
        let report =
            std::fs::read(&opts.report).map_err(|e| format!("{}: {e}", opts.report.display()))?;
        let mut result = join_asset(
            opts,
            assets[0],
            &bytes,
            &crate::catalog::unique_json(&report)?,
        )?;
        result["report_sha256"] = json!(crate::trace::sha(&report));
        Ok(result)
    };
    let mut result = check().unwrap_or_else(|e| json!({"state":"unknown","reason":e}));
    result["release"] = release;
    result["criterion"] = json!(opts.criterion);
    result["condition"] = condition.clone();
    if result["state"] == "adopted" {
        let mut chain = vec![
            json!(opts.criterion),
            json!(commit),
            json!(tag),
            json!(opts.asset),
            result["received_sha256"].clone(),
            json!(opts.host_commit),
            result["execution"]["entry"].clone(),
        ];
        if opts.reverse {
            chain.reverse();
        }
        result["path"] = json!(chain);
    }
    Ok(result)
}

#[derive(Clone, Debug)]
enum Snapshot {
    Absent,
    Invalid(String),
    Catalog(Arc<Value>),
}

// verus-boundary 978885879f9204e20adb7aaf79acae9cf3cb0afb012dfb9ae2d277e9e6879dc2 Dispatches parsed CLI arguments and the loaded product JSON to the release or history reader.
pub fn query(
    catalogs: &mut Catalogs<'_>,
    command: &str,
    argument: &str,
    tag: Option<&str>,
) -> Result<Value> {
    let product = if command == "versions" {
        argument.split('/').next().unwrap_or("")
    } else {
        argument
    };
    let repo = format!("{PREFIX}{product}");
    let current = catalogs.load(&repo)?;
    match command {
        "release" => release(
            &CommandGithub,
            &GitCatalogReader,
            &repo,
            current,
            tag.ok_or("expected release tag")?,
        ),
        "versions" => versions(&CommandGithub, &GitCatalogReader, &repo, current, argument),
        _ => Err(format!("unknown release command {command}")),
    }
}

// verus-boundary afdbc85382a66a6b0d2454a4c6b100a0e2cd50edd6830cc7f3fc31e14a826a74 Locates delimiter byte positions in the parsed SemVer text and passes them to preview_positions.
fn prerelease(tag: &str) -> bool {
    preview_positions(tag.find('-'), tag.find('+'))
}

// verus-boundary 3951cf55f73f55c591c25bb09ca4b0275e18ce9d92cd6a5c78920b15569bfcbd Projects validated JSON rows in input order, applies inherited_declaration, and replaces inherited rows with exact tag rows by requirement ID.
fn declarations<'a>(catalog: &'a Value, tag: &str) -> Vec<&'a Value> {
    let rows = catalog["deliveries"].as_array().expect("validated catalog");
    let mut selected = Vec::new();
    let mut positions = BTreeMap::new();
    let mut add = |row: &'a Value| {
        let id = row["requirement"].as_str().expect("validated delivery");
        let index = *positions.entry(id).or_insert(selected.len());
        if index == selected.len() {
            selected.push(row);
        } else {
            selected[index] = row;
        }
    };
    let preview = prerelease(tag);
    if preview {
        let target = tag.split('-').next().unwrap_or(tag);
        for row in rows.iter().filter(|r| {
            inherited_declaration(preview, r["tag"] == target, r["state"] == "historical")
        }) {
            add(row);
        }
    }
    for row in rows.iter().filter(|r| r["tag"] == tag) {
        add(row);
    }
    selected
}

// verus-boundary 4598feb21e598a87ec695fdb0931d9b5090f493d74d0b3de2919c1607bbe9fc6 Builds JSON from published_identity, publication_case, historical_source and tag_destination using fields of the original GitHub and catalog documents.
fn evaluate(
    repo: &str,
    current: &Value,
    tag: &str,
    release: Option<&Value>,
    commit: Option<&str>,
    snapshot: &Snapshot,
) -> Result<Value> {
    if !valid_tag(tag) {
        return Err(format!(
            "expected an exact v-prefixed SemVer tag, got {tag:?}"
        ));
    }
    let target = declarations(current, tag);
    let mut report = json!({"repository":repo, "tag":tag, "changes":[]});
    let public = publication_case(
        release.is_some(),
        release.is_some_and(|r| r["draft"] != true),
    );
    if public != 2 {
        report["publication"] = json!(if public == 1 { "draft" } else { "unknown" });
        report["declarations"] = json!(target);
        return Ok(report);
    }
    let public = release.expect("public release identified");
    let commit = commit.ok_or_else(|| format!("{repo}: release {tag} has no commit"))?;
    let url = public["html_url"].as_str().ok_or("missing Release URL")?;
    let expected = format!("https://github.com/{repo}/releases/tag/{tag}");
    let preview = prerelease(tag);
    let source = public
        .get("target_commitish")
        .map(|v| v.as_str().ok_or("malformed release source"))
        .transpose()?
        .unwrap_or("");
    let fresh_source = !crate::catalog::valid_oid(source) || source == commit;
    if !published_identity(
        public["tag_name"] == tag,
        percent_decode_str(url).decode_utf8_lossy() == expected,
        public["published_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        public["draft"] != false,
        public["prerelease"].as_bool() == Some(preview),
        fresh_source,
    ) {
        return Err(format!(
            "{repo}: unbound public Release for {tag} (check URL, prerelease flag and whether source differs from tag {commit})"
        ));
    }
    report["publication"] = json!(if preview { "preview" } else { "stable" });
    report["commit"] = json!(commit);
    report["release"] = json!(url);
    match snapshot {
        Snapshot::Invalid(reason) => {
            report["coverage"] = json!("unknown");
            report["error"] = json!(reason);
        }
        Snapshot::Absent => {
            let mut changes = Vec::new();
            for row in target {
                match historical_source(
                    row["state"] == "historical",
                    row["source_commit"] == commit,
                ) {
                    1 => changes.push(row),
                    2 => return Err(format!("{repo}: historical commit differs from tag {tag}")),
                    _ => {}
                }
            }
            report["coverage"] = json!(if changes.is_empty() {
                "unknown"
            } else {
                "historical-records"
            });
            report["changes"] = json!(changes);
        }
        Snapshot::Catalog(catalog) => {
            let mut changes = Vec::new();
            let mut plans = Vec::new();
            for row in declarations(catalog, tag) {
                match tag_destination(row["state"] == "ready", row["state"] == "planned") {
                    1 => changes.push(row),
                    2 => plans.push(row),
                    _ => {}
                }
            }
            report["coverage"] = json!("tag-catalog");
            report["changes"] = json!(changes);
            report["plans"] = json!(plans);
        }
    }
    Ok(report)
}

// verus-boundary dd524cee768cb385b2ae284e298cdb80933d2ba38a60974e547d55a32351d02d Reads tag metadata from GitHub, selects the required Git objects with publication_case, and passes the bound snapshot to evaluate.
fn release(
    gh: &dyn Github,
    reader: &dyn FixedCatalogReader,
    repo: &str,
    current: &Value,
    tag: &str,
) -> Result<Value> {
    if !valid_tag(tag) {
        return Err(format!(
            "expected an exact v-prefixed SemVer tag, got {tag:?}"
        ));
    }
    let encoded = tag.replace('+', "%2B");
    let metadata = github::api(gh, &format!("repos/{repo}/releases/tags/{encoded}"), true)?;
    if publication_case(
        metadata.is_some(),
        metadata.as_ref().is_some_and(|r| r["draft"] != true),
    ) != 2
    {
        return evaluate(
            repo,
            current,
            tag,
            metadata.as_ref(),
            None,
            &Snapshot::Absent,
        );
    }
    let commit = github::tag_commit(gh, repo, tag, &encoded)?;
    let snapshot = github::catalog_at(gh, reader, repo, &commit)?;
    if let Snapshot::Invalid(reason) = snapshot {
        return Err(reason);
    }
    evaluate(
        repo,
        current,
        tag,
        metadata.as_ref(),
        Some(&commit),
        &snapshot,
    )
}

// verus-boundary 7fc1a05a93adf7efddd0a23663c39c974b724a495a8a4f52b38c3bbb3d8b0efc Visits GitHub releases and parsed catalog snapshots and projects each requirement using version_destination into the output arrays.
fn versions(
    gh: &dyn Github,
    reader: &dyn FixedCatalogReader,
    repo: &str,
    current: &Value,
    feature: &str,
) -> Result<Value> {
    let current_rows = current["deliveries"].as_array().expect("validated catalog");
    let declarations: Vec<_> = current_rows
        .iter()
        .filter(|r| r["requirement"] == feature)
        .collect();
    let targets: BTreeSet<_> = declarations
        .iter()
        .filter_map(|r| r["tag"].as_str())
        .collect();
    let releases = github::list(gh, repo)?;
    let snapshots = github::published_snapshots(gh, reader, repo, &releases)?;
    let mut known = contains_feature(current, feature);
    let mut versions = Vec::new();
    let mut unverified = Vec::new();
    let mut missing_catalog = 0;
    let tags: BTreeSet<_> = targets
        .iter()
        .copied()
        .chain(releases.keys().map(String::as_str))
        .collect();
    for tag in tags {
        let (commit, snapshot) = snapshots
            .get(tag)
            .map(|(c, s)| (Some(c.as_str()), s))
            .unwrap_or((None, &Snapshot::Absent));
        let mut report = evaluate(repo, current, tag, releases.get(tag), commit, snapshot)?;
        match snapshot {
            Snapshot::Catalog(catalog) => known |= contains_feature(catalog, feature),
            Snapshot::Absent if commit.is_some() => missing_catalog += 1,
            _ => {}
        }
        for field in ["changes", "plans", "declarations"] {
            if let Some(rows) = report.get_mut(field).and_then(Value::as_array_mut) {
                rows.retain(|r| r["requirement"] == feature);
            }
        }
        let nonempty = |key: &str| report[key].as_array().is_some_and(|v| !v.is_empty());
        match version_destination(
            report.get("error").is_some(),
            nonempty("changes"),
            nonempty("plans"),
            targets.contains(tag),
        ) {
            1 => versions.push(report),
            2 => unverified.push(report),
            _ => {}
        }
    }
    if !known {
        return Err(format!(
            "unknown requirement in available catalogs: {feature}"
        ));
    }
    Ok(
        json!({"requirement":feature,"declarations":declarations,"versions":versions,"releases_without_catalog":missing_catalog,"unverified_releases":unverified}),
    )
}

// verus-boundary 0a90d05960a8b184a8244c762a468e476aa679b973addc9716353c269f3594bf Reads requirement IDs from the requirements and deliveries arrays in the validated JSON document.
fn contains_feature(catalog: &Value, feature: &str) -> bool {
    [("requirements", "id"), ("deliveries", "requirement")]
        .iter()
        .any(|&(array, key)| {
            catalog[array]
                .as_array()
                .expect("validated catalog")
                .iter()
                .any(|r| r[key] == feature)
        })
}
