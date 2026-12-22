use crate::catalog_policy as policy;
use regex::Regex;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

pub const PREFIX: &str = "chrono-harness/chrono-harness-";
pub const MAIN: &str = "chrono-harness/chrono-harness-main";
static CAPABILITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$").unwrap());
static POSITION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(issue|section|scenario)-[0-9]+([-.][0-9]+)*$").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    let n = "(?:0|[1-9][0-9]*)";
    let pre = format!("(?:{n}|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)");
    Regex::new(&format!(
        r"^v{n}\.{n}\.{n}(?:-{pre}(?:\.{pre})*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
    ))
    .unwrap()
});

pub type Result<T> = std::result::Result<T, String>;
// verus-boundary 3515fd72e52f5e61a2dcb88d52327cc06a43e92a3f8ef5fafca48751baee5b1e Regex evaluates the registered SemVer wire grammar for historical tag strings.
pub fn valid_tag(value: &str) -> bool {
    TAG.is_match(value)
}
// verus-boundary aa155fc4aff8606990b2230b51ac8719d54a8856d77e53f2a81eabdadc07aef0 Passes a borrowed UTF-8 byte slice to oid_bytes, which proves every accepted Git identity.
pub fn valid_oid(value: &str) -> bool {
    policy::oid_bytes(value.as_bytes())
}
// verus-boundary d27605a654fccf91692316f1a32d988b3fdce75b2b6f9e228a235572384ceebe Supplies UTF-8 bytes to valid_id and formats the repository from the product prefix.
pub fn owner(id: &str) -> Result<String> {
    if !policy::valid_id(id.as_bytes(), true) {
        return Err(format!("invalid SPEC ID {id:?}"));
    }
    Ok(format!("{PREFIX}{}", id.split_once('/').unwrap().0))
}

struct Unique(Value);
struct JsonVisitor;
impl<'de> Deserialize<'de> for Unique {
    // verus-boundary 9ee91b17ee3ce64d21888279631139042780477cc4e60aa6199c065aaf4c287a Invokes the Serde deserializer with the duplicate-preserving JsonVisitor.
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(JsonVisitor).map(Unique)
    }
}
impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;
    // verus-boundary 574b71b5bb1a62c42cc9f12ce7d0c82112d748904068ec76323a40e72d76971c Writes the JSON expectation to the Serde error formatter.
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value with distinct object keys")
    }
    // verus-boundary 0a31c2213e615e50783a1df6d24ef2a82c5c661ebd2bf406ade559fba072ce6c Converts a Serde boolean to serde_json::Value.
    fn visit_bool<E>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    // verus-boundary b26dcbf56f8dc6e5eea78cb120a5f542c081edc27eb570759909a960df526b3f Converts a Serde signed integer to its JSON representation.
    fn visit_i64<E>(self, v: i64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    // verus-boundary 75938ecd6f8014855ee32a2bd9d304a204af6517e6f130e093ba380c5739c979 Converts a Serde unsigned integer to its JSON representation.
    fn visit_u64<E>(self, v: u64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    // verus-boundary ec8fa0e99b5b8b67dc6450fe625c8c5506c27262265d40002cb3a8750681db96 Asks serde_json to represent a finite number and translates its rejection to a Serde error.
    fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("invalid number"))
    }
    // verus-boundary b13f1e20de6e47018b5e28c7a0ec0f0b0a2dea0c53db0c9548451b04df0cb696 Copies the Serde input string into a JSON value.
    fn visit_str<E>(self, v: &str) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    // verus-boundary c7a568c6194cd44de42b9ae14d259c1ea37e3416a792679981cf46a38cf676da Represents the Serde unit value as JSON null.
    fn visit_unit<E>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    // verus-boundary 0321d93573a461f82604f52b8158e0facf19d79548e7d6ec357041ca0b89e858 Consumes the Serde sequence into a JSON array, preserving input order.
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut result = Vec::new();
        while let Some(Unique(v)) = seq.next_element()? {
            result.push(v);
        }
        Ok(Value::Array(result))
    }
    // verus-boundary ec8feac1282df325299c92f2676a8030c1b887c038eacd1493e38ea2df30738d Supplies map membership and the Serde value reader to json_field before inserting each entry.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut result = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = policy::json_field(
                result.contains_key(&key),
                || de::Error::custom(format!("duplicate JSON key {key:?}")),
                || map.next_value::<Unique>(),
            )?;
            result.insert(key, value.0);
        }
        Ok(Value::Object(result))
    }
}

