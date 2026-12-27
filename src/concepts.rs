//! Typed projections over the selected catalog revisions. References are not proof.
use crate::catalog::{Catalogs, MAIN, PREFIX, Result, unique_json, valid_oid};
use crate::catalog_policy::{
    RuleBinding, attach_rules, bindings_complete, needs_rule_trace, regular_blob, rule_binding,
    select_host, trace_endpoints,
};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BINDINGS: &str = ".chrono-harness/criterion-bindings.json";
const FILEMAP: &str = ".chrono-harness/FILEMAP.json";

pub(crate) trait Host {
    fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>>;
}

// verus-boundary 716f208cd2f1dc4ff4fa07533a346a3977422423b20ebe45189e8ff7d84d0782 Fetches only the indexed commit into an isolated bare repository.
fn fetch_snapshot(host: &dyn Host, repo: &str, commit: &str) -> Result<()> {
    host.call("git", &["init", "--bare", "--quiet"], None)?;
    let url = format!("https://github.com/{repo}.git");
    host.call(
        "git",
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            &url,
            commit,
        ],
        None,
    )?;
    Ok(())
}

// verus-boundary dfdc7bde2e2e9d02f3bbcbb4d251d701fb7a250f87c2e87fc8120f65a1479e1c Supplies provider_reader with the registered names and transports the indexed locale and embedded trace.
fn provider_trace(host: &dyn Host, language: &str, separate_reader: bool) -> Result<Value> {
    let locale = format!("CHRONO_INSTRUCTIONS_LOCALE={language}");
    let reader = crate::catalog_policy::provider_reader(
        separate_reader, crate::catalog::PROVIDER_READER, "chrono-instructions",
    );
    let trace = host.call(
        "env",
        &[
            &locale,
            reader,
            "rules",
            "--host-root",
            ".",
            "--trace",
            "--embedded",
        ],
        None,
    )?;
    unique_json(&trace)
}

// verus-boundary eb8d1b29b97041ee265099ef88b5c572c48db1197eeee5a9e45992167ccbdd2b Opens an indexed checkout or fetches its pin in a temporary directory, passing the registered locale and reader to provider_trace.
fn provider_graph(
    checkout: Option<&Path>,
    language: &str,
    separate_reader: bool,
    repo: &str,
    commit: &str,
    catalog: &Value,
) -> Result<Value> {
    let scratch;
    let host = &Local(if let Some(path) = checkout {
        path
    } else {
        scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
        fetch_snapshot(&Local(scratch.path()), repo, commit)?;
        scratch.path()
    });
    provider_documents(host, repo, commit, catalog, |path| {
        provider_trace(&Local(path), language, separate_reader)
    })
}

// verus-boundary 583215c7304c98edc1324907e712c889199fe6e940d552a480ebd1d75b7f2977 Read provider files from pinned_tree under regular_blob and needs_rule_trace, then stage and hash the trace inputs.
fn provider_documents(
    host: &dyn Host,
    repo: &str,
    commit: &str,
    catalog: &Value,
    read_trace: impl FnOnce(&Path) -> Result<Value>,
) -> Result<Value> {
    let files = host.call("git", &["ls-tree", "-rz", commit], None)?;
    let tree = pinned_tree(&files, "malformed tree", "malformed mode")?;
    let fetch = |path: &str| host.call("git", &["show", &format!("{commit}:{path}")], None);
    let mut docs = json!({});
    for (&name, &mode) in &tree {
        if name == BINDINGS
            || name == FILEMAP
            || name
                .strip_prefix(".chrono-harness/filemap.")
                .is_some_and(|s| s.ends_with(".json") && !s.contains('/'))
        {
            if !regular_blob(Some(mode)) {
                return Err(format!("expected regular {name}"));
            }
            docs[name] = unique_json(&fetch(name)?)?;
        }
    }
    let enabled = needs_rule_trace(tree.contains_key(".chrono-harness/rules.json"), || {
        list(&docs, BINDINGS).map(|rows| rows.iter().any(|v| v["kind"] == "rule"))
    })?;
    let mut request = json!({"repository":repo,"commit":commit,"path":FILEMAP,"bindings_path":BINDINGS,"documents":docs,"tree":tree});
    let mut matched = [true; 2];
    if enabled {
        if tree.contains_key(".chrono-harness/instructions/manifest.json") {
            return Err("manifest requires generated instruction evidence".into());
        }
        let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
        std::fs::create_dir(scratch.path().join(".chrono-harness")).map_err(|e| e.to_string())?;
        let mut digests = BTreeMap::new();
        for path in [".chrono-harness/rules.json", "CLAUDE.md", "AGENTS.md"] {
            let dest = scratch.path().join(path);
            match tree.get(path).copied() {
                mode if regular_blob(mode) => {
                    let data = fetch(path)?;
                    let digest: String = Sha256::digest(&data)
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect();
                    digests.insert(path, digest);
                    std::fs::write(dest, data).map_err(|e| e.to_string())?
                }
                Some("120000") if path == "AGENTS.md" && fetch(path)? == b"CLAUDE.md" => {
                    std::os::unix::fs::symlink("CLAUDE.md", dest).map_err(|e| e.to_string())?;
                }
                None if path == "AGENTS.md" => (),
                _ => return Err(format!("missing or unsupported {path}")),
            }
        }
        let observed = read_trace(scratch.path())?;
        for (i, part) in ["selection", "guide"].into_iter().enumerate() {
            let path = field(&observed[part], "path")?;
            matched[i] = digests
                .get(path)
                .is_some_and(|v| observed[part]["sha256"] == v.as_str());
        }
        request["rules_trace"] = observed;
    }
    // The catalog reader already obtained this product's bytes at the index pin.
    assemble(
        host,
        repo,
        commit,
        catalog,
        request,
        catalog["repository"] == repo,
        matched,
    )
}

// verus-boundary de61b6506d56f4e566b84a1d5c0c30ae1266eff7af972383753690f27742ec9e Bind serde_json bytes, one chrono-bulk exchange and an immediate process call. finish_query preserves command errors.
fn host_query(
    tool: &str,
    args: &[&str],
    input: Option<&Value>,
    run: impl FnOnce(BTreeMap<String, String>, Option<&[u8]>) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    use chrono_bulk::{Exchange, MAX_BYTES};
    let mut env = BTreeMap::new();
    let request = input
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|e| e.to_string())?;
    let exchange = match (args, request.as_deref()) {
        ([operation], Some(bytes)) => crate::catalog_policy::request_limit(tool, operation)
            .map(|limit| Exchange::new(operation, bytes, 67_108_864, 67_108_864, limit, MAX_BYTES))
            .transpose()?,
        _ => None,
    };
    let wire = match (&exchange, request.as_deref()) {
        (Some(x), Some(bytes)) => {
            x.configure(&mut env);
            Some(x.input(bytes))
        }
        (_, bytes) => bytes,
    };
    let result = run(env, wire);
    drop(request);
    crate::catalog_policy::finish_query(exchange, result, Exchange::finish)
}

pub(crate) struct Local<'a>(pub(crate) &'a Path);
impl Host for Local<'_> {
    // verus-boundary 7e747ec4f4bdc3f12559a8aedeec1e76d69bd8ea5b283847928cfad736816fb4 Launches the registered child and waits after writing stdin. Supplies write, wait and exit results to host_response.
    fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
        host_query(tool, args, input, |env, input| {
            let mut process = Command::new(tool);
            process
                .current_dir(self.0)
                .env_remove(chrono_bulk::ENV)
                .envs(env)
                .args(args)
                .stdin(if input.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = process.spawn().map_err(|e| format!("{tool}: {e}"))?;
            let write = input.map(|data| child.stdin.take().unwrap().write_all(data));
            let waited = child
                .wait_with_output()
                .map(|out| (out.status.success(), out))
                .map_err(|e| format!("{tool}: {e}"));
            let written = write.unwrap_or(Ok(())).map_err(|e| format!("{tool}: {e}"));
            let out = crate::catalog_policy::host_response(written, waited, |out| {
                format!(
                    "{tool}: {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                )
            })?;
            Ok(out.stdout)
        })
    }
}

// verus-boundary 4c360c3cbf9ff9fbdf0dab5751786823016b33bfad16a9c75e28e8730e830e51 Decode UTF-8, split NUL-delimited Git records and project each BTreeMap slot to tree_mode before inserting the borrowed path and mode.
fn pinned_tree<'a>(
    files: &'a [u8],
    malformed: &str,
    missing_mode: &str,
) -> Result<BTreeMap<&'a str, &'a str>> {
    use crate::catalog_policy::{tree_mode, TreeError};
    use std::collections::btree_map::Entry;
    let mut tree = BTreeMap::new();
    for entry in std::str::from_utf8(files)
        .map_err(|e| e.to_string())?
        .split_terminator('\0')
    {
        let (header, path) = entry.split_once('\t').ok_or(malformed)?;
        let slot = tree.entry(path);
        let parsed = header.split_once(' ').map(|(mode, _)| mode);
        let mode = tree_mode(parsed, matches!(slot, Entry::Occupied(_))).map_err(|e| match e {
            TreeError::MissingMode => missing_mode.to_owned(),
            TreeError::DuplicatePath => format!("duplicate tree entry {path}"),
        })?;
        slot.or_insert(mode);
    }
    Ok(tree)
}

// verus-boundary e11b82cb935f4efbf28cb258b693d9705b58979e4dfcf606c12eafd0cc4fc513 Read local files from pinned_tree under regular_blob and needs_rule_trace and supply observed catalog and digest matches to assemble.
fn host_graph(host: &dyn Host, repo: &str, commit: &str, catalog: &Value) -> Result<Value> {
    let files = host.call("git", &["ls-tree", "-rz", commit], None)?;
    let tree = pinned_tree(&files, "malformed Git tree", "missing Git mode")?;
    let read = |path: &str| {
        if !regular_blob(tree.get(path).copied()) {
            return Err(format!("{repo}@{commit}: missing regular {path}"));
        }
        host.call("git", &["show", &format!("{commit}:{path}")], None)
    };
    let same_catalog = unique_json(&read("spec/catalog.json")?)? == *catalog;
    let mut documents = json!({});
    for path in tree.keys().copied().filter(|p| {
        *p == FILEMAP
            || *p == BINDINGS
            || p.strip_prefix(".chrono-harness/filemap.")
                .is_some_and(|s| s.ends_with(".json") && !s.contains('/'))
    }) {
        documents[path] = unique_json(&read(path)?)?;
    }
    let mut request = json!({"repository":repo,"commit":commit,"path":FILEMAP,
         "bindings_path":BINDINGS,"documents":documents,"tree":tree});
    let mut matched = [true; 2];
    if needs_rule_trace(tree.contains_key(".chrono-harness/rules.json"), || {
        list(&request["documents"], BINDINGS).map(|rows| rows.iter().any(|r| r["kind"] == "rule"))
    })? {
        let trace = unique_json(&host.call(
            "chrono-instructions",
            &["rules", "--host-root", ".", "--trace", "--embedded"],
            None,
        )?)?;
        for (i, part) in ["selection", "guide"].into_iter().enumerate() {
            let path = field(&trace[part], "path")?;
            let digest: String = Sha256::digest(read(path)?)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            matched[i] = trace[part]["sha256"] == digest;
        }
        request["rules_trace"] = trace;
    }
    assemble(host, repo, commit, catalog, request, same_catalog, matched)
}

