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

// verus-boundary ba684c4668b43e254ebbf063f377d5d11b39531d4cd61c1d81419cddafecbe5a Derives a deterministic content label for local catalog definitions, not an authentication token.
pub(crate) fn label(value: &Value) -> String {
    Sha1::digest(value.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Snapshot {
    // verus-boundary 414751ee255f429221982d09654e8f6539fc92cf9b6c4b164fab99f8a2f6e315 Indexes the supplied operation records and renders the certified prefix and closed witnesses with their source locators.
    fn plan(&self) -> Result<Value> {
        use crate::catalog_policy::{consume_predecessor, valid_cycle, valid_order};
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
                let &edge = waits[at]
                    .iter()
                    .find(|&&e| pos[edges[e].1] == n)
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
        Ok(
            json!({"schema":"chrono-plan/v1","status":if blocked.is_empty(){"ready"}else{"blocked"},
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

    // verus-boundary 34a91cb50ba2e2ab6a2b77fc0b72a3521dfe873f76eb06e46399468441c96f9e Resolves public selector and fragment IDs to fixed catalog records, assembling a scoped adjacency list.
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
            let mut depth = vec![n; n];
            let mut parent_edge = vec![arcs.len(); n];
            let mut queue = VecDeque::from([root]);
            depth[root] = 0;
            while let Some(at) = queue.pop_front() {
                for &edge in &adj[at] {
                    let next = arcs[edge].1;
                    if depth[next] == n {
                        depth[next] = depth[at] + 1;
                        parent_edge[next] = edge;
                        queue.push_back(next);
                    }
                }
            }
            if !crate::catalog_policy::parents_valid(root, &arcs, &depth, &parent_edge)
                || !crate::catalog_policy::closed_set(&arcs, &depth)
            {
                return Err("incomplete traversal or invalid predecessor".into());
            }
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

// verus-boundary e95154e27910390519b34593fbbf069f5d74a1ce70800c763a3585a779318e3e Loads requested fixed catalogs and explicit input fragments. Failures remain visible in the returned scope.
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
    fragments(&mut snapshot, &opts.fragment)?;
    snapshot.select(opts)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_path_must_be_rooted_and_no_reachable_node_can_be_missing() {
        use crate::catalog_policy::{closed_set, parents_valid};
        let arcs = [(0, 1), (1, 2), (2, 1)];
        assert!(parents_valid(0, &arcs, &[0, 1, 2], &[3, 0, 1]));
        assert!(!parents_valid(0, &arcs, &[0, 1, 2], &[3, 2, 1]));
        assert!(!parents_valid(0, &arcs, &[0, 1, 2], &[3, 0, 3]));
        assert!(closed_set(&arcs, &[0, 1, 2]));
        assert!(!closed_set(&arcs, &[0, 1, 3]));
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
