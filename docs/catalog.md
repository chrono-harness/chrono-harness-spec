<a id="spec-协议-v2"></a>
# SPEC protocol v2

[简体中文](catalog.zh-CN.md) · [Command guide](../README.md) · [Release records](versions.md)

A product owns each `product/capability` ID. For example, chrono-pr owns `pr/run-watch`. Edit the product’s `spec/catalog.json` in the implementation PR. From the entry repository, browse products, requirements, dependencies and delivered changes.

```sh
mise exec -- chrono-spec list
mise exec -- chrono-spec list pr
mise exec -- chrono-spec show pr/run-watch --format text
mise exec -- chrono-spec needs main/spec-tracking
mise exec -- chrono-spec impact host-release/version-policy
mise exec -- chrono-spec release pr v0.1.22
mise exec -- chrono-spec versions pr/run-watch
```

<a id="查一条带版本的路径"></a>
## Follow a versioned path

Run `chrono-spec graph ci/collect-original-reports` in the entry checkout. Omit the starting node to enumerate the snapshot. Use `--reverse` for reverse lookup and repeat `--relation` to combine relations. Follow `predecessors` to the start and inspect the original direction, relation and source in `edges`. Traversal establishes reachability. Cross-references can be mutual and evidence still needs verification. Inspect `gaps` even after exit 0.

When the index registers external hosts, `check` uses graph registrations to validate the entry commit and all listed hosts. Stale bindings, missing criteria or unreadable registrations cause exit 2. On success, `binding_hosts` counts hosts checked. With `--candidate`, the tool substitutes catalogs and validates dependencies only. Uncommitted host files remain unchecked.

A requirement identity is its capability ID plus `@revision`. Product revisions come from the pinned index. The entry’s local catalog uses a digest of parsed JSON. Criteria and evidence add a type and text digest. These digests distinguish content and provide no authentication. Locations retain the original array position. Specify old and new endpoints explicitly for migrations or splits across revisions. Positions cannot identify them.

### Resolve a host

Once the entry commits `.chrono-harness/criterion-bindings.json`, try `chrono-spec graph cost.measure --reverse` or `chrono-spec graph README.md`. The tool reads registrations and requirements from pinned Git trees. The installed `chrono-instructions rules --host-root . --trace --embedded` checks rule selection and managed guide digests against the commit. Actual agent use requires a receipt. Inspect `gaps` for unsupported tools, conflicts or unreadable sources. Use the full identity shown for ambiguous names.

In the optional `hosts` object in `sources.json`, register the full repository name and actual rule language (`en` or `zh-CN`). Pin the repository in `repositories`. Online queries retrieve the pinned catalog over HTTPS and fetch just the registered commit at depth one into a temporary bare repository without a checkout. Offline queries use Git objects under `--checkouts`. Only rule inputs, the guide and confirmed aliases are reconstructed in a temporary directory. Short names favor the entry repository. Qualify another repository as in `graph diagnostics::README.md`. Multiple matches within one scope return candidates.

The entry and external hosts share `chrono-instructions` by default. If pinned hosts need another version, the entry pins and installs it on PATH as `chrono-provider-instructions` and adds `"provider_instructions": "chrono-provider-instructions"` at the index root. This choice applies only to external hosts, online and offline. External repositories cannot choose a command. The index rejects other values, paths, extra arguments and `null`. If the selected reader is missing, fails or produces invalid output, `graph` records a gap and host validation in `check` exits 2 without fallback. Both readers check embedded rules, selection and committed guide digests in the registered language.

A matching guide gives the host an `adopts` edge to each selected rule. Reverse lookup by `product::rule` works even without a criterion. The edge proves guide adoption only. For bound files, `registration` returns the pinned FILEMAP row with owner, cost, direct test edges and registered proof roots. An `unmeasured` cost is unknown. Check operation receipts for execution.

### Add explicit relationships

