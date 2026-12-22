use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::Value;

mod catalog;
mod catalog_policy;
mod concepts;
mod decision;
mod evidence;
mod graph;
mod release_policy;
mod releases;
mod trace;

#[derive(Parser)]
#[command(
    version,
    about = "Query the fixed Chrono Harness product catalogs",
    after_help = "中文命令与排错指南 https://github.com/chrono-harness/chrono-harness-spec/blob/dev/README.zh-CN.md"
)]
struct Cli {
    /// Directory containing the entry repository's sources.json and catalog.json.
    #[arg(long, default_value = "spec")]
    spec_dir: PathBuf,
    /// Read fixed Git objects from DIR/<product> instead of downloading catalogs.
    #[arg(long)]
    checkouts: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List products or the requirements owned by one product.
    List { product: Option<String> },
    /// Read the owner's definition of a requirement.
    Show {
        id: String,
        #[arg(long, value_enum, default_value = "json")]
        format: Format,
    },
    /// List a requirement's transitive prerequisites.
    Needs { id: String },
    /// List consumers affected by a requirement.
    Impact { id: String },
    /// Trace typed relationships in a fixed snapshot and explicit host fragments.
    Graph(concepts::Options),
    /// Compare a unit report with its collected copy and locate the original operations.
    Trace(trace::Options),
    /// Bind a release condition and the received binary to a consumer execution.
    Adoption(releases::Adoption),
    /// Order executable operations and explain blocked branches.
    Plan {
        #[arg(long, required_unless_present_any=["base","report"], conflicts_with_all=["base","report"])]
        fragment: Vec<PathBuf>,
        /// Predict tests and the affected consumers of two fixed commits.
        #[arg(long, requires = "candidate", conflicts_with = "report")]
        base: Option<String>,
        #[arg(long, requires = "base")]
        candidate: Option<String>,
        /// Compare a native check report with its registration and operation plan.
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Evaluate a fixed receiver policy against separately acquired observations.
    Assess(evidence::Options),
    /// Decide whether a finite set of alternatives still needs investigation.
    Decide(decision::Options),
    /// Validate the fixed graph, optionally substituting proposed catalogs.
    Check(CheckArgs),
    /// Report deliveries at a published product tag.
    Release { product: String, tag: String },
    /// Find the releases that changed a requirement.
    Versions { requirement: String },
}

#[derive(Args)]
struct CheckArgs {
    #[arg(long, num_args = 2, value_names = ["PRODUCT", "CATALOG"], action = clap::ArgAction::Append)]
    candidate: Vec<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Text,
}

// verus-boundary 27abaf5e39fa92fae8eacd71be17f79790b7f0a906258d03418f3d4da41c5bb5 Renders an already validated catalog row as the public text format.
fn show_text(result: &Value) -> String {
    let row = &result["requirement"];
    let string = |key: &str| row[key].as_str().unwrap_or_default();
    let strings = |key: &str| {
        row[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
    };
    let mut text = format!(
        "{} ({})\n\n{}\n\nAcceptance criteria",
        string("title"),
        string("id"),
        string("behavior")
    );
    for condition in strings("acceptance") {
        text.push_str("\n- ");
        text.push_str(condition);
    }
    if let Some(details) = row["details"].as_str() {
        text.push_str("\n\n");
        text.push_str(details);
    }
    let requires = strings("requires");
    if !requires.is_empty() {
        text.push_str("\n\nPrerequisites  ");
        text.push_str(&requires.join(", "));
    }
    let evidence = strings("evidence");
    if !evidence.is_empty() {
        text.push_str("\n\nEvidence\n");
        text.push_str(&evidence.join("\n"));
    }
    text
}

// verus-boundary d5bd92c5822945dfa36ad6a9eb47251eec9c195bdf82b31d1aae4c8f4f42b00f Passes parsed CLI arguments and local host adapters to queries and serializes policy outputs.
fn execute(cli: Cli) -> Result<(String, u8), String> {
    if let Command::Plan {
        fragment,
        base,
        candidate,
        report,
    } = &cli.command
    {
        let plan = catalog_policy::select_plan(
            fragment,
            || concepts::host_plan(
                &concepts::Local(std::path::Path::new(".")),
                base.as_deref(), candidate.as_deref(), report.as_deref(),
            ),
            concepts::plan,
        )?;
        let status = catalog_policy::plan_exit(plan["status"].as_str());
        return Ok((
            serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?,
            status,
        ));
    }
    let candidates = match &cli.command {
        Command::Check(args) => args
            .candidate
            .chunks_exact(2)
            .map(|pair| (pair[0].clone(), PathBuf::from(&pair[1])))
            .collect(),
        _ => Vec::new(),
    };
    let sources = catalog::GitCatalogReader;
    let mut catalogs = catalog::Catalogs::open(
        &cli.spec_dir,
        cli.checkouts.as_deref(),
        &candidates,
        &sources,
    )?;
    let result = match cli.command {
        Command::List { product } => graph::query(&mut catalogs, "list", product.as_deref())?,
        Command::Show { id, format } => {
            let result = graph::query(&mut catalogs, "show", Some(&id))?;
            if matches!(format, Format::Text) {
                return Ok((show_text(&result), 0));
            }
            result
        }
        Command::Needs { id } => graph::query(&mut catalogs, "needs", Some(&id))?,
        Command::Impact { id } => graph::query(&mut catalogs, "impact", Some(&id))?,
        Command::Graph(options) => concepts::query(&mut catalogs, &options)?,
        Command::Trace(options) => trace::query(
            &mut catalogs,
            &options,
            &concepts::Local(std::path::Path::new(".")),
        )?,
        Command::Adoption(options) => releases::adoption(&mut catalogs, &options, &releases::GITHUB)?,
        Command::Plan { .. } => unreachable!(),
        Command::Assess(options) => evidence::query(&mut catalogs, &options)?,
        Command::Decide(options) => decision::query(&mut catalogs, &options)?,
        Command::Check(_) => {
            let mut summary = graph::query(&mut catalogs, "check", None)?;
            if catalog_policy::check_host_bindings(candidates.len(), catalogs.hosts.len()) {
                summary["binding_hosts"] =
                    serde_json::json!(concepts::check_bindings(&mut catalogs)?);
            }
            summary
        }
        Command::Release { product, tag } => {
            releases::query(&mut catalogs, &releases::GITHUB, &product, Some(&tag))?
        }
        Command::Versions { requirement } => {
            releases::query(&mut catalogs, &releases::GITHUB, &requirement, None)?
        }
    };
    serde_json::to_string_pretty(&result)
        .map(|s| (s, 0))
        .map_err(|e| e.to_string())
}

// verus-boundary 6aca0700c9ab99bd23bf1b8045bd87689599033f4327fe5b4db63286ca4e840b Parses arguments and writes the value or diagnostic and exit code selected by query_output.
fn main() -> ExitCode {
    use catalog_policy::QueryOutput;
    let (output, code) = catalog_policy::query_output(execute(Cli::parse()));
    match output {
        QueryOutput::Stdout(value) => println!("{value}"),
        QueryOutput::Stderr(cause) => eprintln!("spec: {cause}"),
    }
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use serde_json::json;

    #[test]
    fn assessment_cli_checks_originals_time_purpose_and_withdrawal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let policy_file = root.join("policy.json");
        let records_file = root.join("records.json");
        let write = |path: &std::path::Path, doc: &Value| {
            std::fs::write(path, doc.to_string()).unwrap();
        };
        write(&root.join("sources.json"), &json!({"schema":1,"repositories":{}}));
        let mut policy = json!({
            "fact":{"object":"unit","revision":"r1","purpose":"reuse","sources":["ci"],"any":[]},
            "use":{"object":"unit","revision":"r1","purpose":"reuse","sources":[],"any":[["fact"]]}
        });
        let mut records = json!({"r1":{"claim":"fact","object":"unit","revision":"r1","purpose":"reuse",
            "source":"ci","locator":"report","kind":"supports","issued":90,"expires":110,"readable":true}});
        write(&policy_file, &policy);
        write(&records_file, &records);
        let assess = |extra: &[&str]| -> Result<Value, String> {
            let mut argv = vec!["chrono-spec", "--spec-dir", root.to_str().unwrap(), "assess",
                "--policy", policy_file.to_str().unwrap(), "--records", records_file.to_str().unwrap()];
            argv.extend_from_slice(extra);
            let (value, code) = execute(Cli::try_parse_from(argv).unwrap())?;
            assert_eq!(code, 0);
            Ok(serde_json::from_str(&value).unwrap())
        };
        let current = assess(&["--claim","use","--purpose","reuse","--at","90"]).unwrap();
        assert_eq!(current["decision"]["answer"]["complete"], json!([["fact"]]));
        assert_eq!(current["decision"]["answer"]["reusable"], true);
        let expired = assess(&["--since","90","--at","110"]).unwrap();
        let withdrawn = assess(&["--withdraw","r1","--at","100"]).unwrap();
        for answer in [expired, withdrawn] {
            assert_eq!(answer["claims"]["use"]["reusable"], false);
            assert_eq!(answer["claims"]["use"]["missing"], json!([["fact"]]));
            assert_eq!(answer["changed"], json!(["fact","use"]));
        }
        assert_eq!(assess(&["--claim","use","--purpose","publish"]).unwrap_err(), "use: purpose mismatch");
        assert_eq!(assess(&["--since","101","--at","100"]).unwrap_err(), "comparison starts after evaluation");
        for source in ["trace", "adoption"] {
            records["r1"]["source"] = json!(source);
            write(&records_file, &records);
            assert_eq!(assess(&["--at","100"]).unwrap_err(), "r1: live authorities require an original");
        }
        records["r1"]["source"] = json!("ci");
        write(&records_file, &records);
        policy["fact"]["origins"] = json!({"r1":{"source":"trace"}});
        write(&policy_file, &policy);
        assert_eq!(assess(&["--at","100"]).unwrap_err(), "duplicate or empty origin r1");
        policy["fact"]["origins"] = json!({"new":{"source":"other"}});
        write(&policy_file, &policy);
        assert_eq!(assess(&["--at","100"]).unwrap_err(), "new: unsupported origin");
        policy["fact"]["origins"] = json!({"new":{"source":"adoption","issued":90,"expires":110,
            "request":{"criterion":"unit","tag":"v1.2.3","asset":"spec","received":"no-file",
                "host_commit":"r1","report":"no-report"}}});
        write(&policy_file, &policy);
        let unavailable = assess(&["--at","100","--withdraw","r1"]).unwrap();
        assert_eq!(unavailable["originals"]["new"]["reason"], "expected fixed condition");
        assert_eq!(unavailable["claims"]["use"]["reusable"], false);
        policy["fact"]["any"] = json!([[]]);
        write(&policy_file, &policy);
        assert_eq!(assess(&["--at","100"]).unwrap_err(), "empty or invalid supporting path");
    }

    #[test]
    fn decision_cli_keeps_receiver_grants_separate_from_caller_tables() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let case_file = root.join("case.json");
        let window_file = root.join("window.json");
        let policy_file = root.join("policy.json");
        let records_file = root.join("records.json");
        let write = |path: &std::path::Path, doc: &Value| {
            std::fs::write(path, doc.to_string()).unwrap();
        };
        write(&root.join("sources.json"), &json!({"schema":1,"repositories":{}}));
        let mut table = json!({"goal":"deliver","workload":"pair","owner":"host","closed":true,
            "domains":{},"actions":{"send":["grant"],"wait":[]},
            "outcomes":[{"facts":{},"prefer":["send","wait"]}]});
        let rules = json!({"goal":"deliver","owner":"host","scope":"grant","workload":"pair",
            "resolution":"one build","risk_limit":1,"risk":{"send":1,"wait":0},
            "actions":{"send":[],"wait":[]},"rules":[{"when":{},"prefer":["send","wait"]}]});
        let revision = trace::sha(rules.to_string().as_bytes());
        write(&window_file, &json!({"status":"comparable","workload":"pair","remaining_ms":1}));
        write(&policy_file, &json!({"grant":{"object":"deliver","revision":revision,
            "purpose":"define-scope","sources":["host"],"any":[]}}));
        write(&records_file, &json!({"ticket":{"claim":"grant","source":"host","object":"deliver",
            "revision":revision,"purpose":"define-scope","locator":"rules","kind":"supports",
            "issued":1,"expires":10,"readable":true}}));
        let decide = |doc: &Value, at: &str| -> Result<Value,String> {
            write(&case_file, doc);
            let (output, code) = execute(Cli::try_parse_from(["chrono-spec","--spec-dir",root.to_str().unwrap(),
                "decide","--case",case_file.to_str().unwrap(),"--window",window_file.to_str().unwrap(),
                "--policy",policy_file.to_str().unwrap(),"--records",records_file.to_str().unwrap(),"--at",at]).unwrap())?;
            assert_eq!(code, 0);
            Ok(serde_json::from_str(&output).unwrap())
        };
        assert_eq!(decide(&rules, "9").unwrap()["scope_source"], "receiver-grant");
        let expired = decide(&rules, "10").unwrap();
        assert_eq!(expired["decision"], "hold");
        assert!(expired.get("action").is_none());
        assert_eq!(decide(&table, "9").unwrap()["action"], "send");
        let fallback = decide(&table, "10").unwrap();
        assert_eq!(fallback["scope_source"], "caller-table");
        assert_eq!(fallback["action"], "wait");
        assert_eq!(fallback["blocked"]["send"], json!(["grant"]));
        table["rules"] = Value::Null;
        assert_eq!(decide(&table, "9").unwrap_err(), "invalid scope");
        table.as_object_mut().unwrap().remove("rules");
        for (prefer, error) in [
            (json!(["wait","wait"]), "duplicate entry wait"),
            (json!([" "]), "expected nonempty string"),
            (json!([3]), "expected nonempty string"),
        ] {
            table["outcomes"][0]["prefer"] = prefer;
            assert_eq!(decide(&table, "9").unwrap_err(), error);
        }
    }