// verus-boundary 0dbbc441e2aa0d8fb0792a8d8d99f1cce8d3d4e5287f9a03a1e9e8f2450dd8f2 Runs serde_json deserialization with the checked object visitor and forwards its diagnostic.
pub fn unique_json(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice::<Unique>(bytes)
        .map(|v| v.0)
        .map_err(|e| e.to_string())
}

pub trait FixedCatalogReader: Sync {
    fn read(&self, repo: &str, commit: &str, checkout: Option<&Path>) -> Result<Vec<u8>>;
}
pub struct GitCatalogReader;
// verus-boundary fff0ed70858b35f6bdb116770363d2a3730d258540f8a65788d8e2a7ff527c19 Constructs the offline Git or HTTPS curl command for the caller's selected fixed catalog.
fn fixed_command(repo: &str, commit: &str, checkout: Option<&Path>) -> Command {
    if let Some(path) = checkout {
        let mut c = Command::new("git");
        c.arg("-C")
            .arg(path)
            .args(["show", &format!("{commit}:spec/catalog.json")]);
        c
    } else {
        let mut c = Command::new("curl");
        c.args([
            "--disable",
            "--proto",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            &format!("https://raw.githubusercontent.com/{repo}/{commit}/spec/catalog.json"),
        ]);
        c
    }
}
impl FixedCatalogReader for GitCatalogReader {
    // verus-boundary a70e5b93fe492d79f90db45d470f3161bead623ff58cc272dd2cf5b39cf0ebc7 Passes the native Command output method to read_fixed_command for this checkout or remote source.
    fn read(&self, repo: &str, commit: &str, checkout: Option<&Path>) -> Result<Vec<u8>> {
        read_fixed_command(repo, commit, checkout, Command::output)
    }
}