Repeat `--fragment FILE` to add declarations. A fragment contains `schema` equal to `chrono-concepts/v1`, full `repository`, full `commit` and arrays `nodes` and `edges`. Each node has `kind`, `stage`, `instance`, `key` and `source`. Reference it as `product@commit:kind:stage:instance:key`. Stage and instance exclude colons. Kinds are intent, document, source, rule, test, proof, input, operation, artifact, claim, decision, release and host.

Each edge uses full pinned identities in `from` and `to`. At least one endpoint must be an extension node at the fragment’s repository and commit. Use `source` for the original locator and `relation` for references, implements, checks, produces, consumes, waits, supports, refutes, supersedes, adopts or decides. The catalog supplies requires and acceptance. Only requires defines transitive prerequisites. Caller fragments grant no authority and launch no operations.

<a id="哪些结果经过证明"></a>
## Understand proof coverage

Production and Verus both use [catalog_policy.rs](../src/catalog_policy.rs). For a finite directed graph, node count and each adjacency list’s length bound `reach`. Before success, `parents_valid` requires depth zero at the start and a real incoming edge from a strictly shallower predecessor at each other reached node. Every predecessor chain returns to the start. Under `closed_set`, every edge out of a reached node stays inside that set, so no path from the start can escape. Together these determine the reachable set. Reverse lookup reverses the same edges.

For deletion, renaming or registration changes, the host supplies explicit relationships and seeds at both ends. Compute reachability separately and take the union by pinned identity. A missing side prevents ruling out impact. Host judges own registration, seeds and operation selection. For waits, `valid_order` checks prerequisite positions for executable operations. `valid_cycle` checks a nonempty closed path. The native builder reports invalid witnesses.

Evaluate a fixed evidence policy in prerequisite order. `path_ready` accepts only nonempty paths with every item true. Reuse a row only when the original set and every path’s premise truth vector match. Under those conditions `same_premises` preserves completeness and independent alternatives. Otherwise recompute. Uncorrected counterevidence need no longer be readable for `observation`.

For rules, `scope_authorized` checks target, purpose, host, rule digest, direct support and current reuse eligibility. Table construction rejects duplicate tuples and out-of-range values. `can_stop` requires a count matching the product of domain sizes and the same nonzero preference in every scenario. `affordable` requires comparable windows for one workload, a positive balance and positive cost within that balance. `trace_order` constrains production, job and collection attempts. `trace_registered` requires exactly one registration and no gap for that criterion.

Compare Cargo and `verify.catalog` dependency lists, actual sources and SHA-256 digests. Missing compiler inputs, different versions or failed proofs prevent transferring a result to this build. Files, hash libraries, the network, storage, GitHub, index and JSON conversion, host completeness, native policy assembly, scenario coverage and the toolchain remain external assumptions. Use receipts for reads and use. For partial recalculation, reassess originals at the new time before testing each prerequisite path for reuse. Reevaluate on policy changes.

<a id="哪些操作现在可以执行"></a>
## Determine which operations can run

In the changed repository run `chrono-spec plan --base BASE --candidate HEAD` with two full commit IDs. Inspect selected tests, affected consumers and predecessors in `selection.witnesses.impact`. After execution run `chrono-spec plan --report FILE` on the original report. The query obtains platform configuration and product catalog from the fixed candidate and calls the FILEMAP and routes judges to compare selected tests, retirement obligations, the plan and observed order.

For a standalone `chrono-check-report/v1`, the tool checks the request, commits and configuration in `request`. It reads the original plan, tools, changed paths, selected tests, retirements and execution order from `response.evidence`. Collection reports also include the full Git change record. A `matched` comparison establishes agreement. Read `execution_status` for the actual verdict.

For explicit plans repeat `--fragment` in `chrono-spec plan --fragment plan.json`. The producer must list all operations and pending artifacts, identifying the artifact and original location in each `waits` source. Both endpoints must be pinned operations. Draw the edge from consumer to producer. All stages participate. Connect existing tools with `consumes`. Cross-references and reverse lookups have no ordering effect.

