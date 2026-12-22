use crate::catalog::{Catalogs, MAIN, PREFIX, Result, owner};
use crate::catalog_policy;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

// verus-boundary 136e78eb2c43b1f332d45889b721b015c56f859574955cfb31b144c1b78e1d14 Projects the validated requires array from its serde_json representation.
fn dependencies(row: &Value) -> Vec<String> {
    row["requires"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

// verus-boundary d14680ec07b4a425cd5399917a45b650f4c6bd5a44b0fa36ace50bab28fcd4cf Resolve catalog IDs and use query_node and query_edges to project ordered ranks and reached edges into JSON.
pub fn query(catalogs: &mut Catalogs<'_>, command: &str, argument: Option<&str>) -> Result<Value> {
    if command == "list" {
        if let Some(product) = argument {
            let mut rows: Vec<_> = catalogs.load(&format!("{PREFIX}{product}"))?["requirements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| json!({"id":r["id"],"title":r["title"]}))
                .collect();
            rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
            return Ok(json!({"product":product,"requirements":rows}));
        }
        let mut names = catalogs.repositories();
        names.sort();
        return Ok(
            json!({"products":names.iter().map(|name|&name[PREFIX.len()..]).collect::<Vec<_>>()}),
        );
    }
    let id = argument.unwrap_or("");
    if command == "show" {
        let repo = owner(id)?;
        let mut source = json!({"repository":repo,"path":"spec/catalog.json"});
        if repo != MAIN {
            let commit = catalogs
                .pins
                .get(&repo)
                .ok_or_else(|| format!("owner repository {repo} is absent from sources.json"))?;
            source["commit"] = json!(commit);
        }
        return Ok(json!({"source":source,"requirement":catalogs.lookup(id)?}));
    }

    let mut graph = Graph::default();
    if command == "needs" {
        let mut stack = vec![(None, id.to_string())];
        while let Some((source, name)) = stack.pop() {
            if graph.nodes.contains_key(&name) {
                continue;
            }
            let row = catalogs.lookup(&name).map_err(|e| match source {
                Some(parent) => format!("{parent} requires {name}: {e}"),
                None => e,
            })?;
            let deps = dependencies(row);
            stack.extend(deps.iter().map(|d| (Some(name.clone()), d.clone())));
            graph.insert(name, deps);
        }
    } else {
        if command != "check" && command != "impact" {
            return Err(format!("unknown graph query {command}"));
        }
        catalogs.load_all()?;
        for repo in catalogs.repositories() {
            for row in catalogs.load(&repo)?["requirements"].as_array().unwrap() {
                graph.insert(row["id"].as_str().unwrap().into(), dependencies(row));
            }
        }
    }
    let order = graph.topological()?;
    if command != "check" && !graph.nodes.contains_key(id) {
        return Err(format!("unknown SPEC ID {id}"));
    }
    let positions: HashMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, node)| (node.as_str(), i))
        .collect();
    let mut marks = Vec::with_capacity(order.len());
    let mut related = Vec::new();
    for node in &order {
        let prerequisites: Vec<_> = graph.nodes[node]
            .iter()
            .map(|dep| positions[dep.as_str()])
            .collect();
        let (reached, include) =
            catalog_policy::query_node(command == "needs", node == id, &prerequisites, &marks)
                .ok_or_else(|| format!("prerequisite of {node} occurs after its consumer"))?;
        marks.push(reached);
        if include {
            related.push(node);
        }
    }
    if command == "check" {
        let edges: usize = graph.nodes.values().map(Vec::len).sum();
        return Ok(
            json!({"repositories":catalogs.pins.len()+1,"requirements":order.len(),"requires_edges":edges}),
        );
    }
    let mut edges = Vec::new();
    for (node, marked) in order.iter().zip(&marks) {
        for dep in catalog_policy::query_edges(*marked, &graph.nodes[node]) {
            if marks[positions[dep.as_str()]] {
                edges.push([node, dep]);
            }
        }
    }
    Ok(json!({"id":id,"related":related,"edges":edges}))
}

#[derive(Default)]
struct Graph {
    nodes: HashMap<String, Vec<String>>,
    insertion: Vec<String>,
}
impl Graph {
    // verus-boundary 15a4feddf953e7221b18b55c97c75d4e96db4690dcfb384c7c286d70090b001c Stores an ID and its declared adjacency in Rust containers with their insertion order.
    fn insert(&mut self, id: String, deps: Vec<String>) {
        self.insertion.push(id.clone());
        self.nodes.insert(id, deps);
    }
    // verus-boundary cc9faf5515bc3261d4156a4e43c075fe84f4cd63c0fa7bb4d7e3babe21c7cf2a Supply named edges and queue storage to advance_queue and covers_graph and format a blocked chain on failure.
    fn topological(&self) -> Result<Vec<String>> {
        let mut sequence = Vec::new();
        let mut seen = HashSet::new();
        let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut pending = HashMap::new();
        for node in &self.insertion {
            let deps = &self.nodes[node];
            for key in std::iter::once(node).chain(deps) {
                if seen.insert(key) {
                    sequence.push(key.as_str());
                }
            }
            pending.insert(node.as_str(), deps.len());
            for dep in deps {
                if !self.nodes.contains_key(dep) {
                    return Err(format!("{node} requires missing SPEC {dep}"));
                }
                dependents.entry(dep).or_default().push(node);
            }
        }
        let mut ready: VecDeque<_> = sequence.into_iter().filter(|s| pending[s] == 0).collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(node) = ready.pop_front() {
            order.push(node.to_string());
            if let Some(parents) = dependents.get(node) {
                for parent in parents {
                    let count = pending.get_mut(parent).unwrap();
                    let (remaining, enqueue) = catalog_policy::advance_queue(*count)
                        .ok_or_else(|| format!("extra dependency for {parent}"))?;
                    *count = remaining;
                    if enqueue {
                        ready.push_back(parent);
                    }
                }
            }
        }
        if !catalog_policy::covers_graph(order.len(), self.nodes.len()) {
            // Every remaining vertex has a remaining predecessor. Following them
            // produces a concrete cycle even when the first blocked node is outside it.
            let mut node = self
                .insertion
                .iter()
                .find(|s| pending[s.as_str()] > 0)
                .unwrap();
            let mut positions = HashMap::new();
            let mut chain = Vec::new();
            loop {
                if let Some(start) = positions.insert(node.as_str(), chain.len()) {
                    chain.push(node.as_str());
                    return Err(format!("dependency cycle: {}", chain[start..].join(" -> ")));
                }
                chain.push(node.as_str());
                node = self.nodes[node]
                    .iter()
                    .find(|s| pending[s.as_str()] > 0)
                    .unwrap();
            }
        }
        Ok(order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{FixedCatalogReader, GitCatalogReader, parse_catalog, unique_json};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const REPO: &str = "chrono-harness/chrono-harness-pr";
    const SHA: &str = "1111111111111111111111111111111111111111";
    const ROOT: &str = "main/query";
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn row(id: &str, requires: &[&str]) -> Value {
        json!({"id":id,"title":id,"behavior":"Return a fixed result.","acceptance":["Return the ID."],"requires":requires})
    }
    fn catalog(repo: &str, rows: Vec<Value>) -> Value {
        json!({"schema":2,"repository":repo,"requirements":rows,"deliveries":[]})
    }
    struct Sample {
        dir: PathBuf,
        documents: HashMap<String, Value>,
        reads: Mutex<Vec<(String, String, Option<PathBuf>)>>,
    }
    impl Sample {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "chrono-spec-graph-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let product = catalog(
                REPO,
                vec![
                    row("pr/left", &["pr/base"]),
                    row("pr/right", &["pr/base"]),
                    row("pr/base", &[]),
                ],
            );
            let main = catalog(MAIN, vec![row(ROOT, &["pr/left", "pr/right"])]);
            let index = json!({"schema":1,"repositories":{REPO:SHA}});
            fs::write(dir.join("sources.json"), index.to_string()).unwrap();
            fs::write(dir.join("catalog.json"), main.to_string()).unwrap();
            Self {
                dir,
                documents: HashMap::from([(REPO.into(), product)]),
                reads: Mutex::default(),
            }
        }
    }
    impl Drop for Sample {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.dir).unwrap();
        }
    }
    impl FixedCatalogReader for Sample {
        fn read(&self, repo: &str, sha: &str, checkout: Option<&Path>) -> Result<Vec<u8>> {
            self.reads.lock().unwrap().push((
                repo.into(),
                sha.into(),
                checkout.map(Path::to_owned),
            ));
            self.documents
                .get(repo)
                .map(|d| d.to_string().into_bytes())
                .ok_or_else(|| format!("missing fixed commit {sha} for {repo}"))
        }
    }

    #[test]
    fn concepts_preserve_provenance_and_never_promote_a_reference() {
        let mut s = Sample::new();
        let options = |reverse| crate::concepts::Options {
            start: Some("pr/base".into()),
            reverse,
            relation: vec!["requires".into()],
            fragment: vec![],
        };
        let mut c = Catalogs::open(&s.dir, None, &[], &s).unwrap();
        let hit = crate::concepts::query(&mut c, &options(true)).unwrap();
        assert_eq!(hit["nodes"].as_array().unwrap().len(), 4);
        assert_eq!(hit["edges"].as_array().unwrap().len(), 4);
        assert_eq!(hit["gaps"], json!([]));
        assert!(
            hit["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["key"] == "pr/base" && n["revision"] == SHA)
        );
        assert_eq!(
            crate::concepts::query(&mut c, &options(false)).unwrap()["edges"],
            json!([])
        );
        drop(c);
        s.documents.clear();
        let mut c = Catalogs::open(&s.dir, None, &[], &s).unwrap();
        let mut local = options(false);
        local.start = Some(ROOT.into());
        let partial = crate::concepts::query(&mut c, &local).unwrap();
        assert_ne!(partial["gaps"], json!([]));
        assert_eq!(partial["nodes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn partial_diamond_keeps_only_edges_between_reached_nodes() {
        let sample = Sample::new();
        let mut c = Catalogs::open(&sample.dir, Some(&sample.dir), &[], &sample).unwrap();
        let impact = query(&mut c, "impact", Some("pr/left")).unwrap();
        assert_eq!(impact["related"], json!([ROOT]));
        assert_eq!(impact["edges"], json!([[ROOT, "pr/left"]]));
        let needs = query(&mut c, "needs", Some("pr/left")).unwrap();
        assert_eq!(needs["related"], json!(["pr/base"]));
        assert_eq!(needs["edges"], json!([["pr/left", "pr/base"]]));
        let leaf = query(&mut c, "impact", Some(ROOT)).unwrap();
        assert_eq!(leaf["related"], json!([]));
        assert_eq!(leaf["edges"], json!([]));
        assert_eq!(catalog_policy::query_node(true, false, &[1], &[true]), None);
        assert!(catalog_policy::query_edges(false, &[1, 2]).is_empty());
        assert_eq!(catalog_policy::query_edges(true, &[1, 2]), &[1, 2]);
        assert_eq!(catalog_policy::advance_queue(2), Some((1, false)));
        assert_eq!(catalog_policy::advance_queue(1), Some((0, true)));
        assert_eq!(catalog_policy::advance_queue(0), None);
    }

    #[test]
    fn diamond_consumers_share_one_fixed_repository_snapshot() {
        let sample = Sample::new();
        let mut c = Catalogs::open(&sample.dir, Some(&sample.dir), &[], &sample).unwrap();
        assert_eq!(
            query(&mut c, "list", None).unwrap()["products"],
            json!(["main", "pr"])
        );
        assert!(sample.reads.lock().unwrap().is_empty());
        let show = query(&mut c, "show", Some("pr/left")).unwrap();
        assert_eq!(
            show["source"],
            json!({"repository": REPO,"path":"spec/catalog.json","commit":SHA})
        );
        assert_eq!(show["requirement"], row("pr/left", &["pr/base"]));
        let ids = query(&mut c, "list", Some("pr")).unwrap();
        assert_eq!(ids["requirements"][0]["id"], "pr/base");
        let needs = query(&mut c, "needs", Some(ROOT)).unwrap();
        assert_eq!(needs["edges"].as_array().unwrap().len(), 4);
        assert_eq!(needs["related"][0], "pr/base");
        let impact = query(&mut c, "impact", Some("pr/base")).unwrap();
        assert_eq!(impact["related"], json!(["pr/left", "pr/right", ROOT]));
        assert_eq!(
            query(&mut c, "check", None).unwrap(),
            json!({"repositories":2,"requirements":4,"requires_edges":4})
        );
        assert_eq!(
            *sample.reads.lock().unwrap(),
            vec![(
                REPO.to_string(),
                SHA.to_string(),
                Some(sample.dir.join("pr"))
            )]
        );
    }

    #[test]
    fn candidates_override_the_fixed_endpoint_and_preserve_missing_edges() {
        let sample = Sample::new();
        let path = sample.dir.join("candidate.json");
        let write = |r| fs::write(&path, catalog(REPO, r).to_string()).unwrap();
        write(vec![row("pr/left", &["pr/gone"]), row("pr/right", &[])]);
        let overrides = [("pr".into(), path.clone())];
        let mut c = Catalogs::open(&sample.dir, None, &overrides, &sample).unwrap();
        assert!(
            query(&mut c, "check", None)
                .unwrap_err()
                .contains("pr/left requires missing SPEC pr/gone")
        );
        assert!(
            query(&mut c, "needs", Some("pr/left"))
                .unwrap_err()
                .contains("pr/left requires pr/gone")
        );
        write(vec![
            row("pr/left", &["pr/right"]),
            row("pr/right", &["pr/left"]),
        ]);
        let mut c = Catalogs::open(&sample.dir, None, &overrides, &sample).unwrap();
        let error = query(&mut c, "check", None).unwrap_err();
        assert!(error.contains("cycle") && error.contains("pr/left") && error.contains("pr/right"));
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn catalog_cache_keeps_one_success_and_never_caches_a_failed_read() {
        let sample = Sample::new();
        let proposal = sample.dir.join("proposal.json");
        let overrides = [("pr".into(), proposal.clone())];
        let mut c = Catalogs::open(&sample.dir, Some(&sample.dir), &overrides, &sample).unwrap();
        assert_eq!(c.checkout(MAIN), sample.dir.canonicalize().unwrap().parent().map(Path::to_owned));
        assert_eq!(c.checkout(REPO), Some(sample.dir.join("pr")));
        assert_eq!(c.checkout("unknown"), None);
        assert!(c.lookup("pr/new").unwrap_err().contains("proposal.json"));
        let proposed = catalog(REPO, vec![row("pr/other", &[]), row("pr/new", &[])]);
        fs::write(&proposal, proposed.to_string()).unwrap();
        assert_eq!(c.lookup("pr/new").unwrap()["id"], "pr/new");
        fs::remove_file(&proposal).unwrap();
        assert_eq!(c.load(REPO).unwrap(), &proposed);
        assert_eq!(c.lookup("pr/absent").unwrap_err(), format!("{REPO}: unknown SPEC ID pr/absent"));
        assert!(sample.reads.lock().unwrap().is_empty());
        let mut unbound = Catalogs::open(&sample.dir, None, &[], &sample).unwrap();
        assert_eq!(unbound.checkout(MAIN), None);
        assert_eq!(unbound.checkout(REPO), None);
        assert!(query(&mut unbound, "show", Some("absent/item")).unwrap_err().contains("absent from sources.json"));
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn catalog_candidates_never_fall_back_to_local_or_pinned_contents() {
        let sample = Sample::new();
        let path = sample.dir.join("override.json");
        let overrides = [("main".into(), path.clone()), ("pr".into(), path.clone())];
        let mut catalogs = Catalogs::open(&sample.dir, None, &overrides, &sample).unwrap();
        for repo in [MAIN, REPO] {
            assert!(catalogs.load(repo).unwrap_err().contains("override.json"));
        }
        let doc = catalog(MAIN, vec![row("main/alternate", &[])]);
        fs::write(&path, doc.to_string()).unwrap();
        assert_eq!(catalogs.load(MAIN).unwrap(), &doc);
        assert!(catalogs.load(REPO).unwrap_err().contains("override.json"));
        assert!(
            catalogs
                .load("unknown")
                .unwrap_err()
                .contains("unknown product")
        );
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn host_locale_requires_a_pinned_repository_and_exact_language() {
        let sample = Sample::new();
        let write = |hosts: Value| {
            let index = json!({"schema":1,"repositories":{REPO:SHA},"hosts":hosts});
            fs::write(sample.dir.join("sources.json"), index.to_string()).unwrap();
        };
        for lang in ["en", "zh-CN"] {
            write(json!({REPO:lang}));
            let catalogs = Catalogs::open(&sample.dir, None, &[], &sample).unwrap();
            assert_eq!(catalogs.hosts[REPO], lang);
        }
        for hosts in [json!({MAIN:"en"}), json!({REPO:"zh"}), json!({REPO:null})] {
            write(hosts);
            assert!(matches!(Catalogs::open(&sample.dir, None, &[], &sample),
                Err(e) if e.contains("unbound host or invalid locale")));
        }
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn only_the_entry_index_selects_a_separate_provider_reader() {
        let mut sample = Sample::new();
        let mut default = Catalogs::open(&sample.dir, None, &[], &sample).unwrap();
        default.load(REPO).unwrap();
        assert!(!default.separate_provider_reader);
        drop(default);
        sample.documents.get_mut(REPO).unwrap()["provider_instructions"] =
            json!("chrono-provider-instructions");
        let mut invalid = Catalogs::open(&sample.dir, None, &[], &sample).unwrap();
        assert!(invalid.load(REPO).unwrap_err().contains("expected schema"));
        assert!(!invalid.separate_provider_reader);

        let index = json!({"schema":1,"repositories":{REPO:SHA},"hosts":{REPO:"en"},
            "provider_instructions":"chrono-provider-instructions"});
        fs::write(sample.dir.join("sources.json"), index.to_string()).unwrap();
        let explicit = Catalogs::open(&sample.dir, None, &[], &sample).unwrap();
        assert!(explicit.separate_provider_reader);
    }

    #[test]
    fn provider_reader_rejects_unlisted_programs_and_invalid_types_before_fetch() {
        let sample = Sample::new();
        for value in [
            json!("unknown"),
            json!("chrono-instructions"),
            json!("/bin/chrono-provider-instructions"),
            json!("./chrono-provider-instructions"),
            json!("chrono-provider-instructions --version"),
            json!(null),
            json!(false),
            json!(["chrono-provider-instructions"]),
        ] {
            let index = json!({"schema":1,"repositories":{REPO:SHA},"provider_instructions":value});
            fs::write(sample.dir.join("sources.json"), index.to_string()).unwrap();
            assert!(
                matches!(Catalogs::open(&sample.dir, None, &[], &sample),
                    Err(e) if e.contains("provider_instructions")),
                "unexpected result for {value}"
            );
        }
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn an_external_pin_requires_a_product_name_with_an_alphanumeric_first_byte() {
        let sample = Sample::new();
        let repo = format!("{PREFIX}-wrong");
        let index = json!({"schema":1,"repositories":{repo:SHA}});
        fs::write(sample.dir.join("sources.json"), index.to_string()).unwrap();
        assert!(matches!(Catalogs::open(&sample.dir, None, &[], &sample),
            Err(e) if e.contains("invalid repository")));
        assert!(sample.reads.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_ambiguous_json_and_invalid_requirements() {
        assert!(
            unique_json(br#"{"obj":{"item":1,"item":2}}"#)
                .unwrap_err()
                .contains("duplicate JSON key")
        );
        for (rows, reason) in [
            (vec![row("other/task", &[])], "wrong owner"),
            (
                vec![row("pr/watch", &[]), row("pr/watch", &[])],
                "duplicate SPEC ID",
            ),
            (
                vec![row("pr/watch", &["pr/one", "pr/one"])],
                "duplicate prerequisite",
            ),
            (vec![row("pr/issue-16", &[])], "capability name"),
            (vec![row("pr/watch", &["WHOOPS"])], "invalid SPEC ID"),
        ] {
            let bytes = catalog(REPO, rows).to_string();
            let error =
                parse_catalog(bytes.as_bytes(), REPO, false, None, &GitCatalogReader).unwrap_err();
            assert!(error.to_string().contains(reason), "{error}");
        }
        for (field, value) in [
            ("behavior", json!(" ")),
            ("acceptance", json!([])),
            ("evidence", json!(["file:x"])),
            ("evidence", json!(["https:example.org/bare"])),
            ("evidence", json!(["https:///empty-authority"])),
            ("extra", Value::Null),
        ] {
            let mut invalid = row("pr/watch", &[]);
            invalid[field] = value;
            assert!(
                parse_catalog(
                    catalog(REPO, vec![invalid]).to_string().as_bytes(),
                    REPO,
                    false,
                    None,
                    &GitCatalogReader
                )
                .is_err()
            );
        }
    }

    #[test]
    fn historical_definition_is_bound_once_and_errors_keep_the_source() {
        let mut sample = Sample::new();
        sample
            .documents
            .insert(REPO.into(), catalog(REPO, vec![row("pr/old", &[])]));
        let mut doc = catalog(REPO, vec![]);
        let delivery = json!({"requirement":"pr/old","tag":"v1.0.0","state":"ready","change":"removed","definition_commit":SHA,"evidence":["https://example.org/old"]});
        let mut later = delivery.clone();
        later["tag"] = json!("v1.0.1");
        doc["deliveries"] = json!([delivery, later]);
        let raw = doc.to_string();
        parse_catalog(raw.as_bytes(), REPO, false, None, &sample).unwrap();
        assert_eq!(sample.reads.lock().unwrap().len(), 1);
        sample.documents.clear();
        assert!(
            matches!(parse_catalog(raw.as_bytes(),REPO,false,None,&sample),Err(crate::catalog::CatalogError::Read(e)) if e.contains(SHA))
        );
    }
}