// verus-boundary a99e5869a16e85d478b3c9e41c0f25dcea973a6148cecd31632b89957efd73c3 Supplies the launch result and process status to fixed_read and formats the origin, stderr and exit status.
fn read_fixed_command(
    repo: &str,
    commit: &str,
    checkout: Option<&Path>,
    run: impl FnOnce(&mut Command) -> std::io::Result<std::process::Output>,
) -> Result<Vec<u8>> {
    let origin = format!("{repo}@{commit}:spec/catalog.json");
    let attempt = run(&mut fixed_command(repo, commit, checkout))
        .map(|out| (out.status.success(), out))
        .map_err(|e| format!("{origin}: {e}"));
    let out = policy::fixed_read(attempt, |out| {
        format!(
            "{origin}: process {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )
    })?;
    Ok(out.stdout)
}

// verus-boundary 28c9a9a10263e4984687b1587898b68fb255fd3035210f21528eec241b347fc4 Uses serde_json string decoding and the standard library Unicode whitespace definition.
fn nonempty(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
// verus-boundary 02e809b4f86c5e20a9c6c3587e84ac9c25d4a320109b1e30ccd9eda3faadb486 Passes scheme, authority prefix and native URL host parsing to evidence_url.
fn https(v: &Value) -> bool {
    v.as_str().is_some_and(|value| {
        let Some((scheme, authority_and_path)) = value.split_once("://") else {
            return false;
        };
        policy::evidence_url(
            scheme.eq_ignore_ascii_case("https"),
            authority_and_path.starts_with(['/', '\\', '?', '#']),
            || url::Url::parse(value).is_ok_and(|url| url.host_str().is_some()),
        )
    })
}
// verus-boundary 3b54b4d82819cfb4d9ddf1fff63deaf2f8e739b757245c10e6b8c7ea6f3e1c7f Reads the keys of a serde_json object for the requested wire schema.
fn keys_allowed(row: &Map<String, Value>, keys: &[&str]) -> bool {
    row.keys().all(|k| keys.contains(&k.as_str()))
}
// verus-boundary 4dc072fb4163711778dbfd635121e33d53c487be4f995841df1d7324b1394742 Supplies Serde fields, set membership and string facts to catalog_schema, catalog_header, requirement_error, historical_text and contract_error.
fn requirements(doc: &Value, repo: &str, allow_v1: bool) -> Result<HashSet<String>> {
    let version = doc["schema"].as_u64().ok_or("expected integer schema")?;
    if !policy::catalog_schema(version, allow_v1) {
        return Err(format!("unexpected schema {version}"));
    }
    let header = doc.as_object().is_some_and(|m| {
        m.len() == 4 && keys_allowed(m, &["schema", "repository", "requirements", "deliveries"])
    });
    if !policy::catalog_header(
        header,
        doc["repository"] == repo,
        doc["requirements"].is_array(),
    ) {
        return Err(format!(
            "{repo}: expected schema, repository, requirements and deliveries for this repository"
        ));
    }
    let mut ids = HashSet::new();
    for row in doc["requirements"].as_array().unwrap() {
        let obj = row.as_object().ok_or("requirement must be an object")?;
        let id = row["id"].as_str().unwrap_or("");
        let product = owner(id);
        match policy::requirement_error(
            product.is_ok(),
            product.as_deref() == Ok(repo),
            ids.contains(id),
            nonempty(&row["title"]),
        ) {
            1 => return Err(format!("invalid SPEC ID {id:?}")),
            2 => return Err(format!("wrong owner for {id:?}")),
            3 => return Err(format!("duplicate SPEC ID {id}")),
            4 => return Err(format!("{id}: title is required")),
            _ => {}
        }
        if version == 2 {
            let slug = id.split_once('/').unwrap().1;
            let fields = keys_allowed(
                obj,
                &[
                    "id",
                    "title",
                    "behavior",
                    "acceptance",
                    "requires",
                    "details",
                    "evidence",
                ],
            );
            let content = nonempty(&row["behavior"]) && row.get("details").is_none_or(nonempty);
            let criteria = row["acceptance"]
                .as_array()
                .is_some_and(|a| !a.is_empty() && a.iter().all(nonempty));
            let evidence = row
                .get("evidence")
                .is_none_or(|v| v.as_array().is_some_and(|a| a.iter().all(https)));
            let reason = match policy::contract_error(
                CAPABILITY.is_match(slug) && !POSITION.is_match(slug),
                fields,
                content,
                criteria,
                evidence,
            ) {
                0 => None,
                1 => Some("expected a capability name"),
                2 => Some("unknown fields"),
                3 => Some("expected nonempty behavior and details"),
                4 => Some("expected one or more observable acceptance criteria"),
                _ => Some("expected HTTPS evidence URLs"),
            };
            if let Some(error) = reason {
                return Err(format!("{id}: {error}"));
            }
        } else {
            let text = &row["text"];
            let lines = text.as_array();
            if !policy::historical_text(
                nonempty(text),
                lines.is_some_and(|v| v.iter().all(Value::is_string)),
                lines.is_some_and(|v| v.iter().any(nonempty)),
            ) {
                return Err(format!("{id}: requirement text is required"));
            }
        }
        let mut unique = HashSet::new();
        for dep in row["requires"]
            .as_array()
            .ok_or_else(|| format!("{id}: requires must be an array"))?
        {
            let value = dep
                .as_str()
                .ok_or_else(|| format!("{id}: invalid prerequisite"))?;
            owner(value)?;
            if !unique.insert(value) {
                return Err(format!("{id}: duplicate prerequisite {value}"));
            }
        }
        ids.insert(id.to_string());
    }
    Ok(ids)
}

#[derive(Debug, PartialEq, Eq)]
pub enum CatalogError {
    Invalid(String),
    Read(String),
}
impl From<String> for CatalogError {
    // verus-boundary 15412ff5edb89562443c674f8f3be87a29236d6f66b46f8eb478c679f1d2984a Converts catalog parser diagnostics to the Invalid variant while transport errors retain the Read variant.
    fn from(message: String) -> Self {
        Self::Invalid(message)
    }
}
impl From<&str> for CatalogError {
    // verus-boundary 922c4a4386488ad06fc6851c360ca6aa5f0b916804a4025289c81e28d881e7eb Converts catalog parser diagnostics to the Invalid variant while transport errors retain the Read variant.
    fn from(message: &str) -> Self {
        Self::Invalid(message.into())
    }
}
impl fmt::Display for CatalogError {
    // verus-boundary c4bfd631acc6eb40e9870ae497173eb2cb0ff9d7aa5e69215b5bd7529bcca445 Writes the stored source or validation diagnostic to the Rust formatter.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) | Self::Read(s) => f.write_str(s),
        }
    }
}