// verus-boundary dc6cc434aa46861151a5d74a73187248f5018c7899b0aff874261f8ef5d9526a Encodes catalog criteria and extracts the registration identity for admits_host.
fn assemble(
    host: &dyn Host,
    repo: &str,
    commit: &str,
    catalog: &Value,
    mut request: Value,
    same_catalog: bool,
    matched: [bool; 2],
) -> Result<Value> {
    let mut criteria = Vec::new();
    for requirement in list(catalog, "requirements")? {
        let key = field(requirement, "id")?;
        for value in list(requirement, "acceptance")? {
            criteria.push(format!("{key}@{commit}:criterion:{}", label(value)));
        }
    }
    request["criteria"] = json!(criteria);
    let mut result = unique_json(&host.call(
        "chrono-judge-registration",
        &["criterion-bindings-v1"],
        Some(&request),
    )?)?;
    if !crate::catalog_policy::admits_host(
        result["repository"] == repo,
        result["commit"] == commit,
        same_catalog,
        matched[0],
        matched[1],
    ) {
        return Err(format!(
            "{repo}@{commit}: registration identity mismatch (catalog={same_catalog}, selection={}, guide={})",
            matched[0], matched[1]
        ));
    }
    attach_host_facts(&mut result, &request)?;
    Ok(result)
}

// verus-boundary 83da1d18a0e89dbeed05d5fa66aa4a970a46769bf5adf5b1e4eda5ae42eb0c11 Resolve JSON pointers and read identity fields for registered_source. Project selected rules into nodes and edges under attach_rules and rule_binding.
fn attach_host_facts(result: &mut Value, request: &Value) -> Result<()> {
    let nodes = result["nodes"]
        .as_array_mut()
        .ok_or("missing registered nodes")?;
    let mut bound = BTreeMap::new();
    for node in nodes.iter_mut() {
        if node["kind"] == "rule" {
            bound.insert(
                field(node, "key")?.to_owned(),
                field(node, "instance")?.to_owned(),
            );
            continue;
        }
        let source = field(node, "source")?;
        let (path, pointer) = source.split_once('#').ok_or("missing FILEMAP pointer")?;
        let row = request["documents"][path]
            .pointer(pointer)
            .ok_or_else(|| format!("unknown registration {source}"))?;
        if !crate::catalog_policy::registered_source(
            field(row, "path")?,
            field(row, "owner")?,
            field(node, "key")?,
            field(node, "instance")?,
        ) {
            return Err(format!("registration mismatch at {source}"));
        }
        node["registration"] = row.clone();
    }
    let trace = &request["rules_trace"];
    if !attach_rules(trace["guide"]["state"].as_str()) {
        return Ok(());
    }
    let host = field(request, "repository")?
        .strip_prefix(PREFIX)
        .ok_or("invalid host")?;
    let rev = field(request, "commit")?;
    let selection = field(&trace["selection"], "path")?;
    let digest = field(&trace["source"], "sha256")?;
    let from = format!("{host}@{rev}:host:registration:{digest}:{host}");
    let mut edges = Vec::new();
    for rule in list(trace, "rules")? {
        if rule["selected"] != true {
            continue;
        }
        let key = field(rule, "id")?;
        let sha = field(rule, "sha256")?;
        match rule_binding(bound.get(key).map(String::as_str), sha) {
            RuleBinding::Conflict => return Err(format!("conflicting digest for {key}")),
            RuleBinding::Reuse => (),
            RuleBinding::Add => nodes.push(json!({"kind":"rule","key":key,"stage":"registration","instance":sha,
                "source":selection,"repository":"chrono-harness/chrono-harness-instructions",
                "catalog":trace["source"],"selection":trace["selection"],"guide":trace["guide"],"use":"unknown"})),
        }
        edges.push(json!({"from":from,"relation":"adopts","source":selection,
            "to":format!("{host}@{rev}:rule:registration:{sha}:{key}")}));
    }
    if !edges.is_empty() {
        nodes.push(
            json!({"kind":"host","key":host,"stage":"registration","instance":digest,
            "source":selection,"guide":trace["guide"]}),
        );
        result["edges"]
            .as_array_mut()
            .ok_or("missing edges")?
            .extend(edges);
    }
    Ok(())
}

#[derive(clap::Args)]
pub struct Options {
    /// Unique rule, file, requirement or fully qualified node ID. Omit to enumerate.
    pub start: Option<String>,
    /// Follow incoming links without changing their declared direction.
    #[arg(long, requires = "start")]
    pub reverse: bool,
    /// Include only these link types. Repeat for a union.
    #[arg(long)]
    pub relation: Vec<String>,
    /// Include owner bindings from an explicit local JSON document.
    #[arg(long)]
    pub fragment: Vec<PathBuf>,
}

const LINKS: &[&str] = &[
    "requires",
    "acceptance",
    "references",
    "implements",
    "checks",
    "produces",
    "consumes",
    "waits",
    "supports",
    "refutes",
    "supersedes",
    "adopts",
    "decides",
];
const KINDS: &[&str] = &[
    "intent",
    "document",
    "source",
    "rule",
    "test",
    "proof",
    "input",
    "operation",
    "artifact",
    "claim",
    "decision",
    "release",
    "host",
];

#[derive(Default, Clone)]
struct Snapshot {
    nodes: BTreeMap<String, Value>,
    requirements: BTreeMap<String, String>,
    edges: BTreeSet<(String, String, String, String)>,
    gaps: BTreeMap<String, String>,
    condition_gaps: BTreeMap<(String, String), Value>,
    contracts: BTreeMap<String, Vec<Value>>,
}

// verus-boundary 392c9e509adcde1058218747c3fc416edc12aa956d8b224076607c93d58d588c Reads a mandatory string from a fragment without coercing other JSON types.
fn field<'a>(row: &'a Value, name: &str) -> Result<&'a str> {
    row[name]
        .as_str()
        .filter(|s| !s.trim().is_empty() && *s == s.trim() && !s.contains(char::is_control))
        .ok_or_else(|| format!("expected nonempty {name}"))
}

// verus-boundary 74603462962d0318351c45afbdeb8c48538cc0adc3094a9e387dcc4cabfb0944 Decodes an owned array field of the versioned fragment protocol.
fn list<'a>(row: &'a Value, name: &str) -> Result<&'a [Value]> {
    row[name]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("expected {name} array"))
}