| Exit | What to do |
| --- | --- |
| 0 | Use the complete operation order. |
| 1 | Continue only operations in `order`. Follow each unmet prerequisite in `blocked` to a closed path in `cycles`. Inspect all edges in `waits`. If two builds need each other’s interfaces, move the interfaces to an independent library and let both wait on it. |
| 2 | Correct missing inputs or invalid endpoint types. The plan producer remains responsible for completeness. |

<a id="从条件查到报告和操作"></a>
## Trace a criterion to a run

With Actions read access to the target repository, run this in an entry checkout with pinned sources.

```sh
chrono-spec trace --repository "$REPO" --run "$RUN" --collection-attempt "$ATTEMPT"
```

Narrow the query with `--unit`, `--job-id`, `--failure-id` or `--input`. Use `--candidate` to verify the commit. By default `chrono-ci trace-run-v1` reads the originals. Start with `trace.status` and `diagnostics`, then check `collection`, `judgment` and each unit’s `admission`. Missing files cannot establish success. Input may identify a unit request digest, input identity or operation stdin digest. A unit ID supplies context only. Process declarations, writes and reads are reported separately.

Use a full ID from `catalog.entries` with `--criterion`. Each entry shows its implementation, consumers and observation. The owner registers a contract in the source binding’s `trace` field. `report-bytes/v1` requires an independently obtained production original and collected copy. `attempts/v1` checks production, latest job and collection attempts. `process/v1` points only to receipts with terminal process results. Limit `observed` to the listed facts. Unknown contracts, registration gaps and missing originals cannot support a positive claim. See `catalog.gaps` and `unbound` for unreadable sources.

If a workflow uploads a standalone report, inspect the upload job, report digest and request identity in `standalone`. Read matched operations and processes in `operations` and the verdict in `judgment`. Without a collection and copy you cannot verify reuse across attempts or byte agreement. For example, Runner run 49022349058 attempt 1 with `--failure-id runner.verify` shows a failed process. A unique failure before process launch can also yield `trace.status=resolved`, with the original in `judgment.failure` and empty operations. An input filter still needs a matching operation input. When the aggregate is missing, use diagnostics and available operations without inferring the overall verdict.

### Compare two archives offline

Independently verify the repositories, runs and archive digests. Keep extracted files unchanged during comparison.

```sh
chrono-spec trace --criterion "$ID" --repository "$REPO" --candidate "$SHA" --run "$RUN" --collection-attempt "$ATTEMPT" --unit "$UNIT" --collection "$COLLECTION" --original "$UNIT_DIR/check.json"
```

The tool reads `gather.json`, `manifest.json`, `check.json` and the specified copy from the collection root, locates the original by production attempt and unit, compares manifest digests and report bytes and returns operations, exit status, input identity and reverse consumers. Pass `effective_inputs.identity` to `--input` to trace the same input. A mismatched criterion ID exits 2. JSON output exits 0. Inspect `trace.state` for the result.

- `equal` covers only the requested report bytes.
- `conflict` retains digests and the first difference.
- `unverified` explains incorrect bindings or missing evidence.

Supply `ATTEMPT` from the trusted collection identity. `from_earlier_attempt` means the package used an older report. `reused` compares original production with the latest recorded job attempt and stays unknown without `latest_job_attempt`. To attribute a particular input to an operation, inspect that operation’s input receipt.

<a id="判断一项结论能否复用"></a>
## Decide whether a claim is reusable

The receiver limits scope through an independently maintained policy. This `policy.json` asks whether the specified report revision supports reuse. Producer names represent identities the receiver already authenticated.

```json
{
  "hash": {"object":"unit","revision":"r1","purpose":"reuse","sources":["ci"],"any":[]},
  "use": {"object":"unit","revision":"r1","purpose":"reuse","sources":[],"any":[["hash"]]}
}
```

A receiver can register `origins` on a claim and run `chrono-spec assess --policy policy.json --claim use --purpose reuse`. Time defaults to system Unix seconds. Set `--at` for a fixed time or `--since` to compare the same records at an earlier time. For original-backed claims, use the full criterion ID as object, the run candidate or adopter commit as revision and authorized trace or adoption sources in sources.