// verus-boundary d5f76374ddbc54a8c9b90063443420a22deefd274bcf22168d80d5494d52cba3 Decodes delivery fields and invokes admits_definition, delivery_shape and delivery_fields before reading fixed historical definitions through the registered reader.
pub fn parse_catalog(
    bytes: &[u8],
    repo: &str,
    allow_v1: bool,
    checkout: Option<&Path>,
    reader: &dyn FixedCatalogReader,
) -> std::result::Result<Value, CatalogError> {
    let doc = unique_json(bytes)?;
    let mut ids = requirements(&doc, repo, allow_v1)?;
    let rows = doc["deliveries"]
        .as_array()
        .ok_or("deliveries must be an array")?;
    let mut seen = HashSet::new();
    let mut historical = BTreeMap::new();
    for row in rows {
        let obj = row.as_object().ok_or("expected delivery object")?;
        let keys = ["requirement", "tag", "state", "change", "evidence"];
        let state = row["state"].as_str().unwrap_or("");
        let change = row["change"].as_str().unwrap_or("");
        let is_history = state == "historical";
        let has_definition = obj.contains_key("definition_commit");
        let admits = policy::admits_definition(
            doc["schema"] == 2,
            change == "removed",
            state == "ready",
            is_history,
        );
        if !policy::delivery_shape(
            keys.iter().all(|k| obj.contains_key(*k)),
            obj.contains_key("source_commit"),
            is_history,
            has_definition,
            admits,
            obj.len() == keys.len() + usize::from(is_history) + usize::from(has_definition),
        ) {
            return Err(format!("{repo}: unexpected or missing delivery fields").into());
        }
        let feature = row["requirement"]
            .as_str()
            .ok_or("expected requirement ID")?;
        let tag = row["tag"]
            .as_str()
            .filter(|t| valid_tag(t))
            .ok_or("invalid release tag")?;
        if !seen.insert((tag, feature)) {
            return Err(format!("duplicate delivery {feature}@{tag}").into());
        }
        let evidence = row["evidence"]
            .as_array()
            .filter(|a| a.iter().all(https))
            .ok_or("expected HTTPS delivery evidence")?;
        if !policy::delivery_fields(
            matches!(state, "planned" | "ready" | "historical"),
            matches!(change, "added" | "changed" | "fixed" | "removed"),
            state == "planned",
            !evidence.is_empty(),
            is_history,
            row["source_commit"].as_str().is_some_and(valid_oid),
        ) {
            return Err(format!("{repo}: invalid delivery state, change, evidence or historical source for {feature}@{tag}").into());
        }
        if has_definition {
            let sha = row["definition_commit"]
                .as_str()
                .filter(|x| valid_oid(x))
                .ok_or("invalid definition commit")?;
            if !historical.contains_key(sha) {
                let data = reader
                    .read(repo, sha, checkout)
                    .map_err(CatalogError::Read)?;
                historical.insert(sha, requirements(&unique_json(&data)?, repo, true)?);
            }
            if !historical[sha].contains(feature) {
                return Err(
                    format!("{repo}@{sha}: unknown removed requirement {feature:?}").into(),
                );
            }
            ids.insert(feature.to_owned());
        }
    }
    for row in rows {
        let feature = row["requirement"].as_str().unwrap();
        if !ids.contains(feature) {
            return Err(format!("{repo}: unknown requirement {feature:?}").into());
        }
    }
    Ok(doc)
}