// verus-boundary ba684c4668b43e254ebbf063f377d5d11b39531d4cd61c1d81419cddafecbe5a Derives a deterministic content label for local catalog definitions, not an authentication token.
pub(crate) fn label(value: &Value) -> String {
    Sha1::digest(value.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Snapshot {
    // verus-boundary 2c93836930b5d142da2046cb0f31685112ad18b46428070bd881fef30b11e436 Maps waits and native indices to consume_predecessor, valid_order, first_matching and valid_cycle. Passes counts to plan_state before emitting results.
    fn plan(&self) -> Result<Value> {
        use crate::catalog_policy::{consume_predecessor, first_matching, plan_state, valid_cycle, valid_order};
        let names: Vec<_> = self
            .nodes
            .iter()
            .filter(|(_, v)| v["kind"] == "operation")
            .map(|(k, _)| k)
            .collect();
        let n = names.len();
        if n == 0 {
            return Err("plan requires operation records".into());
        }
        let mut waits = vec![Vec::new(); n];
        let mut consumers = vec![Vec::new(); n];
        let mut edges = Vec::new();
        let mut reasons = Vec::new();
        for (a, rel, b, loc) in &self.edges {
            if rel != "waits" {
                continue;
            }
            let index = |id: &String| {
                names
                    .binary_search(&id)
                    .map_err(|_| format!("{loc}: expected operation {id}"))
            };
            let (c, p) = (index(a)?, index(b)?);
            waits[c].push(edges.len());
            consumers[p].push(c);
            edges.push((c, p));
            reasons.push(json!({"consumer":a,"producer":b,"source":loc}));
        }
        let mut pending: Vec<_> = waits.iter().map(Vec::len).collect();
        let mut ready: VecDeque<_> = (0..n).filter(|&i| pending[i] == 0).collect();
        let mut pos = vec![n; n];
        let mut order = Vec::new();
        while let Some(p) = ready.pop_front() {
            pos[p] = order.len();
            order.push(names[p]);
            for &i in &consumers[p] {
                pending[i] = consume_predecessor(pending[i]).ok_or("unexpected wait counter")?;
                if pending[i] == 0 {
                    ready.push_back(i);
                }
            }
        }
        if !valid_order(&edges, &pos, n) {
            return Err("invalid plan prefix".into());
        }

        // Pick one unsatisfied edge per residual vertex. Following these edges
        // reaches a closed witness or a branch already explained by one.
        let mut seen = vec![false; n];
        let mut blocked = Vec::new();
        let mut cycles = Vec::new();
        for start in 0..n {
            if pos[start] != n || seen[start] {
                continue;
            }
            let mut path = Vec::new();
            let mut at = start;
            while !seen[at] {
                seen[at] = true;
                let &edge = first_matching(&waits[at], |&e| pos[edges[e].1] == n)
                    .ok_or("unexplained blocked operation")?;
                blocked.push(&reasons[edge]);
                path.push(edge);
                at = edges[edge].1;
            }
            if let Some(first) = path.iter().position(|&e| edges[e].0 == at) {
                let witness = &path[first..];
                if !valid_cycle(&edges, witness) {
                    return Err("broken cycle witness".into());
                }
                cycles.push(witness.iter().map(|&i| &reasons[i]).collect::<Vec<_>>());
            }
        }
        let status = plan_state(n, order.len(), blocked.len(), cycles.len())
            .ok_or("incomplete plan or missing cycle witness")?;
        Ok(
            json!({"schema":"chrono-plan/v1","status":status,
                   "order":order,"blocked":blocked,"cycles":cycles,"waits":reasons}),
        )
    }

    // verus-boundary 7d05511ebcfd2d2fd1b912f542f50da9437e8b4a123355ca11623e2f98c4ccc8 Maps catalog rows to revision-qualified identifiers and JSON pointers.
    fn catalog(&mut self, repo: &str, revision: &str, doc: &Value) -> Result<()> {
        for (index, row) in list(doc, "requirements")?.iter().enumerate() {
            let key = field(row, "id")?;
            let id = format!("{key}@{revision}");
            let source = format!("{repo}@{revision}:spec/catalog.json#/requirements/{index}");
            self.requirements.insert(key.into(), id.clone());
            self.nodes.insert(id.clone(),json!({"id":id,"key":key,"kind":"requirement","revision":revision,"source":source,"value":row["title"]}));
            for (n, target) in list(row, "requires")?.iter().enumerate() {
                self.edges.insert((
                    id.clone(),
                    "requires".into(),
                    target.as_str().unwrap().into(),
                    format!("{source}/requires/{n}"),
                ));
            }
            for (name, kind, relation) in [
                ("acceptance", "criterion", "acceptance"),
                ("evidence", "reference", "references"),
            ] {
                for (n, value) in row[name].as_array().into_iter().flatten().enumerate() {
                    let locator = format!("{source}/{name}/{n}");
                    let child = format!("{id}:{kind}:{}", label(value));
                    if self.nodes.insert(child.clone(),json!({"id":child,"kind":kind,"revision":revision,"source":locator,"value":value})).is_some(){
                        return Err(format!("ambiguous {kind} at {locator}"));
                    }
                    self.edges
                        .insert((id.clone(), relation.into(), child, locator));
                }
            }
        }
        Ok(())
    }

    // verus-boundary a8c438cde426ce1ba1983ba3f99a780239768262d9e013a5fb2ab3a8ac610a83 Passes native product bytes to valid_id and endpoint markers and ownership facts to fragment_edge before insertion.
    fn fragment(&mut self, value: &Value) -> Result<()> {
        if value["schema"] != "chrono-concepts/v1" {
            return Err("expected chrono-concepts/v1".into());
        }
        let repo = field(value, "repository")?;
        let rev = field(value, "commit")?;
        let owner = repo
            .strip_prefix(PREFIX)
            .ok_or("expected Chrono Harness owner")?;
        if !valid_oid(rev) || !crate::catalog_policy::valid_id(owner.as_bytes(), false) {
            return Err("invalid owner or commit".into());
        }
        for row in list(value, "nodes")? {
            let kind = field(row, "kind")?;
            let name = field(row, "key")?;
            let stage = field(row, "stage")?;
            let instance = field(row, "instance")?;
            let locator = field(row, "source")?;
            if !KINDS.contains(&kind) || [stage, instance].iter().any(|s| s.contains(':')) {
                return Err(format!("invalid node {name}"));
            }
            let id = format!("{owner}@{rev}:{kind}:{stage}:{instance}:{name}");
            let mut node = row.clone();
            node["id"] = json!(id);
            node["revision"] = json!(rev);
            node["source"] = json!(format!("{repo}@{rev}:{locator}"));
            if self.nodes.insert(id.clone(), node).is_some() {
                return Err(format!("duplicate node {id}"));
            }
        }
        let prefix = format!("{owner}@{rev}:");
        for row in list(value, "edges")? {
            let from = field(row, "from")?;
            let rel = field(row, "relation")?;
            let to = field(row, "to")?;
            let loc = field(row, "source")?;
            if !LINKS[2..].contains(&rel) {
                return Err(format!("invalid fragment relation {rel}"));
            }
            let source = format!("{repo}@{rev}:{loc}");
            use crate::catalog_policy::FragmentEdge;
            match crate::catalog_policy::fragment_edge(
                from.contains('@'),
                to.contains('@'),
                from.starts_with(&prefix),
                to.starts_with(&prefix),
            ) {
                FragmentEdge::Unpinned => {
                    return Err(format!("{source}: endpoints require fixed revisions"));
                }
                FragmentEdge::Foreign => {
                    return Err(format!("{source}: expected an endpoint owned by {repo}"));
                }
                FragmentEdge::Owned => {}
            }
            if !self
                .edges
                .insert((from.into(), rel.into(), to.into(), source.clone()))
            {
                return Err(format!("{source}: duplicate edge"));
            }
        }
        Ok(())
    }

    // verus-boundary fbbb460357a17c1dd8b62a02570ca1ed680f23035df3a8410155dd617b0eae86 Resolves native keys, indexes oriented edges and renders only the results certified by reach.
    fn select(mut self, opts: &Options) -> Result<Value> {
        let resolve = |id: &String| {
            self.requirements
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone())
        };
        let mut root = opts.start.clone();
        if let Some(id) = &opts.start {
            if !self.nodes.contains_key(id) {
                let mut candidates: Vec<_> = self
                    .nodes
                    .iter()
                    .filter(|(key, node)| match id.split_once("::") {
                        Some((owner, short)) => {
                            key.split_once('@').is_some_and(|(name, _)| name == owner)
                                && node["key"] == short
                        }
                        None => node["key"] == id.as_str(),
                    })
                    .map(|(k, _)| k.clone())
                    .collect();
                if candidates.iter().any(|k| k.starts_with("main@")) {
                    candidates.retain(|k| k.starts_with("main@"));
                }
                match candidates.as_slice() {
                    [key] => root = Some(key.clone()),
                    [] if self.gaps.is_empty() && self.condition_gaps.is_empty() => {
                        return Err(format!("unknown graph start {id}"));
                    }
                    [] => {
                        return Err(format!(
                            "unresolved graph start {id}: {:?} {:?}",
                            self.gaps, self.condition_gaps
                        ));
                    }
                    _ => {
                        return Err(format!(
                            "ambiguous graph start {id}: {}",
                            candidates.join(", ")
                        ));
                    }
                }
            }
        }
        let mut valid = BTreeSet::new();
        for (a, rel, b, loc) in self.edges {
            let from = resolve(&a);
            let to = resolve(&b);
            let mut available = true;
            for end in [&from, &to] {
                if !self.nodes.contains_key(end) {
                    let repo = format!(
                        "{PREFIX}{}",
                        end.split(['@', '/']).next().unwrap_or_default()
                    );
                    if !self.gaps.contains_key(&repo) {
                        return Err(format!("{loc}: unknown endpoint {end}"));
                    }
                    available = false;
                }
            }
            if !available || (!opts.relation.is_empty() && !opts.relation.contains(&rel)) {
                continue;
            }
            valid.insert((from, rel, to, loc));
        }
        let mut paths = BTreeMap::new();
        if let Some(start) = &root {
            let names: Vec<_> = self.nodes.keys().collect();
            let index: BTreeMap<_, _> = names.iter().enumerate().map(|(i, k)| (*k, i)).collect();
            let arcs: Vec<_> = valid
                .iter()
                .map(|(a, _, b, _)| {
                    if opts.reverse {
                        (index[b], index[a])
                    } else {
                        (index[a], index[b])
                    }
                })
                .collect();
            let n = names.len();
            let root = index[start];
            let mut adj = vec![Vec::new(); n];
            for (i, &(a, _)) in arcs.iter().enumerate() {
                adj[a].push(i);
            }
            let (depth, parent_edge) = crate::catalog_policy::reach(root, &adj, &arcs)?;
            for (i, name) in names.iter().enumerate() {
                if depth[i] < n {
                    let parent = (i != root).then(|| names[arcs[parent_edge[i]].0].clone());
                    paths.insert((*name).clone(), parent);
                }
            }
            self.nodes.retain(|k, _| paths.contains_key(k));
        }
        let edges:Vec<_>=valid.into_iter().filter(|(a,_,b,_)|self.nodes.contains_key(a)&&self.nodes.contains_key(b))
            .map(|(from,relation,to,source)|json!({ "from":from,"relation":relation,"to":to,"source":source })).collect();
        let mut gaps: Vec<_> = self
            .gaps
            .into_iter()
            .map(|(repo, why)| json!({"repository":repo,"reason":why}))
            .collect();
        gaps.extend(
            self.condition_gaps.into_iter().map(
                |((repo, id), why)| json!({"repository":repo,"criterion":id,"diagnostics":why}),
            ),
        );
        Ok(
            json!({"schema":"chrono-concept-graph/v1","start":root,"reverse":opts.reverse,
        "nodes":self.nodes.into_values().collect::<Vec<_>>(),"edges":edges,"predecessors":paths,"gaps":gaps}),
        )
    }
}

// verus-boundary 56535fbce061a075490fa499a68d93a76ed9df447be3483e98c7ddbf8624c674 Combines the fixed repository snapshot with optional user fragments and selects the requested graph view.
pub fn query(catalogs: &mut Catalogs<'_>, opts: &Options) -> Result<Value> {
    for r in &opts.relation {
        if !LINKS.contains(&r.as_str()) {
            return Err(format!("unknown relation {r}"));
        }
    }
    let mut snapshot = registered(catalogs, registration_owner(opts))?;
    fragments(&mut snapshot, &opts.fragment)?;
    snapshot.select(opts)
}

// verus-boundary 25cfceb46b7781991b1726febdf48a80a1ae4663b019a229cb7ad6607b3224a6 Parses explicit host selectors with registration_scope, preserving cross-host fragment scope and validated criterion identities.
fn registration_owner(opts: &Options) -> Option<&str> {
    let start = opts.start.as_deref()?;
    let qualified = start.split_once("::").map(|(owner, key)| {
        (owner, key.starts_with(&format!("{owner}/")))
    });
    // The only cross-product arcs are requirement prerequisites. In reverse
    // they cannot re-enter another host's criteria, since acceptance points out.
    crate::catalog_policy::registration_scope(opts.fragment.len(), qualified, || {
        let (requirement, tail) = start.split_once('@')?;
        let (revision, digest) = tail.split_once(":criterion:")?;
        if !valid_oid(revision) || !valid_oid(digest) {
            return None;
        }
        Some(requirement.split_once('/')?.0)
    })
}

// verus-boundary 654dab47a3498aa9f4182b1e56dd840cb766c9d63668bb740a28c04f18bebec7 Apply select_host and trace_endpoints to parsed names, JSON node identities and fixed revisions. Retain host read errors and coverage gaps.
fn registered(catalogs: &mut Catalogs<'_>, owner: Option<&str>) -> Result<Snapshot> {
    let mut snapshot = Snapshot::default();
    let root = catalogs
        .folder
        .parent()
        .ok_or("missing host root")?
        .to_owned();
    for repo in catalogs.repositories() {
        let revision = catalogs.pins.get(&repo).cloned();
        let selected = select_host(owner, repo.strip_prefix(PREFIX));
        let locale = catalogs.hosts.get(&repo).filter(|_| selected).cloned();
        let separate_reader = catalogs.separate_provider_reader;
        let checkout = catalogs.checkout(&repo);
        let local = Local(&root);
        let mut host_commit = None;
        if repo == MAIN
            && root
                .join(BINDINGS)
                .try_exists()
                .map_err(|e| e.to_string())?
        {
            let oid = local
                .call("git", &["rev-parse", "--verify", "HEAD^{commit}"], None)
                .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
                .map(|v| v.trim().to_owned());
            match oid {
                Ok(v) if valid_oid(&v) => host_commit = Some(v),
                _ => {
                    snapshot
                        .gaps
                        .insert(repo.clone(), "unavailable fixed host revision".into());
                }
            }
        }
        match catalogs.load(&repo) {
            Ok(doc) => {
                let host_result = if !selected {
                    None
                } else if let Some(locale) = locale {
                    Some(provider_graph(
                        checkout.as_deref(),
                        &locale,
                        separate_reader,
                        &repo,
                        revision.as_deref().ok_or("missing pin")?,
                        doc,
                    ))
                } else {
                    host_commit
                        .as_ref()
                        .map(|rev| host_graph(&local, &repo, rev, doc))
                };
                let identity = match &host_result {
                    Some(Ok(_)) if repo == MAIN => host_commit.unwrap(),
                    None if repo == MAIN && host_commit.is_some() => host_commit.unwrap(),
                    _ => revision.unwrap_or_else(|| label(doc)),
                };
                snapshot.catalog(&repo, &identity, doc)?;
                if let Some(result) = host_result {
                    match result {
                        Ok(fragment) => {
                            if let Some(gaps) = fragment["coverage"]["gaps"].as_object() {
                                for (id, diagnostics) in gaps {
                                    snapshot
                                        .condition_gaps
                                        .insert((repo.clone(), id.clone()), diagnostics.clone());
                                }
                            } else {
                                snapshot
                                    .gaps
                                    .insert(repo.clone(), "missing binding coverage".into());
                            }
                            snapshot.fragment(&fragment)?;
                            for edge in list(&fragment, "edges")? {
                                if edge.get("trace").is_some() {
                                    let id = field(edge, "to")?;
                                    let origin = field(edge, "from")?;
                                    let product =
                                        repo.strip_prefix(PREFIX).ok_or("wrong contract owner")?;
                                    let endpoint = |key: &str| {
                                        let node = snapshot.nodes.get(key)?;
                                        Some((node["kind"].as_str()?, node["revision"].as_str()?))
                                    };
                                    if !trace_endpoints(
                                        &identity,
                                        id.starts_with(&format!("{product}/")),
                                        origin
                                            .starts_with(&format!("{product}@{identity}:source:")),
                                        endpoint(id),
                                        endpoint(origin),
                                    ) {
                                        return Err(format!("invalid trace endpoints for {id}"));
                                    }
                                    snapshot.contracts.entry(id.to_owned()).or_default().push(json!({"contract":field(edge,"trace")?,"source":format!("{repo}@{identity}:{}",field(edge,"source")?),"implementation":origin}));
                                }
                            }
                        }
                        Err(error) => {
                            snapshot.gaps.insert(repo, error);
                        }
                    }
                }
            }
            Err(error) => {
                snapshot.gaps.insert(repo, error);
            }
        }
    }
    Ok(snapshot)
}

// verus-boundary 888a19f154602e96fd640629b523fbfd0f8cf2d6dffafabecab1e5a08992dbba Uses binding_hosts and the registered snapshot to count the entry and indexed hosts only after complete binding validation.
pub(crate) fn check_bindings(catalogs: &mut Catalogs<'_>) -> Result<usize> {
    let bindings = catalogs.folder.parent().ok_or("missing host root")?.join(BINDINGS);
    crate::catalog_policy::binding_hosts(bindings.is_file(), catalogs.hosts.len(), || {
        require_complete(&registered(catalogs, None)?)
    })?
    .ok_or_else(|| format!("{MAIN}: missing {BINDINGS}"))
}

// verus-boundary b4ce556ea2bfc8ae703cf17e0bdd3e02b45c0099353d964e78e54395f4b743f3 Format repository and criterion diagnostics when bindings_complete rejects their counts.
fn require_complete(snapshot: &Snapshot) -> Result<()> {
    if bindings_complete(snapshot.gaps.len(), snapshot.condition_gaps.len()) {
        return Ok(());
    }
    let mut errors: Vec<_> = snapshot
        .gaps
        .iter()
        .map(|(repo, why)| format!("{repo}: {why}"))
        .collect();
    errors.extend(
        snapshot
            .condition_gaps
            .iter()
            .map(|((repo, id), why)| format!("{repo} {id}: {why}")),
    );
    Err(format!("incomplete bindings:\n{}", errors.join("\n")))
}

// verus-boundary 6113b01eb28a4b721675fb7ec900f9fab497eb96ebc7dfffb52fcd0a857afd31 Builds incoming views of pinned conditions and uses first_matching on native registration gaps.
pub(crate) fn trace_catalog(catalogs: &mut Catalogs<'_>, requested: Option<&str>) -> Result<Value> {
    let mut snapshot = registered(catalogs, None)?;
    if let Some(id) = requested {
        if snapshot
            .nodes
            .get(id)
            .is_none_or(|node| node["kind"] != "criterion")
        {
            return Err(format!("expected an exact pinned criterion: {id}"));
        }
        snapshot.contracts.retain(|key, _| key == id);
        snapshot.contracts.entry(id.to_owned()).or_default();
    }
    let mut entries = vec![];
    for (id, contracts) in std::mem::take(&mut snapshot.contracts) {
        let mut graph = snapshot.clone().select(&Options {
            start: Some(id.clone()),
            reverse: true,
            relation: vec![],
            fragment: vec![],
        })?;
        let gaps = graph.as_object_mut().unwrap().remove("gaps").unwrap();
        let incomplete = crate::catalog_policy::first_matching(
            gaps.as_array().unwrap(), |g| g["criterion"] == id,
        ).is_some();
        entries.push(
            json!({"criterion":id,"contracts":contracts,"incomplete":incomplete,"consumers":graph}),
        );
    }
    Ok(
        json!({"entries":entries,"gaps":snapshot.gaps,"unbound":snapshot.condition_gaps.into_iter().map(|((repo,id),detail)|json!({"repository":repo,"criterion":id,"diagnostics":detail})).collect::<Vec<_>>() }),
    )
}

// verus-boundary 2c0962f137c22687a5664e29ea85a1593639a5e3c9d2b6c41ff7626fca78f491 Joins the explicitly requested fragment files with duplicate-key checks and path diagnostics.
fn fragments(snapshot: &mut Snapshot, paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        unique_json(&data)
            .and_then(|v| snapshot.fragment(&v))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

// verus-boundary 9447c6a47b3ca2666ec8b17278184e0a26202e5cfa1830e3bb2f3bd29cbcd091 Reads whole operation fragments without a directional graph filter.
pub fn plan(paths: &[PathBuf]) -> Result<Value> {
    let mut snapshot = Snapshot::default();
    fragments(&mut snapshot, paths)?;
    snapshot.plan()
}

// verus-boundary 8bf01ff65b49daac79811b887e17dfc839f52de2a825267075b18ddd7bc727ac Supplies decoded request or collection fields to plan_endpoints and invokes the selected host.
pub fn host_plan(
    host: &dyn Host,
    base: Option<&str>,
    candidate: Option<&str>,
    path: Option<&Path>,
) -> Result<Value> {
    let report = path
        .map(|p| {
            std::fs::read(p)
                .map_err(|e| format!("{}: {e}", p.display()))
                .and_then(|b| unique_json(&b))
        })
        .transpose()?;
    let (base, candidate) = crate::catalog_policy::plan_endpoints(
        base, candidate, report.as_ref(), |r| {
            let owner = if r["schema"] == "chrono-check-report/v1" {
                &r["request"]
            } else {
                r
            };
            Ok((field(owner, "base")?, field(owner, "candidate")?))
        },
    )?;
    inspect_plan(host, base, candidate, report.as_ref())
}

// verus-boundary 45f0e433e60aaa488c6d23e666d5769d2c12ed52f1e6830feeca5b99f179311e Decode report and Git bytes for first_matching, report_bound, plan_config, plan_row, valid_order and compared_plan.
fn inspect_plan(
    host: &dyn Host,
    base: &str,
    candidate: &str,
    report: Option<&Value>,
) -> Result<Value> {
    use crate::catalog_policy as policy;
    if !valid_oid(base) || !valid_oid(candidate) {
        return Err("expected full base and candidate commits".into());
    }
    let request = json!({"base":base,"candidate":candidate,"config":".chrono-harness/config.json","witnesses":true});
    let selection =
        unique_json(&host.call("chrono-judge-filemap", &["endpoint-tests"], Some(&request))?)?;
    let w = &selection["witnesses"];
    if !policy::prediction_bound(
        w["base"] == base,
        w["candidate"] == candidate,
        w["scheduling"] == false,
    ) {
        return Err("missing or mismatched FILEMAP witnesses".into());
    }
    let impact = &w["impact"];
    for k in ["tests", "retired_tests"] {
        if list(&selection, k)? != list(impact, k)? {
            return Err(format!("inconsistent FILEMAP {k}"));
        }
    }
    let blocked = policy::first_matching(list(&selection, "findings")?, |f| f["level"] == "error")
        .is_some();
    let mut answer = json!({"schema":"chrono-plan/v1","base":base,"candidate":candidate,
        "status":if blocked{"blocked"}else{"predicted"},"selection":selection});
    let Some(report) = report else {
        return Ok(answer);
    };
    if blocked {
        return Ok(answer);
    }
    let native = report["schema"] == "chrono-check-report/v1";
    let request = &report["request"];
    let response = &report["response"];
    let evidence = &response["evidence"];
    let plan = if native {
        let run = field(request, "request_id")?;
        let binding = &evidence["plan"]["binding"];
        if !policy::report_bound(
            response["request_id"] == run,
            binding["run"] == run,
            request["base"] == base,
            request["candidate"] == candidate,
            evidence["base"] == base,
            evidence["candidate"] == candidate,
        ) || binding["config"] != field(request, "config_sha256")?
        {
            return Err("standalone request, response or plan binding mismatch".into());
        }
        let path = field(request, "config_path")?;
        if !policy::plan_config(&path.split('/').collect::<Vec<_>>()) {
            return Err("invalid standalone config path".into());
        }
        let bytes = host.call("git", &["show", &format!("{candidate}:{path}")], None)?;
        if crate::trace::sha(&bytes) != request["config_sha256"] {
            return Err("standalone config digest mismatch".into());
        }
        &evidence["plan"]
    } else {
        let routes: Vec<_> = list(report, "judges")?
            .iter()
            .filter(|j| j["id"] == "routes")
            .collect();
        let [routes] = routes.as_slice() else {
            return Err("expected one routes result".into());
        };
        &routes["response"]["outputs"]["execution_plan"]
    };
    let tests = if native { evidence } else { &report["tests"] };
    let facts = if native {
        &evidence["git_facts"]
    } else {
        &report["git_facts"]
    };
    let identity = field(plan, "identity")?;
    if !policy::plan_bound(
        plan["binding"]["base"] == base,
        plan["binding"]["candidate"] == candidate,
        native,
        tests["plan"] == identity,
    ) {
        return Err("report plan identity differs from its endpoints".into());
    }
    let config = field(facts, "config_path")?;
    if !policy::plan_config(&config.split('/').collect::<Vec<_>>()) {
        return Err("invalid registered config path".into());
    }
    let config_bytes = host.call("git", &["show", &format!("{candidate}:{config}")], None)?;
    let digest: String = Sha256::digest(&config_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if facts["config_sha256"] != digest {
        return Err("candidate config digest mismatch".into());
    }
    let catalog = unique_json(&host.call(
        "git",
        &["show", &format!("{candidate}:spec/catalog.json")],
        None,
    )?)?;
    let repo = field(&catalog, "repository")?;
    let input = json!({"repository":repo,"commit":candidate,"plan":plan,"declarations":unique_json(&config_bytes)?["tools"]});
    let fragment =
        unique_json(&host.call("chrono-judge-routes", &["plan-concepts-v1"], Some(&input))?)?;
    if fragment["repository"] != repo || fragment["commit"] != candidate {
        return Err("wrong operation owner or candidate".into());
    }
    let mut snapshot = Snapshot::default();
    snapshot.fragment(&fragment)?;
    let order = snapshot.plan()?;
    let mut errors = Vec::new();
    let mut actual = BTreeMap::new();
    for (index, row) in list(tests, "executed")?.iter().enumerate() {
        let name = field(row, "operation")?;
        let slot = actual.entry(name);
        if !policy::plan_row(
            row["receipt"]["plan"] == identity,
            row["receipt"]["operation"] == name,
            matches!(slot, std::collections::btree_map::Entry::Occupied(_)),
        ) {
            return Err(format!("ambiguous or mismatched receipt: {name}"));
        }
        slot.or_insert(index);
    }
    let mut expected = BTreeSet::new();
    let mut positions = BTreeMap::new();
    for (id, node) in &snapshot.nodes {
        if node["kind"] != "operation" {
            continue;
        }
        let name = field(node, "key")?;
        if node["instance"] != identity || !expected.insert(name) {
            return Err(format!("wrong instance or duplicate operation: {name}"));
        }
        if let Some(i) = actual.get(name) {
            positions.insert(id, *i);
        } else {
            errors.push(format!("missing operation: {name}"))
        }
    }
    for name in actual.keys() {
        if !expected.contains(name) {
            errors.push(format!("unexpected operation: {name}"))
        }
    }
    for (consumer, relation, producer, source) in &snapshot.edges {
        if relation != "waits" {
            continue;
        }
        let (Some(&p), Some(&c)) = (positions.get(producer), positions.get(consumer)) else {
            // Missing operations were reported individually above.
            continue;
        };
        if !crate::catalog_policy::valid_order(&[(0, 1)], &[c, p], actual.len()) {
            errors.push(format!(
                "wrong order at {source}: {producer} before {consumer}"
            ))
        }
    }
    let (same_paths, same_retired) = if native {
        let paths = list(impact, "delta")?
            .iter()
            .map(|v| field(v, "path"))
            .collect::<Result<Vec<_>>>()?;
        let removed = evidence["removed"]
            .as_object()
            .ok_or("missing removal evidence")?;
        answer["comparison_scope"] =
            json!("native changed paths, selected tests and execution receipts");
        let retired = list(impact, "retired_tests")?;
        (
            evidence["changed_paths"] == json!(paths),
            policy::standalone_removals(retired.len(), removed.len(), || {
                retired
                    .iter()
                    .all(|item| item.as_str().is_some_and(|name| removed.contains_key(name)))
            }),
        )
    } else {
        (
            impact["delta"] == report["impact"]["delta"],
            impact["retired_tests"] == report["impact"]["retired_tests"],
        )
    };
    if !policy::plan_agrees(
        impact["tests"] == tests["selected"],
        same_paths,
        same_retired,
    ) {
        errors.push("selection or delta differs from execution".to_owned());
    }
    answer["operations"] = order;
    answer["plan_identity"] = json!(identity);
    answer["execution_status"] = if native {
        json!(field(response, "status")?)
    } else {
        report["status"].clone()
    };
    answer["status"] = json!(policy::compared_plan(
        errors.len(),
        answer["operations"]["status"] == "ready"
    ));
    answer["differences"] = json!(errors);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_only_registered_peer_calls() {
        use chrono_bulk::{ENV, MAX_BYTES, Receiver};
        let request = json!({"query":"原始值\n"});
        for (tool, op) in [
            ("chrono-judge-registration", "criterion-bindings-v1"),
            ("chrono-judge-routes", "plan-concepts-v1"),
            ("chrono-judge-filemap", "endpoint-tests"),
            ("chrono-ci", "trace-run-v1"),
        ] {
            let result = host_query(tool, &[op], Some(&request), |env, wire| {
                assert_eq!(env.len(), 1);
                let receiver = Receiver::parse(op, &env[ENV], MAX_BYTES, MAX_BYTES)?;
                let expected = serde_json::to_vec(&request).unwrap();
                assert_eq!(wire.unwrap(), expected);
                assert_eq!(receiver.read(wire.unwrap())?, expected);
                Ok(br#"{"ok":true}"#.to_vec())
            })
            .unwrap();
            assert_eq!(result, br#"{"ok":true}"#);
        }
        let reply = host_query("git", &["show"], None, |env, input| {
            assert!(env.is_empty() && input.is_none());
            Ok(b"snapshot".to_vec())
        })
        .unwrap();
        assert_eq!(reply, b"snapshot");
    }

    #[test]
    fn plan_query_preserves_large_inputs_and_replies() {
        use chrono_bulk::{ENV, MAX_BYTES, Receiver};
        const T: usize = 1 << 26;
        for size in [T - 1, T, T + 1] {
            let input = Value::String("a".repeat(size - 2));
            let op = "plan-concepts-v1";
            let start = std::time::Instant::now();
            let reply = host_query("chrono-judge-routes", &[op], Some(&input), |env, wire| {
                let receiver = Receiver::parse(op, &env[ENV], MAX_BYTES, MAX_BYTES)?;
                let bytes = wire.unwrap();
                assert_eq!(bytes.len(), if size < T { size } else { 80 });
                let original = receiver.read(bytes)?;
                assert_eq!(original.len(), size);
                assert!(original[1..size - 1].iter().all(|&b| b == b'a'));
                drop(original);
                let mut stdout = Vec::new();
                let output = vec![b'b'; T + 1];
                receiver.write(&mut stdout, &output)?;
                assert_eq!(stdout.len(), 80);
                Ok(stdout)
            })
            .unwrap();
            eprintln!(
                "plan-concepts-v1 {size} B + {} B in {:?}",
                reply.len(),
                start.elapsed()
            );
            assert_eq!(reply.len(), T + 1);
            assert!(reply.iter().all(|&b| b == b'b'));
        }
    }

    #[test]
    fn trace_enforces_control_limit_and_preserves_original_errors() {
        let peer = "chrono-ci";
        let op = &["trace-run-v1"];
        let at = Value::String("a".repeat(65534));
        let over = Value::String("a".repeat(65535));
        let rejected = host_query(peer, op, Some(&over), |_, _| {
            panic!("oversized request dispatched")
        });
        assert!(rejected.unwrap_err().contains("limit"));
        let failed = host_query(peer, op, Some(&at), |_, _| {
            Err("original child failure".into())
        });
        assert_eq!(failed.unwrap_err(), "original child failure");
        let missing = host_query(peer, op, Some(&at), |_, _| {
            Ok(b"chrono-bulk-v1 unbound\n".to_vec())
        });
        assert!(missing.unwrap_err().contains("receipt mismatch"));
        let success = host_query(peer, op, Some(&at), |_, _| Ok(b"{}".to_vec())).unwrap();
        assert_eq!(success, b"{}");
    }
    struct PlanHost;
    impl Host for PlanHost {
        fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
            let value = match tool {
                "chrono-judge-filemap" => {
                    assert_eq!(args, ["endpoint-tests"]);
                    let request = input.unwrap();
                    assert_eq!(request["witnesses"], true);
                    json!({"tests":["test:t"],"retired_tests":[],"findings":[],
                        "witnesses":{"base":request["base"],"candidate":request["candidate"],"scheduling":false,
                        "impact":{"tests":["test:t"],"retired_tests":[],"delta":[]}}})
                }
                "git" if args[1].ends_with(":spec/catalog.json") => json!({"repository":MAIN}),
                "git" => json!({}),
                "chrono-judge-routes" => {
                    assert_eq!(args, ["plan-concepts-v1"]);
                    assert_eq!(input.unwrap()["plan"]["identity"], "plan");
                    json!({"schema":"chrono-concepts/v1","repository":MAIN,"commit":REV,
                    "nodes":[{"kind":"operation","key":"read","source":"one","stage":"prepare","instance":"plan"},
                       {"kind":"operation","key":"write","source":"two","stage":"check","instance":"plan"}],
                    "edges":[{"from":format!("main@{REV}:operation:check:plan:write"),"relation":"waits",
                        "to":format!("main@{REV}:operation:prepare:plan:read"),"source":"predecessor"}]})
                }
                _ => panic!("unexpected tool {tool}"),
            };
            Ok(value.to_string().into_bytes())
        }
    }
    #[test]
    fn standalone_check_uses_bound_request_plan_and_observed_operations() {
        let digest = crate::trace::sha(b"{}");
        let run = |op: &str| json!({"operation":op,"receipt":{"operation":op,"plan":"plan"}});
        let request = json!({"request_id":"one","base":REV,"candidate":REV,"config_path":".chrono-harness/ci/check.json","config_sha256":digest});
        let evidence = json!({"base":REV,"candidate":REV,"git_facts":{"config_path":".chrono-harness/config.json","config_sha256":digest},
            "selected":["test:t"],"removed":{},"changed_paths":[],"executed":[run("read"),run("write")],
            "plan":{"identity":"plan","binding":{"base":REV,"candidate":REV,"config":digest,"run":"one"}}});
        let report = json!({"schema":"chrono-check-report/v1","request":request,"response":{"request_id":"one","evidence":evidence,"status":"failed"}});
        let check = |r: &Value| inspect_plan(&PlanHost, REV, REV, Some(r));
        let answer = check(&report).unwrap();
        assert_eq!(answer["status"], "matched");
        assert_eq!(answer["execution_status"], "failed");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("check.json");
        std::fs::write(&path, report.to_string()).unwrap();
        assert_eq!(host_plan(&PlanHost, None, None, Some(&path)).unwrap(), answer);
        for args in [(Some(REV), None), (Some(REV), Some(REV)), (None, Some(REV))] {
            assert_eq!(host_plan(&PlanHost, args.0, args.1, Some(&path)).unwrap_err(),
                "expected a report or both commits");
        }
        std::fs::write(&path, r#"{"schema":"chrono-check-report/v1","request":{}}"#).unwrap();
        assert!(host_plan(&PlanHost, None, None, Some(&path)).unwrap_err().contains("base"));
        for pointer in [
            "/response/request_id",
            "/request/base",
            "/request/candidate",
            "/response/evidence/base",
            "/response/evidence/candidate",
            "/response/evidence/plan/binding/run",
            "/response/evidence/plan/binding/config",
            "/response/evidence/plan/binding/base",
            "/response/evidence/plan/binding/candidate",
            "/response/evidence/executed/0/receipt/plan",
            "/response/evidence/executed/1/receipt/operation",
        ] {
            let mut wrong = report.clone();
            *wrong.pointer_mut(pointer).unwrap() = json!("wrong");
            assert!(check(&wrong).is_err(), "{pointer}");
        }
        let mut wrong = report.clone();
        wrong["response"]["request_id"] = json!("earlier");
        wrong["request"]["config_sha256"] = Value::Null;
        assert_eq!(
            check(&wrong).unwrap_err(),
            "standalone request, response or plan binding mismatch"
        );
        for path in [
            "other/file",
            ".chrono-harness/",
            ".chrono-harness/./a",
            ".chrono-harness/a//b",
            ".chrono-harness/../a",
        ] {
            let mut wrong = report.clone();
            wrong["request"]["config_path"] = json!(path);
            assert_eq!(check(&wrong).unwrap_err(), "invalid standalone config path");
            let mut wrong = report.clone();
            wrong["response"]["evidence"]["git_facts"]["config_path"] = json!(path);
            assert_eq!(check(&wrong).unwrap_err(), "invalid registered config path");
        }
        for (key, value) in [
            ("selected", json!([])),
            ("changed_paths", json!(["other"])),
            ("removed", json!({"other":{}})),
        ] {
            let mut wrong = report.clone();
            wrong["response"]["evidence"][key] = value;
            assert_eq!(
                check(&wrong).unwrap()["differences"],
                json!(["selection or delta differs from execution"])
            );
        }
        for ops in [json!([run("read")]), json!([run("write"), run("read")])] {
            let mut wrong = report.clone();
            wrong["response"]["evidence"]["executed"] = ops;
            assert_eq!(check(&wrong).unwrap()["status"], "blocked");
        }
    }
    #[test]
    fn the_actual_receipts_must_satisfy_waits_and_bind_the_same_plan() {
        let plan = json!({"identity":"plan","binding":{"base":REV,"candidate":REV}});
        let run = |name: &str| json!({"operation":name,"receipt":{"plan":"plan","operation":name}});
        let mut report = json!({"judges":[{"id":"routes","response":{"outputs":{"execution_plan":plan}}}],
            "git_facts":{"config_path":".chrono-harness/config.json","config_sha256":"44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"},
            "impact":{"delta":[],"retired_tests":[]},"status":"warn",
            "tests":{"plan":"plan","selected":["test:t"],"executed":[run("read"),run("write")]}});
        let inspect = |v: &Value| inspect_plan(&PlanHost, REV, REV, Some(v));
        assert_eq!(
            inspect_plan(&PlanHost, REV, REV, None).unwrap()["status"],
            "predicted"
        );
        let result = inspect(&report).unwrap();
        assert_eq!(result["status"], "matched");
        assert_eq!(result["execution_status"], "warn");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("check.json");
        let mut collection = report.clone();
        collection["base"] = json!(REV);
        collection["candidate"] = json!(REV);
        std::fs::write(&path, collection.to_string()).unwrap();
        assert_eq!(host_plan(&PlanHost, None, None, Some(&path)).unwrap(), result);
        let base = "d".repeat(40);
        let prediction = host_plan(&PlanHost, Some(&base), Some(REV), None).unwrap();
        assert_eq!(prediction["status"], "predicted");
        assert_eq!(prediction["base"], base);
        assert_eq!(prediction["candidate"], REV);
        assert_eq!(host_plan(&PlanHost, Some(REV), None, None).unwrap_err(),
            "expected a report or both commits");
        let mut duplicate = report.clone();
        duplicate["tests"]["executed"] = json!([run("read"), run("read")]);
        assert_eq!(
            inspect(&duplicate).unwrap_err(),
            "ambiguous or mismatched receipt: read"
        );
        let mut wrong = report.clone();
        wrong["tests"]["plan"] = json!("other");
        assert_eq!(
            inspect(&wrong).unwrap_err(),
            "report plan identity differs from its endpoints"
        );
        for key in ["delta", "retired_tests"] {
            let mut wrong = report.clone();
            wrong["impact"][key] = json!(["other"]);
            assert_eq!(inspect(&wrong).unwrap()["status"], "blocked");
        }
        report["tests"]["executed"] = json!([run("write"), run("read")]);
        assert_eq!(inspect(&report).unwrap()["status"], "blocked");
        report["tests"]["executed"] = json!([run("write")]);
        assert_eq!(inspect(&report).unwrap()["status"], "blocked");
        report["tests"]["executed"][0]["receipt"]["plan"] = json!("other");
        assert!(inspect(&report).is_err());
    }
    #[test]
    fn qualified_selectors_disambiguate_owners_without_shadowing_host_files() {
        let resolve = |owners: &[&str], name: &str| {
            let mut s = Snapshot::default();
            for owner in owners {
                let mut v = doc();
                v["repository"] = json!(format!("{PREFIX}{owner}"));
                v["nodes"] = json!([{"kind":"document","key":"README.md","stage":"registration","instance":"host","source":"FILEMAP"}]);
                v["edges"] = json!([]);
                s.fragment(&v).unwrap();
            }
            s.select(&Options {
                start: Some(name.to_string()),
                reverse: false,
                relation: vec![],
                fragment: vec![],
            })
        };
        assert!(
            resolve(&["spec", "ci"], "README.md")
                .unwrap_err()
                .contains("ambiguous")
        );
        let owners = ["main", "ci", "spec"];
        assert!(
            resolve(&owners, "README.md").unwrap()["start"]
                .as_str()
                .unwrap()
                .starts_with("main@")
        );
        assert!(
            resolve(&owners, "ci::README.md").unwrap()["start"]
                .as_str()
                .unwrap()
                .starts_with("ci@")
        );
        assert!(resolve(&owners, "unknown::README.md").is_err());
    }
    #[test]
    fn a_short_key_only_identifies_one_fixed_endpoint() {
        let opts = Options {
            start: Some("cost.measure".into()),
            reverse: true,
            relation: vec![],
            fragment: vec![],
        };
        let mut first = doc();
        first["nodes"] = json!([{"kind":"rule","key":"cost.measure","stage":"registration",
            "instance":"one","source":"selection"}]);
        first["edges"] = json!([]);
        let mut s = Snapshot::default();
        s.fragment(&first).unwrap();
        assert_eq!(
            s.select(&opts).unwrap()["start"],
            format!("ci@{REV}:rule:registration:one:cost.measure")
        );
        let mut second = first.clone();
        second["nodes"][0]["instance"] = json!("two");
        let mut s = Snapshot::default();
        s.fragment(&first).unwrap();
        s.fragment(&second).unwrap();
        let e = s.select(&opts).unwrap_err();
        assert!(e.contains("ambiguous") && e.contains(":one:") && e.contains(":two:"));
    }
    #[test]
    fn a_path_must_be_rooted_and_no_reachable_node_can_be_missing() {
        use crate::catalog_policy::{closed_set, parents_valid, reach};
        let arcs = [(0, 1), (1, 2), (2, 1)];
        assert!(parents_valid(0, &arcs, &[0, 1, 2], &[3, 0, 1]));
        assert!(!parents_valid(0, &arcs, &[0, 1, 2], &[3, 2, 1]));
        assert!(!parents_valid(0, &arcs, &[0, 1, 2], &[3, 0, 3]));
        assert!(closed_set(&arcs, &[0, 1, 2]));
        assert!(!closed_set(&arcs, &[0, 1, 3]));
        let graph = [vec![0], vec![1], vec![2], vec![]];
        assert_eq!(reach(0, &graph, &arcs).unwrap(), (vec![0,1,2,4], vec![3,0,1,3]));
        assert_eq!(reach(3, &graph, &arcs).unwrap(), (vec![4,4,4,0], vec![3;4]));
        assert_eq!(reach(4, &graph, &arcs).unwrap_err(), "invalid adjacency index");
        let mut broken = graph;
        broken[1].clear();
        assert_eq!(reach(0, &broken, &arcs).unwrap_err(),
            "incomplete traversal or invalid predecessor");
        for edge in [0, 3] {
            broken[1] = vec![edge];
            assert_eq!(reach(0, &broken, &arcs).unwrap_err(), "invalid adjacency index");
        }
    }

    #[test]
    fn plan_requires_accounted_operations_and_actual_cycles() {
        use crate::catalog_policy::plan_state;
        assert_eq!(plan_state(2, 2, 0, 0), Some("ready"));
        assert_eq!(plan_state(3, 1, 2, 1), Some("blocked"));
        for (total, ordered, blocked, cycles) in [
            (2, 1, 0, 0), (2, 3, 0, 0), (2, 1, 1, 0),
            (2, 1, 1, 2), (2, 2, 0, 1), (usize::MAX, 1, usize::MAX, 1),
        ] {
            assert_eq!(plan_state(total, ordered, blocked, cycles), None);
        }
        let plan = ops(&[(0,1), (1,0), (2,2), (3,2), (3,0)]).plan().unwrap();
        assert_eq!(plan["status"], "blocked");
        assert_eq!(plan["order"].as_array().unwrap().len(), 1);
        assert_eq!(plan["blocked"].as_array().unwrap().len(), 4);
        assert_eq!(plan["cycles"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn host_response_preserves_wait_and_exit_errors_before_write_errors() {
        use crate::catalog_policy::host_response;
        for write in [Ok(()), Err("write")] {
            let output = host_response(write, Ok((true, 7)), |_| panic!());
            assert_eq!(output, write.map(|_| 7));
            assert_eq!(host_response(write, Err("wait"), |_: u8| panic!()), Err("wait"));
            assert_eq!(host_response(write, Ok((false, "stderr")), |err| err), Err("stderr"));
        }
    }
    fn ops(pairs: &[(usize, usize)]) -> Snapshot {
        let mut v = doc();
        let stages = ["build", "test", "release", "run", "check"];
        let id = |i: usize| format!("ci@{REV}:operation:{}:one:op{i}", stages[i]);
        for (i, stage) in stages.iter().enumerate() {
            v["nodes"].as_array_mut().unwrap().push(json!({"kind":"operation","key":format!("op{i}"),"stage":stage,"instance":"one","source":"plan"}));
        }
        for (a, b) in pairs {
            v["edges"].as_array_mut().unwrap().push(json!({"from":id(*a),"to":id(*b),"relation":"waits","source":format!("plan result [out/{b}]")}));
        }
        let mut s = Snapshot::default();
        s.fragment(&v).unwrap();
        s
    }
    #[test]
    fn only_actual_waits_block_their_dependents() {
        for pairs in [
            vec![(0, 0)],
            vec![(0, 1), (1, 0)],
            vec![(0, 1), (1, 2), (2, 0)],
        ] {
            let mut links = pairs.clone();
            links.push((3, 0));
            let p = ops(&links).plan().unwrap();
            assert_eq!(p["status"], "blocked");
            assert_eq!(p["blocked"].as_array().unwrap().len(), pairs.len() + 1);
            let cycle = p["cycles"][0].as_array().unwrap();
            assert_eq!(cycle.len(), pairs.len());
            for (i, edge) in cycle.iter().enumerate() {
                assert!(edge["source"].as_str().unwrap().contains("result [out/"));
                assert_eq!(edge["producer"], cycle[(i + 1) % cycle.len()]["consumer"]);
            }
            assert!(
                p["order"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|op| op.as_str().unwrap().ends_with(":op4"))
            );
        }
    }
    #[test]
    fn extracting_a_shared_producer_unblocks_both_builds() {
        let s = ops(&[(0, 2), (1, 2)]);
        let p = s.plan().unwrap();
        assert_eq!(p["status"], "ready");
        assert_eq!(p["order"].as_array().unwrap().len(), 5);
        let pos = |k: &str| {
            p["order"]
                .as_array()
                .unwrap()
                .iter()
                .position(|s| s.as_str().unwrap().ends_with(k))
                .unwrap()
        };
        assert!(pos(":op2") < pos(":op0") && pos(":op2") < pos(":op1"));
        let mut s = ops(&[(0, 2)]);
        s.nodes.retain(|k, _| !k.ends_with(":op2"));
        assert!(s.plan().unwrap_err().contains("op2"));
        assert!(!crate::catalog_policy::valid_order(&[(1, 0)], &[1, 0], 2));
        assert!(!crate::catalog_policy::valid_cycle(&[(1, 0)], &[0]));
    }
    const REV: &str = "1111111111111111111111111111111111111111";
    struct Fixture(&'static str);
    #[test]
    fn provider_trace_keeps_locale_and_strict_flags_without_fallback() {
        struct Reader<'a>(&'a str, &'a str, Result<Vec<u8>>);
        impl Host for Reader<'_> {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                assert_eq!(tool, "env");
                assert_eq!(
                    args,
                    [
                        self.0,
                        self.1,
                        "rules",
                        "--host-root",
                        ".",
                        "--trace",
                        "--embedded",
                    ]
                );
                assert!(input.is_none());
                self.2.clone()
            }
        }
        let default = Reader(
            "CHRONO_INSTRUCTIONS_LOCALE=en",
            "chrono-instructions",
            Ok(br#"{"guide":{"state":"stale"}}"#.to_vec()),
        );
        assert_eq!(
            provider_trace(&default, "en", false).unwrap()["guide"]["state"],
            "stale"
        );
        let mut explicit = Reader(
            "CHRONO_INSTRUCTIONS_LOCALE=zh-CN",
            "chrono-provider-instructions",
            Ok(br#"{"guide":{"state":"current"}}"#.to_vec()),
        );
        assert_eq!(
            provider_trace(&explicit, "zh-CN", true).unwrap()["guide"]["state"],
            "current"
        );
        explicit.2 = Ok(b"invalid".to_vec());
        assert!(provider_trace(&explicit, "zh-CN", true).is_err());
        for message in [
            "exit status 127: reader missing",
            "exit status 2: guide is not current",
        ] {
            explicit.2 = Err(message.into());
            assert_eq!(
                provider_trace(&explicit, "zh-CN", true).unwrap_err(),
                message
            );
        }
    }

    #[test]
    fn fetch_only_the_indexed_commit_and_propagate_failure() {
        struct Git(std::cell::Cell<usize>);
        impl Host for Git {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                assert_eq!(tool, "git");
                assert!(input.is_none());
                match self.0.replace(self.0.get() + 1) {
                    0 => {
                        assert_eq!(args, ["init", "--bare", "--quiet"]);
                        Ok(vec![])
                    }
                    1 => {
                        assert_eq!(
                            args,
                            [
                                "fetch",
                                "--quiet",
                                "--depth=1",
                                "--no-tags",
                                "--no-recurse-submodules",
                                "https://github.com/chrono-harness/chrono-harness-ci.git",
                                REV
                            ]
                        );
                        Err("missing pin".into())
                    }
                    _ => panic!("unexpected command"),
                }
            }
        }
        assert_eq!(
            fetch_snapshot(
                &Git(std::cell::Cell::new(0)),
                "chrono-harness/chrono-harness-ci",
                REV
            )
            .unwrap_err(),
            "missing pin"
        );
    }
    #[test]
    fn binding_count_requires_the_entry_and_a_complete_snapshot() {
        use crate::catalog_policy::binding_hosts;
        assert_eq!(binding_hosts(false, 24, || panic!("no entry")).unwrap(), None);
        let mut snapshot = Snapshot::default();
        assert_eq!(binding_hosts(true, 24, || require_complete(&snapshot)).unwrap(), Some(25));
        assert_eq!(binding_hosts(true, 0, || Ok(())).unwrap(), Some(1));
        snapshot.gaps.insert(MAIN.into(), "unavailable fixed host revision".into());
        let failure = binding_hosts(true, 24, || require_complete(&snapshot)).unwrap_err();
        assert_eq!(failure, format!("incomplete bindings:\n{MAIN}: unavailable fixed host revision"));
        assert_eq!(binding_hosts(true, usize::MAX, || Err("read".into())).unwrap_err(), "read");
        assert_eq!(binding_hosts(true, usize::MAX, || Ok(())).unwrap_err(), "binding host count overflow");
    }

    #[test]
    fn missing_entry_binding_fails_before_a_remote_read() {
        struct NoRead;
        impl crate::catalog::FixedCatalogReader for NoRead {
            fn read(&self, _: &str, _: &str, _: Option<&Path>) -> Result<Vec<u8>> {
                panic!("unexpected external catalog");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let spec = dir.path().join("spec");
        std::fs::create_dir(&spec).unwrap();
        let repo = "chrono-harness/chrono-harness-ci";
        let index = json!({"schema":1,"repositories":{(repo):REV},"hosts":{(repo):"en"}});
        std::fs::write(spec.join("sources.json"), index.to_string()).unwrap();
        let mut catalogs = Catalogs::open(&spec, None, &[], &NoRead).unwrap();
        assert_eq!(check_bindings(&mut catalogs).unwrap_err(), format!("{MAIN}: missing {BINDINGS}"));
    }

    #[test]
    fn registration_scope_keeps_criterion_lookup_lazy() {
        use crate::catalog_policy::registration_scope;
        let qualified = Some(("spec", false));
        assert_eq!(registration_scope(1, qualified, || panic!()), None);
        assert_eq!(registration_scope(0, qualified, || panic!()), Some("spec"));
        assert_eq!(registration_scope(0, Some(("ci", true)), || None), None);
        assert_eq!(registration_scope(0, None, || Some("ci")), Some("ci"));
        let mut opts = Options {
            start: None, reverse: true, relation: vec![], fragment: vec![],
        };
        for invalid in [format!("ci/scope@bad:criterion:{REV}"), format!("ci/scope@{REV}:criterion:short")] {
            opts.start = Some(invalid);
            assert_eq!(registration_owner(&opts), None);
        }
    }

    #[test]
    fn strict_index_rejects_source_and_condition_gaps() {
        let mut snap = Snapshot::default();
        require_complete(&snap).unwrap();
        snap.gaps.insert(MAIN.into(), "missing source".into());
        assert!(
            require_complete(&snap)
                .unwrap_err()
                .contains("missing source")
        );
        snap.gaps.clear();
        for key in ["stale", "missing"] {
            snap.condition_gaps
                .insert((MAIN.into(), key.into()), json!([key]));
        }
        let err = require_complete(&snap).unwrap_err();
        assert!(err.contains(MAIN) && err.contains("stale") && err.contains("missing"));
    }
    #[test]
    fn withdrawal_does_not_hide_unaffected_rules() {
        let mut snap = Snapshot::default();
        let mut v = doc();
        v["nodes"] = json!([{"kind":"rule","key":"job.wait","stage":"registration","instance":"retained","source":"selection"}]);
        v["edges"] = json!([]);
        snap.fragment(&v).unwrap();
        let id = format!("ci/collect@{REV}:criterion:removed");
        snap.condition_gaps
            .insert((MAIN.into(), id.clone()), json!(["rule not selected"]));
        let view = snap
            .select(&Options {
                start: Some("job.wait".into()),
                reverse: true,
                relation: vec![],
                fragment: vec![],
            })
            .unwrap();
        assert_eq!(view["nodes"][0]["key"], "job.wait");
        assert_eq!(
            view["gaps"],
            json!([{"repository":MAIN,"criterion":id,"diagnostics":["rule not selected"]}])
        );
    }
    impl Host for Fixture {
        fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
            match tool {
                "git" if args == ["ls-tree", "-rz", REV] => Ok([
                    "spec/catalog.json",
                    BINDINGS,
                    FILEMAP,
                    ".chrono-harness/filemap.unit.json",
                    ".chrono-harness/rules.json",
                    "CLAUDE.md",
                ]
                .iter()
                .filter(|p| {
                    self.0 != "absent" || !matches!(**p, BINDINGS | ".chrono-harness/rules.json")
                })
                .map(|p| {
                    let mode = match (self.0, *p) {
                        ("link", "spec/catalog.json") => "120000",
                        ("executable", _) => "100755",
                        _ => "100644",
                    };
                    format!("{mode} blob {REV}\t{p}\0")
                })
                .collect::<String>()
                .into_bytes()),
                "git" => {
                    assert_eq!(args[0], "show");
                    let path = args[1].strip_prefix(&format!("{REV}:")).unwrap();
                    Ok(match path {
                        BINDINGS if self.0 == "unbound" => b"[]".to_vec(),
                        BINDINGS if self.0 == "bad-list" => b"{}".to_vec(),
                        BINDINGS => br#"[{"kind":"rule"}]"#.to_vec(),
                        FILEMAP => br#"{"files":[{"path":"src/x.rs","owner":"demo","cost":"unmeasured","edges":[{"kind":"test-execution","to":"test:unit"}],"verification":{"roots":[{"path":"src/check.rs","operation":"verify.x"}]}}]}"#.to_vec(),
                        "CLAUDE.md" if self.0 == "stale" => b"obsolete".to_vec(),
                        "spec/catalog.json" => br#"{"requirements":[]}"#.to_vec(),
                        _ => b"{}".to_vec(),
                    })
                }
                "chrono-instructions" => {
                    assert_eq!(args, ["rules", "--host-root", ".", "--trace", "--embedded"]);
                    assert!(input.is_none());
                    let hash = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
                    Ok(
                        json!({"selection":{"path":".chrono-harness/rules.json","sha256":hash},
                        "source":{"locale":"en","url":"embedded:rules.en.json","sha256":hash},
                        "rules":[{"id":"example.first","selected":true,"sha256":hash},
                            {"id":"example.disabled","selected":false,"sha256":hash}],
                        "guide":{"path":"CLAUDE.md","sha256":hash,"state":if self.0=="old" {"stale"}else{"current"}}})
                        .to_string()
                        .into_bytes(),
                    )
                }
                "chrono-judge-registration" => {
                    assert_eq!(args, ["criterion-bindings-v1"]);
                    let req = input.unwrap();
                    assert_eq!(req["repository"], MAIN);
                    assert_eq!(req["commit"], REV);
                    assert_eq!(
                        req["documents"][".chrono-harness/filemap.unit.json"],
                        json!({})
                    );
                    assert_eq!(
                        req["tree"][BINDINGS],
                        if self.0 == "executable" {
                            "100755"
                        } else {
                            "100644"
                        }
                    );
                    assert_eq!(req["rules_trace"]["guide"]["path"], "CLAUDE.md");
                    if self.0 == "reject" {
                        return Err("invalid binding".into());
                    }
                    let revision = if self.0 == "other" { "other" } else { REV };
                    Ok(json!({"schema":"chrono-concepts/v1","repository":MAIN,"commit":revision,
                        "nodes":[{"kind":"source","stage":"registration","instance":"demo","key":"src/x.rs","source":".chrono-harness/FILEMAP.json#/files/0"}],"edges":[]})
                        .to_string()
                        .into_bytes())
                }
                _ => panic!("unexpected command"),
            }
        }
    }
    #[test]
    fn scope_retains_global_selectors_requirements_and_external_arcs() {
        let mut opts = Options {
            start: None,
            reverse: false,
            relation: vec![],
            fragment: vec![],
        };
        assert_eq!(registration_owner(&opts), None);
        for global in [
            "goal.deliverable",
            "sample/path",
            "sample::sample/requirement",
        ] {
            opts.start = Some(global.into());
            assert_eq!(registration_owner(&opts), None);
        }
        for scoped in [
            "sample::src/a.rs".into(),
            "sample::rule.name".into(),
            format!("sample/id@{REV}:criterion:{REV}"),
        ] {
            opts.start = Some(scoped);
            assert_eq!(registration_owner(&opts), Some("sample"));
        }
        opts.fragment.push("extra.json".into());
        assert_eq!(registration_owner(&opts), None);
    }

    #[test]
    fn pinned_trace_requires_local_source_and_criterion_at_one_revision() {
        assert!(select_host(None, None));
        assert!(select_host(Some("spec"), Some("spec")));
        assert!(!select_host(Some("spec"), None));
        assert!(!select_host(Some("spec"), Some("spec-extra")));
        let criterion = Some(("criterion", REV));
        let source = Some(("source", REV));
        assert!(trace_endpoints(REV, true, true, criterion, source));
        for (target, origin) in [
            (source, criterion),
            (None, source),
            (criterion, None),
            (Some(("criterion", "earlier")), source),
            (criterion, Some(("source", "later"))),
        ] {
            assert!(!trace_endpoints(REV, true, true, target, origin));
        }
        assert!(!trace_endpoints(REV, false, true, criterion, source));
        assert!(!trace_endpoints(REV, true, false, criterion, source));
    }

    #[test]
    fn pinned_tree_keeps_paths_and_rejects_the_first_invalid_entry() {
        let parse = |bytes: &'static [u8]| pinned_tree(bytes, "header", "mode");
        let entries = parse(b"100644 blob a\tlong name\x00100755 blob b\tb\tc\0").unwrap();
        assert_eq!(entries, BTreeMap::from([("long name", "100644"), ("b\tc", "100755")]));
        assert!(parse(b"").unwrap().is_empty());
        assert!(parse(b"100644 blob a\t\xc3").is_err());
        assert_eq!(parse(b"no tab\0").unwrap_err(), "header");
        assert_eq!(parse(b"100644 blob a\tx\0bad\tx\0").unwrap_err(), "mode");
        assert_eq!(
            parse(b"100644 blob a\tx\x00100644 blob a\tx\0no tab\0").unwrap_err(),
            "duplicate tree entry x"
        );
    }

    #[test]
    fn provider_checks_the_pinned_documents_before_reading_a_trace() {
        struct Provider(&'static str);
        impl Host for Provider {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                if tool == "git" {
                    assert!(input.is_none());
                    if args == ["ls-tree", "-rz", REV] {
                        match self.0 {
                            "malformed" => return Ok(b"bad\0".to_vec()),
                            "mode" => return Ok(b"bad\tx\0".to_vec()),
                            "linked" => return Ok(format!("120000 blob {REV}\t{FILEMAP}\0").into_bytes()),
                            _ => (),
                        }
                        let mut entries = Fixture("ok").call(tool, args, input)?;
                        let extra = match self.0 {
                            "manifest" => "100644 blob x\t.chrono-harness/instructions/manifest.json\0",
                            "read" => "",
                            _ => "120000 blob x\tAGENTS.md\0",
                        };
                        entries.extend_from_slice(extra.as_bytes());
                        return Ok(entries);
                    }
                    if args == ["show", &format!("{REV}:AGENTS.md")] {
                        return Ok(if self.0 == "link" { b"CLAUDE.md".to_vec() } else { b"other".to_vec() });
                    }
                    if self.0 == "read" && args == ["show", &format!("{REV}:{BINDINGS}")] {
                        return Err("blob unavailable".into());
                    }
                }
                Fixture("ok").call(tool, args, input)
            }
        }
        let doc = json!({"repository":MAIN, "requirements":[]});
        let run = |case| provider_documents(&Provider(case), MAIN, REV, &doc, |root| {
            assert_eq!(case, "link");
            assert_eq!(std::fs::read_link(root.join("AGENTS.md")).unwrap(), Path::new("CLAUDE.md"));
            Fixture("ok").call("chrono-instructions",
                &["rules", "--host-root", ".", "--trace", "--embedded"], None)
                .and_then(|bytes| unique_json(&bytes))
        });
        assert_eq!(run("link").unwrap()["edges"][0]["relation"], "adopts");
        assert_eq!(run("linked").unwrap_err(), format!("expected regular {FILEMAP}"));
        assert_eq!(run("malformed").unwrap_err(), "malformed tree");
        assert_eq!(run("mode").unwrap_err(), "malformed mode");
        assert_eq!(run("manifest").unwrap_err(), "manifest requires generated instruction evidence");
        assert_eq!(run("bad-link").unwrap_err(), "missing or unsupported AGENTS.md");
        assert_eq!(run("read").unwrap_err(), "blob unavailable");
    }

    #[test]
    fn provider_rejects_a_second_mode_for_the_same_pinned_path() {
        struct Duplicate;
        impl Host for Duplicate {
            fn call(&self, tool: &str, args: &[&str], input: Option<&Value>) -> Result<Vec<u8>> {
                let actual = Fixture("ok").call(tool, args, input)?;
                if tool == "git" && args == ["ls-tree", "-rz", REV] {
                    let mut prefix = format!("120000 blob {REV}\t{BINDINGS}\0").into_bytes();
                    prefix.extend(actual);
                    Ok(prefix)
                } else {
                    Ok(actual)
                }
            }
        }
        let doc = json!({"repository":MAIN,"requirements":[]});
        let run = |host: &dyn Host| provider_documents(host, MAIN, REV, &doc, |root| {
            assert_eq!(std::fs::read(root.join("CLAUDE.md")).unwrap(), b"{}");
            assert_eq!(std::fs::read(root.join(".chrono-harness/rules.json")).unwrap(), b"{}");
            Fixture("ok").call("chrono-instructions",
                &["rules","--host-root",".","--trace","--embedded"], None)
                .and_then(|bytes| unique_json(&bytes))
        });
        let expected = format!("duplicate tree entry {BINDINGS}");
        assert_eq!(host_graph(&Duplicate, MAIN, REV, &doc).unwrap_err(), expected);
        assert_eq!(run(&Fixture("ok")).unwrap()["repository"], MAIN);
        assert_eq!(run(&Duplicate).unwrap_err(), expected);
    }

    #[test]
    fn host_reads_regular_blobs_and_only_requires_bindings_without_rules() {
        let run = |mode| host_graph(&Fixture(mode), MAIN, REV, &json!({"requirements":[]}));
        assert_eq!(
            run("link").unwrap_err(),
            format!("{MAIN}@{REV}: missing regular spec/catalog.json")
        );
        assert_eq!(
            run("absent").unwrap_err(),
            format!("expected {BINDINGS} array")
        );
        assert!(run("bad-list").is_ok());
        assert!(run("executable").is_ok());
        assert!(!regular_blob(None));
        assert!(!regular_blob(Some("160000")));
    }

    #[test]
    fn registered_source_binds_both_identity_fields_at_the_resolved_pointer() {
        let request = json!({"documents":{(FILEMAP):{"files":[{"path":"src/x.rs","owner":"demo"}]}}});
        let source = format!("{FILEMAP}#/files/0");
        let run = |key: &str, owner: &str, origin: &str| {
            let mut result = json!({"nodes":[{"kind":"source","instance":owner,"key":key,"source":origin}]});
            attach_host_facts(&mut result, &request).map(|()| result["nodes"][0]["registration"].clone())
        };
        assert_eq!(run("src/x.rs", "demo", &source).unwrap(), request["documents"][FILEMAP]["files"][0]);
        for (key, owner) in [("src/y.rs", "demo"), ("src/x.rs", "other")] {
            assert_eq!(run(key, owner, &source).unwrap_err(), format!("registration mismatch at {source}"));
        }
        assert_eq!(run("src/x.rs", "", &source).unwrap_err(), "expected nonempty instance");
        assert_eq!(run("src/x.rs", "demo", FILEMAP).unwrap_err(), "missing FILEMAP pointer");
        let missing = format!("{FILEMAP}#/files/1");
        assert_eq!(run("src/x.rs", "demo", &missing).unwrap_err(), format!("unknown registration {missing}"));
    }

    #[test]
    fn rule_attachment_reuses_an_identical_binding_and_rejects_a_conflict() {
        let mut request = json!({"repository": MAIN, "commit": REV, "rules_trace": {
            "guide":{"state":"current"}, "source":{"sha256":"source"},
            "selection":{"path":"rules.json"},
            "rules":[{"id":"chosen","selected":true,"sha256":"one"},{"selected":false}]
        }});
        let original =
            json!({"nodes":[{"kind":"rule","key":"chosen","instance":"one"}],"edges":[]});
        let mut result = original.clone();
        attach_host_facts(&mut result, &request).unwrap();
        assert_eq!(result["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(result["nodes"][1]["kind"], "host");
        assert_eq!(result["edges"].as_array().unwrap().len(), 1);
        assert_eq!(result["edges"][0]["relation"], "adopts");
        request["rules_trace"]["rules"][0]["sha256"] = json!("different");
        let mut result = original.clone();
        assert_eq!(
            attach_host_facts(&mut result, &request).unwrap_err(),
            "conflicting digest for chosen"
        );
        request["rules_trace"]["guide"]["state"] = json!("stale");
        attach_host_facts(&mut result, &request).unwrap();
        assert_eq!(result, original);
    }

    #[test]
    fn selected_rules_and_declared_checks_exist_without_criterion_edges() {
        let host =
            |mode| host_graph(&Fixture(mode), MAIN, REV, &json!({"requirements":[]})).unwrap();
        let facts = host("unbound");
        let nodes = list(&facts, "nodes").unwrap();
        assert!(
            nodes
                .iter()
                .any(|n| n["key"] == "example.first" && n["use"] == "unknown")
        );
        assert!(!nodes.iter().any(|n| n["key"] == "example.disabled"));
        let edges = list(&facts, "edges").unwrap();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0]["relation"], "adopts");
        assert!(edges[0]["to"].as_str().unwrap().ends_with(":example.first"));
        let file = nodes.iter().find(|n| n["key"] == "src/x.rs").unwrap();
        assert_eq!(file["registration"]["cost"], "unmeasured");
        assert_eq!(file["registration"]["edges"][0]["to"], "test:unit");
        assert_eq!(
            file["registration"]["verification"]["roots"][0]["operation"],
            "verify.x"
        );
        assert!(list(&host("old"), "edges").unwrap().is_empty());
        let mut bad = facts.clone();
        bad["nodes"][0]["key"] = json!("wrong.rs");
        let request =
            json!({"documents":{(FILEMAP):{"files":[{"path":"src/x.rs","owner":"demo"}]}}});
        assert!(
            attach_host_facts(&mut bad, &request)
                .unwrap_err()
                .contains("registration mismatch")
        );
    }
    #[test]
    fn snapshots_require_the_same_owner_revision_catalog_and_host_bytes() {
        assert!(host_graph(&Fixture("ok"), MAIN, REV, &json!({"requirements":[]})).is_ok());
        assert!(host_graph(&Fixture("ok"), MAIN, REV, &json!({"changed":true})).is_err());
        for mode in ["stale", "other", "reject"] {
            assert!(host_graph(&Fixture(mode), MAIN, REV, &json!({"requirements":[]})).is_err());
        }
        for omitted in 0..5 {
            let mut bits = [true; 5];
            bits[omitted] = false;
            assert!(!crate::catalog_policy::admits_host(
                bits[0], bits[1], bits[2], bits[3], bits[4]
            ));
        }
    }
    fn doc() -> Value {
        let a = format!("ci@{REV}:source:dev:one:a");
        let b = format!("ci@{REV}:document:dev:one:b");
        json!({"schema":"chrono-concepts/v1","repository":"chrono-harness/chrono-harness-ci","commit":REV,
        "nodes":[{"key":"a","kind":"source","stage":"dev","instance":"one","source":"src/a.rs"},
                 {"key":"b","kind":"document","stage":"dev","instance":"one","source":"README.md"}],
        "edges":[{"from":a,"to":b,"relation":"references","source":"map:1"},{"from":b,"to":a,"relation":"references","source":"map:2"}]})
    }
    #[test]
    fn reordering_is_not_renaming_and_revisions_do_not_alias() {
        let ids = |rev, values| {
            let doc =
                json!({"requirements":[{"id":"ci/sample","requires":[],"acceptance":values}]});
            let mut snap = Snapshot::default();
            snap.catalog("chrono-harness/chrono-harness-ci", rev, &doc)
                .unwrap();
            snap.nodes.into_keys().collect::<BTreeSet<_>>()
        };
        let before = ids(REV, json!(["A", "B"]));
        assert_eq!(before, ids(REV, json!(["B", "A"])));
        assert_ne!(before, ids(REV, json!(["A1", "A2", "B"])));
        assert!(before.is_disjoint(&ids(
            "2222222222222222222222222222222222222222",
            json!(["A", "B"])
        )));
        let mut snap = Snapshot::default();
        snap.fragment(&doc()).unwrap();
        assert!(
            snap.fragment(&doc())
                .unwrap_err()
                .contains("duplicate node")
        );
    }

    #[test]
    fn mutual_references_terminate_and_preserve_orientation() {
        let mut snap = Snapshot::default();
        let mut v = doc();
        snap.fragment(&v).unwrap();
        let opts = Options {
            start: Some(v["edges"][0]["from"].as_str().unwrap().into()),
            reverse: true,
            relation: vec![],
            fragment: vec![],
        };
        let result = snap.select(&opts).unwrap();
        assert_eq!(result["edges"].as_array().unwrap().len(), 2);
        assert_eq!(result["predecessors"].as_object().unwrap().len(), 2);
        v["edges"].as_array_mut().unwrap().reverse();
        v["nodes"].as_array_mut().unwrap().reverse();
        let mut again = Snapshot::default();
        again.fragment(&v).unwrap();
        assert_eq!(result, again.select(&opts).unwrap());
    }
    #[test]
    fn fragment_edges_bind_either_local_endpoint_and_reject_an_unrelated_pair() {
        for field in ["from", "to"] {
            let mut value = doc();
            value["edges"][0][field] = json!(format!("other@{REV}:source:dev:one:a"));
            Snapshot::default().fragment(&value).unwrap();
            value["edges"][0][field] = json!("unbound");
            assert!(Snapshot::default().fragment(&value).unwrap_err().ends_with("endpoints require fixed revisions"));
        }
        let mut value = doc();
        value["commit"] = json!("2".repeat(40));
        assert!(Snapshot::default().fragment(&value).unwrap_err().ends_with("expected an endpoint owned by chrono-harness/chrono-harness-ci"));
    }

    #[test]
    fn invalid_binds_do_not_create_endpoints() {
        let mut v = doc();
        v["edges"][0]["to"] = json!("ci/sample");
        assert!(
            Snapshot::default()
                .fragment(&v)
                .unwrap_err()
                .contains("fixed revisions")
        );
        v["edges"][0]["to"] = json!(format!("absent@{REV}"));
        let mut snap = Snapshot::default();
        snap.fragment(&v).unwrap();
        let opts = Options {
            start: None,
            reverse: false,
            relation: vec![],
            fragment: vec![],
        };
        assert!(snap.select(&opts).unwrap_err().contains("absent"));
        let mut v = doc();
        v["edges"][0]["relation"] = json!("requires");
        assert!(Snapshot::default().fragment(&v).is_err());
        let mut v = doc();
        v["repository"] = json!("chrono-harness/chrono-harness-other");
        assert!(Snapshot::default().fragment(&v).is_err());
        let mut v = doc();
        v["nodes"][1] = v["nodes"][0].clone();
        assert!(Snapshot::default().fragment(&v).is_err());
    }
}