Each unique origin ID maps to source, issued, expires and request. Validity includes issued and excludes expires. Use long option names as JSON keys with underscores in place of hyphens. Trace requires criterion, repository, candidate, run, collection_attempt and unit. Adoption requires criterion, tag, asset, received, host_commit and report plus the authenticated report’s report_sha256 outside request. Resolve paths from the execution directory. Inspect `originals` for source answers, `claims` for paths, gaps and counterevidence, and `changed` for affected claims. Contracts cover only declared run facts. They cannot establish that every input was read or every requirement met.

Pass independently authenticated records in `--records` using nonreusable IDs. These records cannot impersonate trace or adoption. Save the following as `records.json` using synthetic Unix seconds.

```json
{
  "r1": {"claim":"hash","object":"unit","revision":"r1","purpose":"reuse","source":"ci","locator":"job-1/check.json","kind":"supports","issued":90,"expires":110,"readable":true}
}
```

Run `chrono-spec assess --policy policy.json --records records.json --at 100` and inspect `claims.use`. Add `--withdraw r1` to remove the sole support and change supported to unknown. Repeat the flag for more records. Retain every counterexample identity, including unreadable originals. The command does not verify signatures, establish completeness or dereference locators. Exit 0 means evaluation succeeded. Check the specific claim’s `reusable` value.

Direct evidence or any complete branch in `any` can support a claim. Every premise within a branch must hold. Accepted `refutes` records still block reuse after becoming unreadable. A valid later `corrects` from the same source must name the original rebuttal in `target` and match its scope. Correction alone supplies no positive support. Withdrawal reevaluates observation eligibility before reusing derivations with unchanged premises. `evaluated` lists claims actually evaluated and `changed` includes changes to reasons.

<a id="何时停止补证"></a>
## Decide when to stop investigating

An explicit outcome table reports `scope_source=caller-table`. For host-authorized scope use rules and check for `scope_source=receiver-grant`. Both require the same workload, comparable windows and a positive balance.

Run `chrono-spec decide --case case.json --window window.json --policy policy.json --records records.json`. The host sets a goal, resolution, hard prerequisites, risk limits and ordered rules. Here the schedule changes only when both upstreams are late.

```json
{
  "goal":"finish","owner":"host","scope":"domain","workload":"pair","resolution":"one build",
  "risk_limit":3,"risk":{"ship":2,"defer":0},"actions":{"ship":["verified"],"defer":[]},
  "rules":[{"when":{"lateA":true,"lateB":true},"prefer":["defer"]},{"when":{},"prefer":["ship","defer"]}]
}
```

For domain, the receiver requires object equal to goal, purpose define-scope, and only owner in sources. Set revision to the SHA-256 of compact case JSON with key order preserved. The receiver needs independently authenticated direct support. The digest fixes bytes. The owner ensures coverage. The first matching rule wins. Supported claims are true and rebutted claims false. Only Boolean unknowns referenced by rules expand. Conflict, uncovered assignments, over 65536 combinations or no comparable budget produce hold. Exclude actions that exceed risk or lack hard prerequisites.

Use a `chrono-judge-cost window-v1` receipt with matching workload for window.json. Evidence costs need sources and positive milliseconds. Inspect joint for the minimal fact set changing the decision from the all-false baseline, witness for a distinguishing observation and opportunity for expenditure and balance. Stop only if every joint scenario permits the same preference. Reevaluate on changes listed in reopen_on.

For an existing complete table, supply explicit outcomes to the same command. Two reads may add three seconds each. Their combined delay can exceed the five seconds remaining for execution.

```json
{
  "goal":"Meet the deadline","owner":"host","workload":"pair","closed":true,
  "domains":{"a":["0","3"],"b":["0","3"]},
  "actions":{"continue":["use"],"defer":[]},
  "cost_ms":{"a":2,"b":1},
  "outcomes":[
    {"facts":{"a":"0","b":"0"},"prefer":["continue","defer"]},
    {"facts":{"a":"3","b":"0"},"prefer":["continue","defer"]},
    {"facts":{"a":"0","b":"3"},"prefer":["continue","defer"]},
    {"facts":{"a":"3","b":"3"},"prefer":["defer"]}
  ]
}
```