pub(crate) const PROVIDER_READER: &str = "chrono-provider-instructions";

pub struct Catalogs<'a> {
    pub(crate) folder: PathBuf,
    checkouts: Option<PathBuf>,
    candidates: BTreeMap<String, PathBuf>,
    pub pins: BTreeMap<String, String>,
    pub hosts: BTreeMap<String, String>,
    pub(crate) separate_provider_reader: bool,
    loaded: BTreeMap<String, Value>,
    reader: &'a dyn FixedCatalogReader,
}
impl<'a> Catalogs<'a> {
    // verus-boundary d799bbc4925739fdf63a01c45aa4f7b8d05de3be4f02dd29ec5e2480a5e27a12 Decodes index entries, passing names, pins, host locales and overrides to valid_id, accepts_pin, host_locale and new_definition.
    pub fn open(
        folder: &Path,
        checkouts: Option<&Path>,
        candidates: &[(String, PathBuf)],
        reader: &'a dyn FixedCatalogReader,
    ) -> Result<Self> {
        let path = folder.join("sources.json");
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let doc = unique_json(&bytes)?;
        if doc["schema"].as_u64() != Some(1) {
            return Err("sources.json: expected schema 1".into());
        }
        let reader_field = doc.get("provider_instructions");
        let separate_provider_reader = policy::separate_provider_reader(
            reader_field.is_some(),
            reader_field.and_then(Value::as_str) == Some(PROVIDER_READER),
        )
        .ok_or_else(|| format!("sources.json: provider_instructions must be {PROVIDER_READER}"))?;
        let repos = doc["repositories"]
            .as_object()
            .ok_or("expected repositories in sources.json")?;
        let mut pins = BTreeMap::new();
        for (repo, value) in repos {
            let name = repo.strip_prefix(PREFIX).unwrap_or("");
            let valid_name = policy::valid_id(name.as_bytes(), false);
            let sha = value.as_str().unwrap_or("");
            if !policy::accepts_pin(valid_name, repo == MAIN, valid_oid(sha)) {
                return Err(format!(
                    "invalid repository or full commit in sources.json: {repo}"
                ));
            }
            pins.insert(repo.clone(), sha.to_owned());
        }
        let mut hosts = BTreeMap::new();
        if let Some(value) = doc.get("hosts") {
            for (repo, locale) in value
                .as_object()
                .ok_or("expected hosts object in sources.json")?
            {
                let locale = locale.as_str().unwrap_or("");
                if !policy::host_locale(pins.contains_key(repo), locale) {
                    return Err(format!("unbound host or invalid locale for {repo}"));
                }
                hosts.insert(repo.clone(), locale.to_owned());
            }
        }
        let mut overrides = BTreeMap::new();
        for (product, path) in candidates {
            let repo = format!("{PREFIX}{product}");
            if !policy::new_definition(
                repo == MAIN || pins.contains_key(&repo),
                overrides.contains_key(&repo),
            ) {
                return Err(format!("unknown or duplicate candidate product {product}"));
            }
            overrides.insert(repo, path.clone());
        }
        Ok(Self {
            folder: folder
                .canonicalize()
                .map_err(|e| format!("{}: {e}", folder.display()))?,
            checkouts: checkouts.map(Path::to_owned),
            candidates: overrides,
            pins,
            hosts,
            separate_provider_reader,
            loaded: BTreeMap::new(),
            reader,
        })
    }
    // verus-boundary 6000387c7bf32cb360f53ed1cdcf5a25f26453cb915321c89655979906656af2 Projects repository names from the parsed fixed index and adds its entry repository.
    pub fn repositories(&self) -> Vec<String> {
        std::iter::once(MAIN.to_owned())
            .chain(self.pins.keys().cloned())
            .collect()
    }
    // verus-boundary 6b6d1327214d1e664959587b68e26599522e8a6376dbc3bb4e62b533d332c9a1 Resolves a declared local checkout with std::path for Git object reads.
    pub fn checkout(&self, repo: &str) -> Option<PathBuf> {
        let checkouts = self.checkouts.as_ref()?;
        if repo == MAIN {
            self.folder.parent().map(Path::to_owned)
        } else {
            Some(checkouts.join(repo.strip_prefix(PREFIX)?))
        }
    }
    // verus-boundary 1deba4d8987d0caf9fbf3a556b78a689adf6455dbc48ee987f9a19bffb3be974 Reads only the file or revision selected by catalog_source and passes its bytes and origin to parse_catalog.
    fn read_document(&self, repo: &str) -> Result<Value> {
        use policy::CatalogSource;
        let checkout = self.checkout(repo);
        let source = policy::catalog_source(
            repo == MAIN,
            self.candidates.get(repo),
            self.pins.get(repo).map(String::as_str),
        )
        .ok_or_else(|| format!("unknown product {repo}"))?;
        let local = |path: &Path| -> Result<_> {
            Ok((
                fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
                path.display().to_string(),
            ))
        };
        let (bytes, source) = match source {
            CatalogSource::Candidate(path) => local(path)?,
            CatalogSource::Entry => local(&self.folder.join("catalog.json"))?,
            CatalogSource::Pinned(sha) => (
                self.reader.read(repo, sha, checkout.as_deref())?,
                format!("{repo}@{sha}:spec/catalog.json"),
            ),
        };
        parse_catalog(&bytes, repo, false, checkout.as_deref(), self.reader)
            .map_err(|e| format!("{source}: {e}"))
    }

