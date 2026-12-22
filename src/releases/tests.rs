use super::*;
use sha1::{Digest, Sha1};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;

const REPO: &str = "chrono-harness/chrono-harness-pr";
const ID: &str = "pr/run-watch";
const TAG: &str = "v0.1.22";
const COMMIT: &str = "71714ad17d32301e0ca1f5cb3f59acbf5258fad2";

struct NoDefinitions;

#[test]
fn adoption_requires_the_received_asset_and_an_execution_on_that_revision() {
    let opts = Adoption {
        criterion: String::new(),
        tag: "v0.1.2".into(),
        asset: "tool".into(),
        received: "binary".into(),
        report: "report".into(),
        host_commit: COMMIT.into(),
        operation: None,
        reverse: false,
    };
    let digest = crate::trace::sha(b"real");
    let asset = json!({"digest":format!("sha256:{digest}")});
    let mut receipt = json!({"request":{"candidate":COMMIT},"runner":{"sha256":digest,"path":"tool","version":"0.1.2"}});
    assert_eq!(
        join_asset(&opts, &asset, b"real", &receipt).unwrap()["state"],
        "adopted"
    );
    assert_eq!(
        join_asset(&opts, &asset, b"other", &receipt).unwrap()["state"],
        "mismatch"
    );
    receipt["runner"]["version"] = json!("0.1.1");
    assert_eq!(
        join_asset(&opts, &asset, b"real", &receipt).unwrap()["reason"],
        "runner version"
    );
    receipt["request"]["candidate"] = json!("other");
    assert_eq!(
        join_asset(&opts, &asset, b"real", &receipt).unwrap()["reason"],
        "host revision"
    );
    assert!(join_asset(&opts, &asset, b"real", &json!({"tools":["tool"]})).is_err());
    assert!(used_tool(&receipt, Some("execute")).is_err());
}

#[test]
fn adoption_matches_the_commit_of_an_endpoint_without_ignoring_conflicts() {
    let opts = Adoption {
        criterion: String::new(),
        tag: "v0.1.2".into(),
        asset: "tool".into(),
        received: "binary".into(),
        report: "report".into(),
        host_commit: COMMIT.into(),
        operation: None,
        reverse: false,
    };
    let digest = crate::trace::sha(b"tool");
    let asset = json!({"digest":format!("sha256:{digest}")});
    let check = |report: &Value| join_asset(&opts, &asset, b"tool", report);
    let endpoint = json!({"commit":COMMIT,"tree":"e".repeat(40),"root":"checkout"});
    let mut report = json!({"candidate":COMMIT,"request":{"candidate":endpoint},
        "runner":{"path":"bin/tool","sha256":digest,"version":"0.1.2"}});
    let accepted = check(&report).unwrap();
    assert_eq!(accepted["state"], "adopted");
    assert_eq!(accepted["host_commit"], COMMIT);
    for bad in [
        json!({"commit":"f".repeat(40)}),
        json!({}),
        json!({"commit":7}),
        Value::Null,
    ] {
        report["request"]["candidate"] = bad;
        assert_eq!(check(&report).unwrap()["reason"], "host revision");
    }
    report["request"]["candidate"] = endpoint;
    report["candidate"] = json!("f".repeat(40));
    assert_eq!(check(&report).unwrap()["reason"], "host revision");
    report.as_object_mut().unwrap().remove("candidate");
    assert_eq!(check(&report).unwrap()["state"], "adopted");
    report["request"]["candidate"] = json!({});
    assert!(check(&report).is_err());
}

