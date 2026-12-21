use super::{Result, Snapshot};
use crate::catalog::{CatalogError, FixedCatalogReader, parse_catalog, valid_oid, valid_tag};
use crate::release_policy::{
    absent_release, catalog_blob, catalog_gaps, published_commit, query_errors_clear, tag_target,
    tree_entry, use_inline_blob,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
    sync::Arc,
};

pub(super) trait Github {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>>;
}

pub(super) struct CommandGithub;
impl Github for CommandGithub {
    // verus-boundary 01832ef8b8bd8cd14214b5c280ffc407133286aa8d57055e073415dd553d1327 Starts gh with the GitHub hostname, captures its raw stdout and exit status, and propagates stderr.
    fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = Command::new("gh")
            .args(["api", "--hostname", "github.com"])
            .args(args)
            .output()
            .map_err(|e| format!("gh api: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "gh api {} ({}): {}",
                args.first().unwrap_or(&""),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(output.stdout)
    }
}

// verus-boundary 2af345c4c85d6cc047190c763bd8b21c1728f237d7d6e1b65fabe33cbf62a7fd Decodes the object from gh stdout and maps an optional HTTP 404 through absent_release.
pub(super) fn api(gh: &dyn Github, path: &str, optional: bool) -> Result<Option<Value>> {
    let bytes = match gh.run(&[path]) {
        Ok(bytes) => bytes,
        Err(e) if absent_release(optional, e.contains("(HTTP 404)")) => return Ok(None),
        Err(e) => return Err(e),
    };
    let obj: Value = serde_json::from_slice(&bytes).map_err(|e| format!("gh api {path}: {e}"))?;
    if !obj.is_object() {
        return Err(format!("gh api {path}: expected an object"));
    }
    Ok(Some(obj))
}

// verus-boundary 8918e1995ceeb04a43ff43b93674fe97913ddddbc501377446c715909aba59c5 Requires the GitHub JSON object returned by the nonoptional API request.
fn get(gh: &dyn Github, path: &str) -> Result<Value> {
    api(gh, path, false)?.ok_or_else(|| format!("missing {path}"))
}

// verus-boundary 64cd6bea3f723042553082decf8f1ae141e23a73e82ac6de3bf50953597c746b Reads GitHub ref and annotated tag objects, binds their Git IDs, and resolves their type using tag_target.
pub(super) fn tag_commit(gh: &dyn Github, repo: &str, tag: &str, encoded: &str) -> Result<String> {
    let reference = get(gh, &format!("repos/{repo}/git/ref/tags/{encoded}"))?;
    let name = format!("refs/tags/{tag}");
    if reference["ref"] != name {
        return Err(format!("{repo}: expected {name}"));
    }
    let mut obj = reference["object"].clone();
    let mut seen = BTreeSet::new();
    loop {
        let oid = obj["sha"]
            .as_str()
            .filter(|id| valid_oid(id))
            .ok_or_else(|| format!("{repo}: invalid Git object ID for {tag}"))?;
        match tag_target(
            obj["type"] == "commit",
            obj["type"] == "tag",
            seen.contains(oid),
        ) {
            1 => return Ok(oid.to_owned()),
            2 => {
                seen.insert(oid.to_owned());
            }
            _ => return Err(format!("{repo}: invalid annotated tag")),
        }
        let entry = get(gh, &format!("repos/{repo}/git/tags/{oid}"))?;
        if entry["sha"] != oid {
            return Err(format!("{repo}: annotated tag identity mismatch"));
        }
        obj = entry["object"].clone();
    }
}

// verus-boundary 45c94590999752f0b7becffcb7bfec379059abc9482d03aaa73f9b47f5d8c379 Reads a GitHub blob and decodes its declared base64 payload.
fn blob_bytes(gh: &dyn Github, repo: &str, oid: &str) -> Result<Vec<u8>> {
    let obj = get(gh, &format!("repos/{repo}/git/blobs/{oid}"))?;
    if obj["encoding"] != "base64" {
        return Err(format!("{repo}: invalid catalog blob encoding"));
    }
    let text = obj["content"]
        .as_str()
        .ok_or("invalid catalog blob contents")?;
    let encoded: Vec<_> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    STANDARD
        .decode(encoded)
        .map_err(|e| format!("{repo}: invalid catalog blob contents: {e}"))
}

// verus-boundary ce515ff5bb5d51719ccb0fb89cf8427759a788a6e4b0f4b7fe15634245c31720 Computes the Git blob digest with SHA-1 and sends matched bytes to the catalog parser, preserving read errors.
fn decode(
    reader: &dyn FixedCatalogReader,
    repo: &str,
    oid: &str,
    bytes: &[u8],
) -> Result<Snapshot> {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", bytes.len()).as_bytes());
    hash.update(bytes);
    let actual: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != oid {
        return Err(format!("{repo}: catalog blob identity mismatch"));
    }
    match parse_catalog(bytes, repo, true, None, reader) {
        Ok(c) => Ok(Snapshot::Catalog(Arc::new(c))),
        Err(CatalogError::Invalid(reason)) => Ok(Snapshot::Invalid(format!(
            "{repo}:spec/catalog.json (blob {oid}): {reason}"
        ))),
        Err(CatalogError::Read(reason)) => Err(reason),
    }
}

// verus-boundary 029e3ce0b20714df00feb8455a8a79943637e90e1e9ac9981326d9ee2797295f Reads the two Git tree listings, binds regular catalog entries through tree_entry, and retrieves the selected blob.
pub(super) fn catalog_at(
    gh: &dyn Github,
    reader: &dyn FixedCatalogReader,
    repo: &str,
    commit: &str,
) -> Result<Snapshot> {
    let mut oid = commit.to_owned();
    for (name, kind) in [("spec", "tree"), ("catalog.json", "blob")] {
        let tree = get(gh, &format!("repos/{repo}/git/trees/{oid}"))?;
        if tree["truncated"] != false {
            return Err(format!("{repo}: incomplete Git tree"));
        }
        let entries = tree["tree"].as_array().ok_or("malformed Git tree")?;
        if entries.iter().any(|e| e["path"].as_str().is_none()) {
            return Err(format!("{repo}: malformed Git tree entry"));
        }
        let mut found = entries.iter().filter(|e| e["path"] == name);
        let Some(entry) = found.next() else {
            return Ok(Snapshot::Absent);
        };
        if !tree_entry(
            found.next().is_none(),
            entry["type"] == kind,
            kind == "blob",
            entry["mode"] == "100644",
        ) {
            return Err(format!("{repo}: unexpected {name} object"));
        }
        oid = entry["sha"]
            .as_str()
            .filter(|s| valid_oid(s))
            .ok_or_else(|| format!("{repo}: invalid {name} identity"))?
            .to_owned();
    }
    decode(reader, repo, &oid, &blob_bytes(gh, repo, &oid)?)
}

// verus-boundary 5b48968931923e49a9e6b5fae5ce766fb51baab5c05baa4240157486adcceb50 Runs the paginated GitHub Release listing and indexes valid SemVer records from its JSON line output.
pub(super) fn list(gh: &dyn Github, repo: &str) -> Result<BTreeMap<String, Value>> {
    let path = format!("repos/{repo}/releases?per_page=100");
    let fields =
        ".[] | {tag_name, draft, prerelease, published_at, html_url, target_commitish} | @json";
    let bytes = gh.run(&["--paginate", &path, "--jq", fields])?;
    let rows = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let mut releases = BTreeMap::new();
    for line in rows.lines() {
        let row: Value = serde_json::from_str(line)
            .map_err(|e| format!("{repo}: malformed release listing: {e}"))?;
        let tag = row["tag_name"]
            .as_str()
            .ok_or("malformed release tag")?
            .to_owned();
        if !row["draft"].is_boolean() {
            return Err(format!("{repo}: malformed release listing"));
        }
        if valid_tag(&tag) && releases.insert(tag.clone(), row).is_some() {
            return Err(format!("{repo}: inconsistent duplicate Release {tag}"));
        }
    }
    Ok(releases)
}

// verus-boundary af512567788ce6eb9cfcf7bf76c21bb9a05aec8c7d0bc3f2ba75be29804e90ca Decodes each GraphQL batch, applies query_errors_clear and maps required aliases to their Git expressions.
fn objects(
    gh: &dyn Github,
    repo: &str,
    expressions: BTreeSet<String>,
    fields: &str,
) -> Result<BTreeMap<String, Value>> {
    let (owner, name) = repo.split_once('/').ok_or("invalid repository")?;
    let expressions: Vec<_> = expressions.into_iter().collect();
    let mut result = BTreeMap::new();
    for chunk in expressions.chunks(50) {
        let selected = chunk
            .iter()
            .enumerate()
            .map(|(i, expression)| {
                format!(
                    "q{i}:object(expression:{}){{__typename oid {fields}}}",
                    Value::String(expression.clone())
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let query = format!(
            "query=query($owner:String!,$name:String!){{repository(owner:$owner,name:$name){{{selected}}}}}"
        );
        let bytes = gh.run(&[
            "graphql",
            "-f",
            &query,
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
        ])?;
        let doc: Value = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{repo}: invalid GitHub response: {e}"))?;
        if let Some(errors) = doc.get("errors") {
            if !query_errors_clear(errors.is_null(), errors.as_array().map(Vec::len)) {
                return Err(format!("{repo}: GitHub object query errors: {errors}"));
            }
        }
        let values = doc["data"]["repository"]
            .as_object()
            .ok_or_else(|| format!("{repo}: repository object query unavailable"))?;
        for (i, expr) in chunk.iter().enumerate() {
            let key = format!("q{i}");
            let value = values
                .get(&key)
                .ok_or_else(|| format!("{repo}: missing {key} in object response"))?;
            result.insert(expr.clone(), value.clone());
        }
    }
    Ok(result)
}

pub(super) struct PublishedSnapshots {
    pub by_tag: BTreeMap<String, (String, Snapshot)>,
    pub missing_catalogs: usize,
}

// verus-boundary 8c8a4e7395897bcb9a1ecfbc3fb68584089cf45c8438de096461e3e1c3fd451b Decodes GitHub objects and indexes one tree per commit for catalog_gaps. Uses published_commit, catalog_blob and use_inline_blob to bind each payload.
pub(super) fn published_snapshots(
    gh: &dyn Github,
    reader: &dyn FixedCatalogReader,
    repo: &str,
    releases: &BTreeMap<String, Value>,
) -> Result<PublishedSnapshots> {
    let refs: BTreeMap<_, _> = releases
        .iter()
        .filter(|(_, r)| r["draft"] == false)
        .map(|(tag, _)| (tag, format!("refs/tags/{tag}^{{commit}}")))
        .collect();
    let nodes = objects(gh, repo, refs.values().cloned().collect(), "")?;
    let mut commits = BTreeMap::new();
    for (tag, expr) in refs {
        let obj = &nodes[&expr];
        let oid = obj["oid"]
            .as_str()
            .filter(|id| published_commit(obj["__typename"] == "Commit", valid_oid(id)))
            .ok_or_else(|| format!("{repo}: {tag} does not resolve to a commit"))?;
        commits.insert(tag.clone(), oid.to_owned());
    }
    let trees = objects(
        gh,
        repo,
        commits.values().map(|c| format!("{c}:spec")).collect(),
        "... on Tree{entries{name mode oid}}",
    )?;
    let distinct_commits = trees.len();
    let mut ids = BTreeMap::new();
    for (expr, tree) in trees {
        if tree.is_null() {
            continue;
        }
        let entries = tree["entries"]
            .as_array()
            .filter(|_| tree["__typename"] == "Tree")
            .ok_or_else(|| format!("{repo}@{expr}: invalid spec directory"))?;
        for entry in entries {
            let name = entry["name"]
                .as_str()
                .ok_or("invalid spec directory entry")?;
            if name == "catalog.json" {
                let oid = entry["oid"]
                    .as_str()
                    .filter(|id| valid_oid(id) && entry["mode"] == 0o100644)
                    .ok_or_else(|| format!("{repo}@{expr}: expected a regular catalog file"))?;
                if ids.insert(expr.clone(), oid.to_owned()).is_some() {
                    return Err(format!("{repo}@{expr}: duplicate catalog entry"));
                }
            }
        }
    }
    // Count per commit before deduplicating blob IDs or expanding results per tag.
    let missing_catalogs = catalog_gaps(distinct_commits, ids.len())
        .ok_or("more catalog entries than published commits")?;
    let blobs = objects(
        gh,
        repo,
        ids.values().cloned().collect(),
        "... on Blob{isTruncated text}",
    )?;
    let mut catalogs = BTreeMap::new();
    for (oid, obj) in blobs {
        if !obj["oid"]
            .as_str()
            .is_some_and(|id| catalog_blob(obj["__typename"] == "Blob", id, &oid))
        {
            return Err(format!("{repo}: missing catalog blob {oid}"));
        }
        let text = obj["text"].as_str();
        let raw = if use_inline_blob(obj["isTruncated"] == false, text.is_some()) {
            text.expect("inline blob has text").as_bytes().to_vec()
        } else {
            blob_bytes(gh, repo, &oid)?
        };
        catalogs.insert(oid.clone(), decode(reader, repo, &oid, &raw)?);
    }
    let by_tag = commits
        .into_iter()
        .map(|(tag, commit)| {
            let snap = ids
                .get(&format!("{commit}:spec"))
                .and_then(|oid| catalogs.get(oid))
                .cloned()
                .unwrap_or(Snapshot::Absent);
            (tag, (commit, snap))
        })
        .collect();
    Ok(PublishedSnapshots {
        by_tag,
        missing_catalogs,
    })
}