    // A full graph has independent fixed endpoints. Keep the host's six-reader
    // budget and report failures in deterministic repository order.
    // verus-boundary 1217ca98c92c870dce2719d0c9148b282760bf0477601251c95305d58314fab5 Supplies every joined reader result in source order to catalog_batch and stores only complete batches.
    pub fn load_all(&mut self) -> Result<()> {
        let missing: Vec<_> = self
            .repositories()
            .into_iter()
            .filter(|repo| !self.loaded.contains_key(repo))
            .collect();
        for batch in missing.chunks(6) {
            let results = std::thread::scope(|scope| {
                let handles: Vec<_> = batch
                    .iter()
                    .map(|repo| scope.spawn(|| self.read_document(repo)))
                    .collect();
                let mut results = Ok(Vec::with_capacity(batch.len()));
                for handle in handles {
                    let next = handle
                        .join()
                        .unwrap_or_else(|_| Err("catalog reader terminated".into()));
                    results = policy::catalog_batch(results, next);
                }
                results
            })?;
            self.loaded.extend(batch.iter().cloned().zip(results));
        }
        Ok(())
    }

    // verus-boundary 256fb6f830957e776a89aa9d4a3af2779c14f7752c90cd8c3716076e474dae2e Uses map membership and the native document reader with missing_catalog before caching the result.
    pub fn load(&mut self, repo: &str) -> Result<&Value> {
        let missing = policy::missing_catalog(self.loaded.contains_key(repo), || {
            self.read_document(repo)
        })?;
        if let Some(doc) = missing {
            self.loaded.insert(repo.to_string(), doc);
        }
        Ok(&self.loaded[repo])
    }
    // verus-boundary 8b801285d80212e4d0e5a98f89e214129b0ae425e9465e9e51fd9afbead577d4 Supplies the catalog rows and native JSON ID comparisons to requirement_row and formats a miss.
    pub fn lookup(&mut self, id: &str) -> Result<&Value> {
        let repo = owner(id)?;
        let rows = self.load(&repo)?["requirements"]
            .as_array()
            .ok_or("expected requirements array")?;
        policy::requirement_row(rows, |row| row["id"] == id)
            .ok_or_else(|| format!("{repo}: unknown SPEC ID {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_batch_joins_all_readers_and_keeps_the_first_error_in_source_order() {
        use serde_json::json;
        use std::sync::Mutex;
        struct Reader {
            panic_on: String,
            reads: Mutex<Vec<String>>,
        }
        impl FixedCatalogReader for Reader {
            fn read(&self, repo: &str, _: &str, _: Option<&Path>) -> Result<Vec<u8>> {
                self.reads.lock().unwrap().push(repo.to_string());
                if repo == self.panic_on {
                    panic!("reader failure");
                }
                Err(format!("read failed for {repo}"))
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let a = format!("{PREFIX}a");
        let b = format!("{PREFIX}b");
        let sha = "a".repeat(40);
        let index = json!({"schema":1,"repositories":{(b.clone()):sha,(a.clone()):sha}});
        let entry = json!({"schema":2,"repository":MAIN,"requirements":[],"deliveries":[]});
        std::fs::write(folder.join("sources.json"), index.to_string()).unwrap();
        std::fs::write(folder.join("catalog.json"), entry.to_string()).unwrap();
        for (panic_on, expected) in [
            (b.clone(), format!("read failed for {a}")),
            (a.clone(), "catalog reader terminated".to_string()),
        ] {
            let reader = Reader { panic_on, reads: Mutex::default() };
            let mut catalogs = Catalogs::open(folder, None, &[], &reader).unwrap();
            assert_eq!(catalogs.repositories(), [MAIN, &a, &b]);
            assert_eq!(catalogs.load_all().unwrap_err(), expected);
            assert!(catalogs.loaded.is_empty());
            let mut reads = reader.reads.into_inner().unwrap();
            reads.sort();
            assert_eq!(reads, [a.clone(), b.clone()]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn catalog_source_preserves_launch_exit_and_success_results() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::{ExitStatus, Output};
        let repo = "chrono-harness/chrono-harness-pr";
        let commit = "f".repeat(40);
        let origin = format!("{repo}@{commit}:spec/catalog.json");
        for checkout in [None, Some(Path::new("local path"))] {
            let read = |result: std::io::Result<Output>| {
                read_fixed_command(repo, &commit, checkout, |cmd| {
                    assert_eq!(cmd.get_program(), if checkout.is_some() { "git" } else { "curl" });
                    assert!(cmd.get_args().last().unwrap().to_str().unwrap().contains(&commit));
                    result
                })
            };
            let output = |code| Output {
                status: ExitStatus::from_raw(code << 8),
                stdout: vec![0xff, 0],
                stderr: b"  denied\n".to_vec(),
            };
            assert_eq!(read(Ok(output(0))).unwrap(), [0xff, 0]);
            assert_eq!(
                read(Ok(output(7))).unwrap_err(),
                format!("{origin}: process exit status: 7: denied")
            );
            assert_eq!(
                read(Err(std::io::Error::other("missing tool"))).unwrap_err(),
                format!("{origin}: missing tool")
            );
        }
    }

    #[test]
    fn catalog_source_checks_historical_text_and_both_evidence_fields() {
        use serde_json::json;
        let repo = "chrono-harness/chrono-harness-pr";
        let mut doc = json!({"schema":1,"repository":repo,"requirements":[
            {"id":"pr/watch","title":"Watch","requires":[],"text":"watch"}],"deliveries":[]});
        let parse = |doc: &Value, old| parse_catalog(
            doc.to_string().as_bytes(), repo, old, None, &GitCatalogReader
        );
        assert!(parse(&doc, true).is_ok());
        assert_eq!(parse(&doc, false).unwrap_err().to_string(), "unexpected schema 1");
        for (text, accepted) in [
            (json!(["", "observe"]), true), (json!("  "), false), (json!([]), false),
            (json!(["\u{2003}"]), false), (json!(["x", 1]), false),
        ] {
            doc["requirements"][0]["text"] = text;
            assert_eq!(parse(&doc, true).is_ok(), accepted);
        }
        doc["schema"] = json!(2);
        let valid = json!(["HTTPS://example.org/report"]);
        doc["requirements"][0] = json!({"id":"pr/watch","title":"Watch","requires":[],
            "behavior":"watch","acceptance":["done"],"evidence":valid});
        doc["deliveries"] = json!([{"requirement":"pr/watch","tag":"v1.0.0","state":"ready",
            "change":"added","evidence":valid}]);
        assert!(parse(&doc, false).is_ok());
        for field in ["requirements", "deliveries"] {
            for invalid in ["http://example.org", "https://", "https:///x", "https://\\x", "https://?host", "https://#host", "https://bad host"] {
                let mut bad = doc.clone();
                bad[field][0]["evidence"] = json!([invalid]);
                let error = parse(&bad, false).unwrap_err();
                assert!(matches!(error, CatalogError::Invalid(_)));
                assert!(error.to_string().contains("HTTPS"), "{field}: {invalid}");
            }
        }
        doc["deliveries"] = Value::Null;
        assert_eq!(parse(&doc, false).unwrap_err(), CatalogError::Invalid("deliveries must be an array".into()));
        assert_eq!(CatalogError::Read("transport".into()).to_string(), "transport");
    }

    #[test]
    fn catalog_identity_separates_product_names_ids_pins_and_tags() {
        for id in ["a/0", "tool-2/feature_2.1", "0/a-b"] {
            assert_eq!(owner(id).unwrap(), format!("{PREFIX}{}", id.split('/').next().unwrap()));
            assert!(!policy::valid_id(id.as_bytes(), false));
        }
        for bad in ["", "/", "tool", "-tool/a", "tool/", "tool/_a", "a/b/c", "a/b!", "a/B", "a/\u{e9}"] {
            assert!(owner(bad).is_err(), "{bad}");
        }
        assert!(valid_oid(&"0123456789abcdefabcd".repeat(2)));
        for bad in ["a".repeat(39), "a".repeat(41), "F".repeat(40), format!("{}g", "a".repeat(39))] {
            assert!(!valid_oid(&bad));
        }
        for good in ["v0.0.0", "v1.2.3-rc.1+build.02", "v3.0.0+01"] {
            assert!(valid_tag(good));
        }
        for bad in ["1.2.3", "v1.0", "v01.0.0", "v1.0.0-01", "v1.0.0+"] {
            assert!(!valid_tag(bad));
        }
    }

    #[test]
    fn catalog_json_rejects_the_second_key_before_reading_its_value() {
        let input = br#"[true,-9223372036854775808,18446744073709551615,1.25,"x",null,{"x":[]},{"x":0}]"#;
        assert_eq!(
            unique_json(input).unwrap(),
            serde_json::json!([true, i64::MIN, u64::MAX, 1.25, "x", null, {"x":[]}, {"x":0}])
        );
        for invalid in [r#"{"a":1,"a":2}"#, r#"[{"a":1,"\u0061":!}]"#] {
            let error = unique_json(invalid.as_bytes()).unwrap_err();
            assert!(error.starts_with("duplicate JSON key \"a\""), "{error}");
        }
        for invalid in [r#"{"a":!}"#, "[1,", "1e900", "null false"] {
            let err = unique_json(invalid.as_bytes()).unwrap_err();
            assert!(!err.contains("duplicate JSON key"));
        }
        let error = JsonVisitor.visit_f64::<serde_json::Error>(f64::NAN).unwrap_err();
        assert_eq!(error.to_string(), "invalid number");
        let expected: &dyn de::Expected = &JsonVisitor;
        assert_eq!(expected.to_string(), "a JSON value with distinct object keys");
    }

    #[test]
    fn fixed_reads_bind_the_selected_host_path_or_https_url_to_the_commit() {
        let repo = "chrono-harness/chrono-harness-pr";
        let sha = "1111111111111111111111111111111111111111";
        let local = fixed_command(repo, sha, Some(Path::new("project with spaces")));
        assert_eq!(local.get_program(), "git");
        assert_eq!(
            local.get_args().collect::<Vec<_>>(),
            [
                "-C",
                "project with spaces",
                "show",
                &format!("{sha}:spec/catalog.json")
            ]
        );
        let remote = fixed_command(repo, sha, None);
        assert_eq!(remote.get_program(), "curl");
        assert_eq!(
            remote.get_args().collect::<Vec<_>>(),
            [
                "--disable",
                "--proto",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
                &format!("https://raw.githubusercontent.com/{repo}/{sha}/spec/catalog.json")
            ]
        );
    }
}