#[test]
fn operation_adoption_requires_one_bound_execution_across_both_report_formats() {
    let opts = Adoption {
        criterion: String::new(),
        tag: "v0.1.2".into(),
        asset: "tool".into(),
        received: "binary".into(),
        report: "report".into(),
        host_commit: COMMIT.into(),
        operation: Some("build".into()),
        reverse: false,
    };
    let digest = crate::trace::sha(b"tool");
    let asset = json!({"digest":format!("sha256:{digest}")});
    let row = json!({"operation":"build","receipt":{"operation":"build","process":{
        "exit_code":1,"executable":"bin/tool","sha256":digest
    }}});
    for mut report in [
        json!({"candidate":COMMIT,"tests":{"executed":[row]}}),
        json!({"request":{"candidate":COMMIT},"response":{"evidence":{"executed":[row]}}}),
    ] {
        let result = join_asset(&opts, &asset, b"tool", &report).unwrap();
        assert_eq!(result["state"], "adopted");
        assert_eq!(result["execution"]["exit_code"], 1);
        report["tests"]["executed"] = json!([row]);
        report["response"]["evidence"]["executed"] = json!([row]);
        assert!(
            join_asset(&opts, &asset, b"tool", &report)
                .unwrap_err()
                .contains("found 2")
        );
    }
    let mut wrong = json!({"candidate":COMMIT,"tests":{"executed":[row]}});
    wrong["tests"]["executed"][0]["receipt"]["operation"] = json!("other");
    assert!(
        used_tool(&wrong, Some("build"))
            .unwrap_err()
            .contains("unbound")
    );
}

#[test]
fn adoption_diagnostics_preserve_the_first_mismatch() {
    let opts = Adoption {
        criterion: String::new(),
        tag: "v0.1.2".into(),
        asset: "tool".into(),
        received: "binary".into(),
        report: "report".into(),
        host_commit: COMMIT.into(),
        operation: None,
        reverse: false,
    };
    let digest = crate::trace::sha(b"tool");
    let asset = json!({"digest":format!("sha256:{digest}")});
    let mut report = json!({"candidate":COMMIT,"request":{"candidate":"wrong"},
        "runner":{"path":"bin/tool","sha256":"wrong","version":"old"}});
    let check = |report: &Value, bytes: &[u8]| {
        join_asset(&opts, &asset, bytes, report).unwrap()["reason"].clone()
    };
    assert_eq!(check(&report, b"wrong"), "host revision");
    report["request"]["candidate"] = json!(COMMIT);
    assert_eq!(check(&report, b"wrong"), "received asset digest");
    assert_eq!(check(&report, b"tool"), "executed binary digest");
    report["runner"]["sha256"] = json!(digest);
    assert_eq!(check(&report, b"tool"), "runner version");
    report["runner"]["path"] = json!("");
    assert!(join_asset(&opts, &asset, b"tool", &report).is_err());
}

impl FixedCatalogReader for NoDefinitions {
    fn read(&self, _: &str, _: &str, _: Option<&Path>) -> Result<Vec<u8>> {
        panic!("unexpected external definition")
    }
}

struct Mock {
    replies: RefCell<VecDeque<Result<Vec<u8>>>>,
    calls: RefCell<Vec<Vec<String>>>,
}
impl Mock {
    fn new(rows: Vec<Value>) -> Self {
        Self {
            replies: RefCell::new(
                rows.into_iter()
                    .map(|r| Ok(serde_json::to_vec(&r).unwrap()))
                    .collect(),
            ),
            calls: Default::default(),
        }
    }
}
impl Github for Mock {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.calls
            .borrow_mut()
            .push(args.iter().map(|s| (*s).to_owned()).collect());
        self.replies
            .borrow_mut()
            .pop_front()
            .expect("unexpected request")
    }
}

fn metadata() -> Value {
    serde_json::from_str(include_str!(
        "../../tests/fixtures/spec-release-github.json"
    ))
    .unwrap()
}

fn catalog() -> Value {
    json!({"schema":1,"repository":REPO,
        "requirements":[{"id":ID,"title":"Read selected run","text":"Read the job result","requires":[]}],
        "deliveries":[{"requirement":ID,"tag":TAG,"state":"ready","change":"fixed","evidence":["https://example.com/result"]}]})
}

