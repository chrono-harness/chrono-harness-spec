//! Typed projections over the selected catalog revisions. References are not proof.
use crate::catalog::{Catalogs, PREFIX, Result, unique_json, valid_oid};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Options {
    /// Requirement ID or fully qualified node ID. Omit to enumerate the snapshot.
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

#[derive(Default)]
struct Snapshot {
    nodes: BTreeMap<String, Value>,
    requirements: BTreeMap<String, String>,
    edges: BTreeSet<(String, String, String, String)>,
    gaps: BTreeMap<String, String>,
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

// verus-boundary 63f84791e723fd64658b2bf65f8a2655123bbf59244cc42d800d1bedc5818a94 Derives a deterministic content label for local catalog definitions, not an authentication token.
fn label(value: &Value) -> String {
    Sha1::digest(value.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Snapshot {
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

    // verus-boundary 84618705a3710d49b8b05535069cad496f32357eb1e793f9576894a28a06e8e1 Parses declared facts. A fragment is caller-supplied data and cannot redefine catalog nodes.
    fn fragment(&mut self, value: &Value) -> Result<()> {
        if value["schema"] != "chrono-concepts/v1" {
            return Err("expected chrono-concepts/v1".into());
        }
        let repo = field(value, "repository")?;
        let rev = field(value, "commit")?;
        let owner = repo
            .strip_prefix(PREFIX)
            .ok_or("expected Chrono Harness owner")?;
        if !valid_oid(rev) || owner.bytes().fold(0, crate::catalog_policy::id_step) != 1 {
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
        for row in list(value, "edges")? {
            let from = field(row, "from")?;
            let rel = field(row, "relation")?;
            let to = field(row, "to")?;
            let loc = field(row, "source")?;
            if !LINKS[2..].contains(&rel) {
                return Err(format!("invalid fragment relation {rel}"));
            }
            let source = format!("{repo}@{rev}:{loc}");
            if !from.contains('@') || !to.contains('@') {
                return Err(format!("{source}: endpoints require fixed revisions"));
            }
            if !from.starts_with(&format!("{owner}@{rev}:"))
                && !to.starts_with(&format!("{owner}@{rev}:"))
            {
                return Err(format!("{source}: expected an endpoint owned by {repo}"));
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

    // verus-boundary 50157e9f1261cb972245cd77d111b3613fb084189cc073391048a32913b37926 Resolves public selector and fragment IDs to fixed catalog records, assembling a scoped adjacency list.
    fn select(mut self, opts: &Options) -> Result<Value> {
        let resolve = |id: &String| {
            self.requirements
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone())
        };
        let root = opts.start.as_ref().map(resolve);
        if let Some(id) = &root {
            if !self.nodes.contains_key(id) {
                return Err(format!("unknown graph start {id}"));
            }
        }
        let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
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
            let (here, there) = if opts.reverse {
                (&to, &from)
            } else {
                (&from, &to)
            };
            adj.entry(here.clone()).or_default().push(there.clone());
            valid.insert((from, rel, to, loc));
        }
        let mut paths = BTreeMap::new();
        if let Some(start) = &root {
            let mut queue = VecDeque::from([start.clone()]);
            paths.insert(start.clone(), None::<String>);
            while let Some(at) = queue.pop_front() {
                for next in adj.get(&at).into_iter().flatten() {
                    if !paths.contains_key(next) {
                        paths.insert(next.clone(), Some(at.clone()));
                        queue.push_back(next.clone());
                    }
                }
            }
            self.nodes.retain(|k, _| paths.contains_key(k));
        }
        let edges:Vec<_>=valid.into_iter().filter(|(a,_,b,_)|self.nodes.contains_key(a)&&self.nodes.contains_key(b))
            .map(|(from,relation,to,source)|json!({ "from":from,"relation":relation,"to":to,"source":source })).collect();
        let gaps: Vec<_> = self
            .gaps
            .into_iter()
            .map(|(repo, why)| json!({"repository":repo,"reason":why}))
            .collect();
        Ok(
            json!({"schema":"chrono-concept-graph/v1","start":root,"reverse":opts.reverse,
        "nodes":self.nodes.into_values().collect::<Vec<_>>(),"edges":edges,"predecessors":paths,"gaps":gaps}),
        )
    }
}

// verus-boundary 6103d7b4a73a0cfe30a6f78e0675db40a7a75c36e0753eadd3d248a169533396 Loads requested fixed catalogs and explicit input fragments. Failures remain visible in the returned scope.
pub fn query(catalogs: &mut Catalogs<'_>, opts: &Options) -> Result<Value> {
    for r in &opts.relation {
        if !LINKS.contains(&r.as_str()) {
            return Err(format!("unknown relation {r}"));
        }
    }
    let mut snapshot = Snapshot::default();
    for repo in catalogs.repositories() {
        let revision = catalogs.pins.get(&repo).cloned();
        match catalogs.load(&repo) {
            Ok(doc) => snapshot.catalog(&repo, &revision.unwrap_or_else(|| label(doc)), doc)?,
            Err(error) => {
                snapshot.gaps.insert(repo, error);
            }
        }
    }
    for path in &opts.fragment {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        unique_json(&data)
            .and_then(|v| snapshot.fragment(&v))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    snapshot.select(opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    const REV: &str = "1111111111111111111111111111111111111111";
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
