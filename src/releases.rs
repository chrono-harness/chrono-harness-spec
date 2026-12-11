use crate::catalog::{Catalogs, FixedCatalogReader, GitCatalogReader, PREFIX, valid_tag};
use crate::release_policy::{
    historical_source, inherited_declaration, preview_positions, publication_case,
    published_identity, tag_destination, version_destination,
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