#[cfg(unix)]
#[test]
fn github_command_keeps_argv_launch_error_and_failed_process_separate() {
    use github::CommandGithub;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};
    let gh = CommandGithub(|command| {
        assert_eq!(command.get_program(), "gh");
        let args = command.get_args().map(|v| v.to_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(&args[..3], ["api", "--hostname", "github.com"]);
        let (status, message) = match &args[3..] {
            ["graphql", "-f", "query=a b"] => (0, ""),
            ["repos/not-found"] => (1, "gh: missing (HTTP 404)"),
            ["repos/denied"] => (7, " gh: denied (HTTP 403)\n"),
            ["repos/missing-tool"] => return Err(std::io::Error::other("unavailable")),
            unexpected => panic!("unexpected command {unexpected:?}"),
        };
        Ok(Output {
            status: ExitStatus::from_raw(status << 8),
            stdout: vec![0, 0xff],
            stderr: message.as_bytes().to_vec(),
        })
    });
    assert_eq!(gh.run(&["graphql", "-f", "query=a b"]).unwrap(), [0, 0xff]);
    assert_eq!(github::api(&gh, "repos/not-found", true).unwrap(), None);
    assert_eq!(github::api(&gh, "repos/not-found", false).unwrap_err(),
        "gh api repos/not-found (exit status: 1): gh: missing (HTTP 404)");
    assert_eq!(github::api(&gh, "repos/denied", true).unwrap_err(),
        "gh api repos/denied (exit status: 7): gh: denied (HTTP 403)");
    assert_eq!(github::api(&gh, "repos/missing-tool", true).unwrap_err(), "gh api: unavailable");
}

#[test]
fn release_listing_checks_draft_before_filtering_and_rejects_duplicate_tags() {
    let list = |rows: &[Value]| {
        let gh = Mock::new(vec![]);
        let page = rows.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
        gh.replies.borrow_mut().push_back(Ok(page.into_bytes()));
        let result = github::list(&gh, REPO);
        let calls = gh.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][0], "--paginate");
        assert_eq!(calls[0][1], format!("repos/{REPO}/releases?per_page=100"));
        result
    };
    let ignored = json!({"tag_name":"next","draft":false});
    let rows = list(&[ignored.clone(), metadata(), ignored]).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[TAG], metadata());
    assert_eq!(list(&[metadata(), metadata()]).unwrap_err(),
        format!("{REPO}: inconsistent duplicate Release {TAG}"));
    assert_eq!(list(&[json!({"tag_name":"next"}), metadata()]).unwrap_err(),
        format!("{REPO}: malformed release listing"));
}

fn release_catalogs(dir: &Path, doc: &Value) -> Catalogs<'static> {
    let index = json!({"schema":1,"repositories":{(REPO):COMMIT}});
    std::fs::write(dir.join("sources.json"), index.to_string()).unwrap();
    let path = dir.join("local.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    Catalogs::open(dir, None, &[("pr".into(), path)], &NoDefinitions).unwrap()
}

fn release_snapshot(doc: &Value, meta: Value) -> Mock {
    use base64::Engine;
    let raw = doc.to_string();
    let hash = oid(&raw);
    let tree = "b".repeat(40);
    Mock::new(vec![
        meta,
        json!({"ref":format!("refs/tags/{TAG}"),"object":{"type":"commit","sha":COMMIT}}),
        json!({"truncated":false,"tree":[{"type":"tree","path":"spec","sha":tree}]}),
        json!({"truncated":false,"tree":[{"type":"blob","mode":"100644","path":"catalog.json","sha":hash}]}),
        json!({"encoding":"base64","content":base64::engine::general_purpose::STANDARD.encode(raw)}),
    ])
}

fn current_catalog() -> Value {
    let mut doc = catalog();
    doc["schema"] = json!(2);
    doc["requirements"][0] = json!({"id":ID,"title":"Read selected run","behavior":"Read the job result",
        "acceptance":["Read the run","Read the selected attempt"],"requires":[]});
    doc
}

#[test]
fn release_query_selects_one_endpoint_and_keeps_blob_failures() {
    let dir = tempfile::tempdir().unwrap();
    let doc = current_catalog();
    let mut catalogs = release_catalogs(dir.path(), &doc);
    let gh = release_snapshot(&doc, metadata());
    let one = query(&mut catalogs, &gh, "pr", Some(TAG)).unwrap();
    assert_eq!(one["changes"], doc["deliveries"]);
    assert_eq!(gh.calls.borrow()[0], [format!("repos/{REPO}/releases/tags/{TAG}")]);
    assert!(gh.replies.borrow().is_empty());
    let gh = Mock::new(vec![]);
    gh.replies.borrow_mut().extend([Ok(vec![]), Ok(vec![])]);
    let history = query(&mut catalogs, &gh, ID, None).unwrap();
    assert_eq!(history["declarations"], doc["deliveries"]);
    assert_eq!(history["versions"], json!([{
        "repository":REPO,"tag":TAG,"changes":[],"publication":"unknown",
        "declarations":doc["deliveries"]
    }]));
    assert_eq!(gh.calls.borrow()[0][0], "--paginate");
    assert_eq!(query(&mut catalogs, &gh, "pr/missing", None).unwrap_err(),
        "unknown requirement in available catalogs: pr/missing");
    assert!(contains_feature(&json!({"requirements":[],"deliveries":doc["deliveries"]}), ID));
    for (blob, reason) in [
        (json!({}), format!("{REPO}: invalid catalog blob encoding")),
        (json!({"encoding":"base64"}), "invalid catalog blob contents".to_owned()),
        (json!({"encoding":"base64","content":"e30="}), format!("{REPO}: catalog blob identity mismatch")),
    ] {
        let gh = release_snapshot(&doc, metadata());
        *gh.replies.borrow_mut().back_mut().unwrap() = Ok(blob.to_string().into_bytes());
        assert_eq!(query(&mut catalogs, &gh, "pr", Some(TAG)).unwrap_err(), reason);
    }
}