    #[test]
    fn catalog_cli_projects_only_related_nodes_and_preserves_diagnostics() {
        use catalog_policy::{QueryOutput, query_output};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, doc: Value| {
            std::fs::write(root.join(name), doc.to_string()).unwrap();
        };
        let run = |args: &[&str]| {
            let mut argv = vec!["chrono-spec", "--spec-dir", root.to_str().unwrap()];
            argv.extend_from_slice(args);
            query_output(execute(Cli::try_parse_from(argv).unwrap()))
        };
        let stdout = |args: &[&str]| {
            let (QueryOutput::Stdout(value), 0) = run(args) else {
                panic!("expected successful output for {args:?}");
            };
            value
        };
        let read = |args: &[&str]| serde_json::from_str::<Value>(&stdout(args)).unwrap();
        let row = |id: &str, requires: &[&str]| json!({
            "id":id, "title":id, "behavior":"Read the catalog.",
            "acceptance":["Returns the source."], "requires":requires
        });
        let catalog = |rows: Vec<Value>| json!({
            "schema":2, "repository":catalog::MAIN, "requirements":rows, "deliveries":[]
        });
        write("sources.json", json!({"schema":1,"repositories":{}}));
        write("catalog.json", catalog(vec![
            row("main/root", &["main/leaf"]),
            row("main/unrelated", &[]),
            row("main/leaf", &[]),
        ]));
        assert_eq!(read(&["list"]), json!({"products":["main"]}));
        assert_eq!(read(&["list", "main"])["requirements"][0]["id"], "main/leaf");
        assert_eq!(read(&["show", "main/root"])["source"],
            json!({"repository":catalog::MAIN,"path":"spec/catalog.json"}));
        assert_eq!(stdout(&["show", "main/root", "--format", "text"]),
            "main/root (main/root)\n\nRead the catalog.\n\nAcceptance criteria\n- Returns the source.\n\nPrerequisites  main/leaf");
        for (command, id, related) in [
            ("needs", "main/root", "main/leaf"),
            ("impact", "main/leaf", "main/root"),
        ] {
            assert_eq!(read(&[command, id]),
                json!({"id":id,"related":[related],"edges":[["main/root","main/leaf"]]}));
        }
        assert_eq!(read(&["check"]), json!({"repositories":1,"requirements":3,"requires_edges":1}));
        let candidate = root.join("alternative.json");
        let args = ["check", "--candidate", "main", candidate.to_str().unwrap()];
        write("alternative.json", catalog(vec![row("main/only", &[])]));
        assert_eq!(read(&args)["requirements"], 1);
        write("alternative.json", catalog(vec![
            row("main/outer", &["main/a"]), row("main/a", &["main/b"]), row("main/b", &["main/a"]),
        ]));
        let (QueryOutput::Stderr(error), 2) = run(&args) else { panic!("expected cycle"); };
        assert_eq!(error, "dependency cycle: main/a -> main/b -> main/a");
        let (QueryOutput::Stderr(error), 2) = run(&["show", "main/missing"]) else {
            panic!("expected missing ID");
        };
        assert_eq!(error, format!("{}: unknown SPEC ID main/missing", catalog::MAIN));
    }