A window of `{"workload":"pair","status":"comparable","remaining_ms":5}` gives a separate five milliseconds to gather evidence. With use established, the result is acquire and the distinguishing fact is b. An incomparable or empty window yields hold. With seven seconds for execution, update all four preferences to favor continue. With use established the result is stop. This ends refinement without executing the action. Reevaluate after scope, time, evidence or preferences change.

An action absent from a row’s preferences and alternatives is unavailable there. List all hard prerequisites in actions. An empty array needs no evidence. Common identifies jointly allowed actions. Witness tuples sort by variable name. Scope covers only the supplied finite table.

<a id="写一项能力"></a>
## Write a requirement

The root contains four fields. Set `schema` to integer 2 and `repository` to the full GitHub repository name. Use `requirements` for capabilities and `deliveries` for version changes. This example adapts a chrono-pr requirement.

```json
{
  "id": "pr/run-watch",
  "title": "Read the final state of a run",
  "behavior": "A maintainer provides a run ID and expected commit. The tool verifies them and returns actual job results.",
  "acceptance": [
    "For a completed run with the matching commit and all jobs successful, return passed and exit 0."
  ],
  "requires": []
}
```

| Field | Editing rule |
| --- | --- |
| `id` | Use the product short name and a lowercase hyphenated English capability name. Retain the ID across title, section, issue and target version changes. |
| `title`, `behavior` | Name the reader, conditions and observable behavior clearly. |
| `acceptance` | Give at least one observable result such as fixed input, expected output or failure status. |
| `requires` | List direct prerequisites for acceptance. Use an empty array when there are none. |
| `details`, `evidence` | Optionally include necessary interface details or HTTPS evidence. Check originals for scope and adoption claims. |

Maintain the [English catalog](../spec/catalog.json) and [Chinese translation](../spec/catalog.zh-CN.json) together. Criterion keys use the SHA-1 of the compact English acceptance JSON string, including quotes and excluding the trailing newline. Rebind changed text to the corresponding source, test and proof targets.

Use issues and PRs for plans, discussion, implementation and original acceptance evidence. Milestones express target versions. Put lasting obligations in requirements. Before retirement check real consumers and reverse dependencies and migrate affected consumers. Remove the requirement from the active catalog and record a `removed` delivery with its ID and earlier `definition_commit`. Pinned tags and commits preserve history. See [release records](versions.md).

<a id="连接不同产品"></a>
## Connect products

Only `requires` forms the directed acyclic dependency graph. Register each edge once on the consumer, pointing to its prerequisite. For example, `spec/release-queries` depends on `host-release/version-policy`. After indexing, use impact to find release queries affected by a version policy change. Use `needs judge-mixed/mixed-change-warning` for its cost evidence, workflow and product prerequisites. Mutual references among issues, evidence and versions create no dependency cycle.

Before a product PR, substitute the proposed catalog in the pinned graph. Repeat `--candidate PRODUCT FILE` for coordinated changes to find consumers of removed capabilities.

```sh
mise exec -- chrono-spec check --candidate pr ../chrono-harness-pr/spec/catalog.json
```

After merge, update the entry’s `spec/sources.json` with full landed SHAs for all related external owners in one change. The local catalog comes from that same entry checkout. Run `mise run spec-check` there to detect duplicate IDs, wrong ownership, dangling dependencies, cycles and malformed requirements.

Install the entry’s pinned chrono-spec. Online reads use curl for raw catalogs at pinned public commits and gh for GitHub releases and Git metadata. `list PRODUCT` and `show` load one product, `needs` loads prerequisites on demand, and `impact` and `check` read the full graph. Success exits 0 and input or validation failure exits 2. Reproduce the graph offline with fixed Git objects.

```sh
mise exec -- chrono-spec --checkouts /path/to/product-checkouts check
```

Use one directory per product under `/path/to/product-checkouts/<short-name>`. Release queries additionally verify the owner’s GitHub releases and tag commits.