#[test]
fn adoption_reads_pinned_condition_and_local_receipts_in_both_directions() {
    let dir = tempfile::tempdir().unwrap();
    let doc = current_catalog();
    let mut catalogs = release_catalogs(dir.path(), &doc);
    let condition = &doc["requirements"][0]["acceptance"][1];
    let label = crate::concepts::label(condition);
    let mut opts = Adoption {
        criterion: format!("{ID}@{COMMIT}:criterion:{label}"),
        tag: TAG.into(),
        asset: "tool".into(),
        received: dir.path().join("tool"),
        report: dir.path().join("report"),
        host_commit: "c".repeat(40),
        operation: None,
        reverse: false,
    };
    let bytes = b"received binary";
    let digest = crate::trace::sha(bytes);
    let receipt = json!({"request":{"candidate":{"commit":opts.host_commit}},
        "runner":{"path":"bin/runner","version":"0.1.22","sha256":digest}});
    let mut meta = metadata();
    let asset = json!({"name":"tool","digest":format!("sha256:{digest}")});
    meta["assets"] = json!([{"name":"other"},asset]);
    let mut check = |options: &Adoption, metadata: &Value| {
        let gh = release_snapshot(&doc, metadata.clone());
        let result = adoption(&mut catalogs, options, &gh).unwrap();
        assert!(gh.replies.borrow().is_empty());
        result
    };
    std::fs::write(&opts.received, bytes).unwrap();
    let missing = check(&opts, &meta);
    assert_eq!(missing["state"], "unknown");
    assert!(missing["reason"].as_str().unwrap().contains(opts.report.to_str().unwrap()));
    std::fs::write(&opts.report, receipt.to_string()).unwrap();
    let forward = check(&opts, &meta);
    assert_eq!(forward["state"], "adopted");
    assert_eq!(forward["condition"], *condition);
    assert_eq!(forward["report_sha256"], crate::trace::sha(receipt.to_string().as_bytes()));
    assert_eq!(forward["path"], json!([opts.criterion,COMMIT,TAG,"tool",digest,opts.host_commit,"bin/runner"]));
    opts.reverse = true;
    assert_eq!(check(&opts, &meta)["path"],
        json!(["bin/runner",opts.host_commit,digest,"tool",TAG,COMMIT,opts.criterion]));
    std::fs::write(&opts.received, b"changed").unwrap();
    let changed = check(&opts, &meta);
    assert_eq!(changed["reason"], "received asset digest");
    assert!(changed.get("path").is_none());
    meta["assets"] = json!([asset,asset]);
    assert_eq!(check(&opts, &meta)["reason"], "missing or ambiguous asset");
    opts.criterion = format!("{ID}@{}:criterion:{label}", opts.host_commit);
    assert_eq!(check(&opts, &meta)["reason"], "condition or tag commit");
}

fn graphql(values: Value) -> Value {
    json!({"data":{"repository":values}})
}