    #[test]
    fn fragment_cli_keeps_blocked_plans_on_stdout_and_rejects_invalid_owners() {
        use catalog_policy::{QueryOutput, query_output};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fragment.json");
        let rev = "1".repeat(40);
        let id = format!("ci@{rev}:operation:dev:one:read");
        let mut doc = json!({
            "schema":"chrono-concepts/v1", "repository":"chrono-harness/chrono-harness-ci",
            "commit":rev, "nodes":[{"kind":"operation","stage":"dev","instance":"one",
            "key":"read","source":"one"}], "edges":[{"from":id,"to":id,"relation":"waits","source":"self"}]
        });
        let run = |doc: &Value| {
            std::fs::write(&path, doc.to_string()).unwrap();
            let cli = Cli::try_parse_from(["chrono-spec","plan","--fragment",path.to_str().unwrap()]).unwrap();
            query_output(execute(cli))
        };
        let (QueryOutput::Stdout(blocked), 1) = run(&doc) else { panic!("expected blocked"); };
        let report: Value = serde_json::from_str(&blocked).unwrap();
        assert_eq!(report["status"], "blocked");
        assert_eq!(report["cycles"][0][0]["consumer"], id);
        doc["edges"] = json!([]);
        let (QueryOutput::Stdout(ready), 0) = run(&doc) else { panic!("expected ready"); };
        assert_eq!(serde_json::from_str::<Value>(&ready).unwrap()["order"], json!([id]));
        doc["repository"] = json!("chrono-harness/chrono-harness--invalid");
        let (QueryOutput::Stderr(error), 2) = run(&doc) else { panic!("expected rejected owner"); };
        assert_eq!(error, format!("{}: invalid owner or commit", path.display()));
    }