fn oid(raw: &str) -> String {
    let bytes = format!("blob {}\0{}", raw.len(), raw);
    Sha1::digest(bytes.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn unknown_draft_and_denied_release_do_not_read_git_objects() {
    let mut draft = metadata();
    draft["draft"] = json!(true);
    let gh = Mock::new(vec![draft]);
    gh.replies.borrow_mut().extend([
        Err("gh: missing (HTTP 404)".into()),
        Err("gh: denied (HTTP 403)".into()),
    ]);
    for status in ["draft", "unknown"] {
        let got = release(&gh, &NoDefinitions, REPO, &catalog(), TAG).unwrap();
        assert_eq!(got["publication"], status);
        assert_eq!(got["declarations"], catalog()["deliveries"]);
        assert_eq!(got["changes"], json!([]));
    }
    assert!(
        release(&gh, &NoDefinitions, REPO, &catalog(), TAG)
            .unwrap_err()
            .contains("403")
    );
    assert_eq!(gh.calls.borrow().len(), 3);
    assert!(
        gh.calls
            .borrow()
            .iter()
            .all(|c| c == &[format!("repos/{REPO}/releases/tags/{TAG}")])
    );
}

#[test]
fn direct_release_peels_annotated_tag_and_reads_bound_catalog() {
    use base64::Engine;
    let doc = catalog();
    let text = doc.to_string();
    let hash = oid(&text);
    let ann = "a".repeat(40);
    let tree = "b".repeat(40);
    let gh = Mock::new(vec![
        metadata(),
        json!({"ref":format!("refs/tags/{TAG}"),"object":{"type":"tag","sha":ann}}),
        json!({"sha":ann,"object":{"type":"commit","sha":COMMIT}}),
        json!({"truncated":false,"tree":[{"type":"tree","path":"spec","sha":tree}]}),
        json!({"truncated":false,"tree":[{"type":"blob","mode":"100644","path":"catalog.json","sha":hash}]}),
        json!({"encoding":"base64","content":base64::engine::general_purpose::STANDARD.encode(text)}),
    ]);
    let report = release(&gh, &NoDefinitions, REPO, &doc, TAG).unwrap();
    assert_eq!(report["commit"], COMMIT);
    assert_eq!(report["changes"], doc["deliveries"]);
    assert_eq!(report["publication"], "stable");
    assert_eq!(
        gh.calls.borrow()[3],
        [format!("repos/{REPO}/git/trees/{COMMIT}")]
    );
    assert_eq!(
        gh.calls.borrow()[5],
        [format!("repos/{REPO}/git/blobs/{hash}")]
    );
}

#[test]
fn explicit_preview_keeps_the_slot_of_the_inherited_requirement() {
    let mut doc = catalog();
    let stable = doc["deliveries"][0].clone();
    let mut other = stable.clone();
    other["requirement"] = json!("pr/other");
    let mut exact = stable.clone();
    exact["tag"] = json!("v0.1.22-alpha.1");
    exact["state"] = json!("planned");
    let mut new = exact.clone();
    new["requirement"] = json!("pr/new");
    doc["deliveries"] = json!([stable, other, new, exact]);
    assert_eq!(
        declarations(&doc, "v0.1.22-alpha.1"),
        [&exact, &other, &new]
    );
    assert_eq!(declarations(&doc, TAG), [&stable, &other]);
}

#[test]
fn release_source_must_match_a_pinned_commit() {
    let doc = catalog();
    let mut meta = metadata();
    let inspect =
        |meta: &Value| evaluate(REPO, &doc, TAG, Some(meta), Some(COMMIT), &Snapshot::Absent);
    meta["target_commitish"] = json!("dev");
    assert_eq!(inspect(&meta).unwrap()["coverage"], "unknown");
    meta["target_commitish"] = json!(COMMIT);
    assert_eq!(inspect(&meta).unwrap()["publication"], "stable");
    meta["target_commitish"] = json!("f".repeat(40));
    assert!(
        inspect(&meta)
            .unwrap_err()
            .contains("unbound public Release")
    );
}

#[test]
fn historical_and_preview_require_their_own_evidence() {
    let mut doc = catalog();
    doc["deliveries"][0]["state"] = json!("historical");
    doc["deliveries"][0]["source_commit"] = json!(COMMIT);
    let got = evaluate(
        REPO,
        &doc,
        TAG,
        Some(&metadata()),
        Some(COMMIT),
        &Snapshot::Absent,
    )
    .unwrap();
    assert_eq!(got["coverage"], "historical-records");
    assert_eq!(got["changes"], doc["deliveries"]);
    doc["deliveries"][0]["source_commit"] = json!("f".repeat(40));
    assert!(
        evaluate(
            REPO,
            &doc,
            TAG,
            Some(&metadata()),
            Some(COMMIT),
            &Snapshot::Absent
        )
        .unwrap_err()
        .contains("historical commit")
    );
    let mut doc = catalog();
    let preview = "v0.1.22-alpha.1";
    let mut plan = doc["deliveries"][0].clone();
    plan["tag"] = json!(preview);
    plan["state"] = json!("planned");
    doc["deliveries"].as_array_mut().unwrap().push(plan.clone());
    let mut meta = metadata();
    meta["prerelease"] = json!(true);
    meta["tag_name"] = json!(preview);
    meta["html_url"] = json!(format!("https://github.com/{REPO}/releases/tag/{preview}"));
    let snap = Snapshot::Catalog(Arc::new(doc.clone()));
    let report = evaluate(REPO, &doc, preview, Some(&meta), Some(COMMIT), &snap).unwrap();
    assert_eq!(report["changes"], json!([]));
    assert_eq!(report["plans"], json!([plan]));
    meta["prerelease"] = json!(false);
    assert!(evaluate(REPO, &doc, preview, Some(&meta), Some(COMMIT), &snap).is_err());
}

#[test]
fn shared_tags_read_one_commit_and_one_blob_and_invalid_catalogs_remain_per_tag() {
    let preview = "v0.1.22-alpha.1";
    let mut preview_meta = metadata();
    preview_meta["prerelease"] = json!(true);
    preview_meta["tag_name"] = json!(preview);
    preview_meta["html_url"] = json!(format!("https://github.com/{REPO}/releases/tag/{preview}"));
    let newer = "v0.1.23";
    let mut new_meta = metadata();
    new_meta["tag_name"] = json!(newer);
    new_meta["html_url"] = json!(format!("https://github.com/{REPO}/releases/tag/{newer}"));
    new_meta["target_commitish"] = json!("f".repeat(40));
    let new_commit = "f".repeat(40);
    let raw = "{}";
    let hash = oid(raw);
    let mut new = catalog();
    new["deliveries"][0]["tag"] = json!(newer);
    let new_raw = new.to_string();
    let new_hash = oid(&new_raw);
    let gh = Mock::new(vec![]);
    let listing = [metadata(), preview_meta, new_meta]
        .map(|x| x.to_string())
        .join("\n");
    gh.replies.borrow_mut().push_back(Ok(listing.into_bytes()));
    let commit = |oid: &str| json!({"__typename":"Commit","oid":oid});
    let tree = |oid: &str| json!({"__typename":"Tree","entries":[{"name":"catalog.json","mode":0o100644,"oid":oid}]});
    let blob = |oid: &str, text: &str| json!({"__typename":"Blob","oid":oid,"isTruncated":false,"text":text});
    let blobs = if hash < new_hash {
        [blob(&hash, raw), blob(&new_hash, &new_raw)]
    } else {
        [blob(&new_hash, &new_raw), blob(&hash, raw)]
    };
    for obj in [
        json!({"q0":commit(COMMIT),"q1":commit(COMMIT),"q2":commit(&new_commit)}),
        json!({"q0":tree(&hash),"q1":tree(&new_hash)}),
        json!({"q0":blobs[0],"q1":blobs[1]}),
    ] {
        gh.replies
            .borrow_mut()
            .push_back(Ok(graphql(obj).to_string().into_bytes()));
    }
    let report = versions(&gh, &NoDefinitions, REPO, &catalog(), ID).unwrap();
    assert_eq!(report["versions"].as_array().unwrap().len(), 1);
    assert_eq!(report["versions"][0]["tag"], newer);
    assert_eq!(report["unverified_releases"].as_array().unwrap().len(), 2);
    assert_eq!(report["unverified_releases"][0]["changes"], json!([]));
    assert!(report["unverified_releases"][0].get("plans").is_none());
    assert!(report["versions"][0].get("declarations").is_none());
    assert_eq!(report["releases_without_catalog"], 0);
    let calls = gh.calls.borrow();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0][0], "--paginate");
    assert_eq!(calls[1][2].matches("refs/tags/").count(), 3);
    assert_eq!(calls[2][2].matches(":spec").count(), 2);
    assert_eq!(calls[3][2].matches(&hash).count(), 1);
}

#[test]
fn missing_catalogs_count_distinct_published_commits() {
    for (second, expected) in [(COMMIT.to_owned(), 1), ("f".repeat(40), 2)] {
        let mut newer = metadata();
        newer["tag_name"] = json!("v0.1.23");
        newer["html_url"] = json!(format!("https://github.com/{REPO}/releases/tag/v0.1.23"));
        newer["target_commitish"] = json!(second);
        let trees = if expected == 1 {
            json!({"q0":null})
        } else {
            json!({"q0":null,"q1":{"__typename":"Tree","entries":[]}})
        };
        let gh = Mock::new(vec![
            graphql(json!({"q0":{"__typename":"Commit","oid":COMMIT},
                           "q1":{"__typename":"Commit","oid":second}})),
            graphql(trees),
        ]);
        gh.replies
            .borrow_mut()
            .push_front(Ok(format!("{}\n{newer}", metadata()).into_bytes()));
        let result = versions(&gh, &NoDefinitions, REPO, &catalog(), ID).unwrap();
        assert_eq!(result["releases_without_catalog"], expected);
        let calls = gh.calls.borrow();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2][2].matches(":spec").count(), expected);
    }
}

#[test]
fn failed_or_inconsistent_objects_are_not_missing_catalogs() {
    let run = |objects: Vec<Value>, reason: &str| {
        let gh = Mock::new(objects);
        gh.replies
            .borrow_mut()
            .push_front(Ok(metadata().to_string().into_bytes()));
        let error = versions(&gh, &NoDefinitions, REPO, &catalog(), ID).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(gh.replies.borrow().is_empty());
    };
    let commit = graphql(json!({"q0":{"__typename":"Commit","oid":COMMIT}}));
    let tree = |entries: Value| graphql(json!({"q0":{"__typename":"Tree","entries":entries}}));
    let entry = json!({"name":"catalog.json","oid":oid("{}"),"mode":0o100644});
    run(vec![commit.clone(), graphql(json!({}))], "missing q0");
    run(
        vec![graphql(json!({"q0":{"__typename":"Tree","oid":COMMIT}}))],
        "does not resolve to a commit",
    );
    run(
        vec![commit.clone(), tree(json!([entry, entry]))],
        "duplicate catalog entry",
    );
    run(
        vec![
            commit,
            tree(json!([entry])),
            graphql(json!({"q0":{"__typename":"Blob","oid":COMMIT}})),
        ],
        "missing catalog blob",
    );
}