    #[test]
    fn plans_select_one_reader_and_preserve_input_order_and_errors() {
        use catalog_policy::select_plan;
        let empty: &[u8] = &[];
        let host = select_plan(empty, || Err::<(), _>("host report"), |_| panic!());
        assert_eq!(host, Err("host report"));
        let paths = [9, 2, 9];
        let actual = select_plan(&paths, || panic!(), |items| items.to_vec());
        assert_eq!(actual, paths);
        let bad = select_plan(&paths, || panic!(), |_| Err::<(), _>("fragment"));
        assert_eq!(bad, Err("fragment"));
    }

    #[test]
    fn only_blocked_plans_fail_and_explicit_candidates_skip_host_bindings() {
        use catalog_policy::{check_host_bindings, plan_exit};
        assert_eq!(plan_exit(Some("blocked")), 1);
        for status in [None, Some("ready"), Some("matched"), Some("BLOCKED")] {
            assert_eq!(plan_exit(status), 0);
        }
        assert!(check_host_bindings(0, 2));
        assert!(!check_host_bindings(0, 0));
        assert!(!check_host_bindings(1, 2));
        assert!(!check_host_bindings(1, 0));
    }

    #[test]
    fn supports_repeated_candidate_pairs_and_rejects_a_missing_path() {
        Cli::command().debug_assert();
        let cli = Cli::try_parse_from([
            "chrono-spec",
            "check",
            "--candidate",
            "a",
            "one",
            "--candidate",
            "b",
            "two",
        ])
        .unwrap();
        let Command::Check(args) = cli.command else {
            panic!("expected check")
        };
        assert_eq!(args.candidate, ["a", "one", "b", "two"]);
        assert!(Cli::try_parse_from(["chrono-spec", "check", "--candidate", "a"]).is_err());
    }

    #[test]
    fn text_show_includes_optional_fields_in_documented_order() {
        let result = json!({"requirement":{"id":"a/b","title":"标题","behavior":"行为","acceptance":["甲","乙"],"details":"细节","requires":["c/d"],"evidence":["https://example.org"]}});
        assert_eq!(
            show_text(&result),
            "标题 (a/b)\n\n行为\n\nAcceptance criteria\n- 甲\n- 乙\n\n细节\n\nPrerequisites  c/d\n\nEvidence\nhttps://example.org"
        );
    }
}