#[test]
fn partial_listing_and_graphql_errors_are_reported() {
    let gh = Mock::new(vec![]);
    gh.replies
        .borrow_mut()
        .push_back(Err("page 2: HTTP 503".into()));
    assert!(
        versions(&gh, &NoDefinitions, REPO, &catalog(), ID)
            .unwrap_err()
            .contains("503")
    );
    gh.replies
        .borrow_mut()
        .push_back(Ok(metadata().to_string().into_bytes()));
    gh.replies.borrow_mut().push_back(Ok(
        json!({"errors":[{"message":"denied"}],"data":{"repository":{"q0":null}}})
            .to_string()
            .into_bytes(),
    ));
    assert!(
        versions(&gh, &NoDefinitions, REPO, &catalog(), ID)
            .unwrap_err()
            .contains("denied")
    );
}

#[test]
fn incomplete_trees_wrong_tag_refs_and_mutated_blobs_are_errors() {
    let gh = Mock::new(vec![json!({"truncated":true,"tree":[]})]);
    assert!(
        github::catalog_at(&gh, &NoDefinitions, REPO, COMMIT)
            .unwrap_err()
            .contains("incomplete")
    );
    let gh = Mock::new(vec![json!({"ref":"refs/tags/v0.1.21"})]);
    assert!(
        github::tag_commit(&gh, REPO, TAG, TAG)
            .unwrap_err()
            .contains("expected refs/tags/")
    );
    let gh = Mock::new(vec![
        json!({"truncated":false,"tree":[{"type":"tree","path":"spec","sha":COMMIT}]}),
        json!({"truncated":false,"tree":[{"type":"blob","mode":"100644","path":"catalog.json","sha":COMMIT}]}),
        json!({"encoding":"base64","content":"e30="}),
    ]);
    assert!(
        github::catalog_at(&gh, &NoDefinitions, REPO, COMMIT)
            .unwrap_err()
            .contains("identity mismatch")
    );
}
