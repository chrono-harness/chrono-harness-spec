# chrono-spec

Query Chrono Harness capability contracts, their dependency graph and published changes. Each product owns its catalog. The organization entry repository owns the fixed index in `spec/sources.json`. [中文](README.zh-CN.md)

Build the executable with `cargo build --release --locked`. Run it in a checkout of chrono-harness-main or pass `--spec-dir DIR` to select the directory containing its catalog and fixed index.

For an index with registered hosts, `check` also validates the committed entry and pinned hosts with `chrono-judge-registration` and `chrono-instructions`. Missing coverage or stale bindings cause exit 2. A proposed catalog supplied via `--candidate` checks catalog dependencies only.

When pinned hosts use a different rule version, the entry can install that version as `chrono-provider-instructions` on PATH and set `"provider_instructions": "chrono-provider-instructions"` at the top level of `spec/sources.json`. This is the only accepted explicit value. The entry always uses `chrono-instructions`. External hosts use it by default. A missing or failing selected reader leaves a gap and fails the binding check.

```sh
chrono-spec list
chrono-spec show pr/run-watch --format text
chrono-spec needs main/spec-tracking
chrono-spec impact host-release/version-policy
chrono-spec graph ci/collect-original-reports
chrono-spec graph spec/catalog-queries --reverse --relation requires
chrono-spec assess --policy policy.json --records records.json --at 100 --withdraw r1
chrono-spec check
chrono-spec release pr v0.1.22
chrono-spec versions pr/run-watch
```

Use `list PRODUCT` to list one product's requirements. Use `check --candidate PRODUCT FILE` to substitute a proposed catalog. Repeat the option for coordinated changes. Use `--checkouts DIR` before the command to read fixed external catalogs from Git objects in DIR/<product>. Release queries read GitHub's release and tag records through the authenticated GitHub CLI. Successful queries exit 0. Invalid input, missing evidence and external command failures exit 2 and report the cause on stderr. [Product contract](spec/catalog.json)

The graph query reports unreadable repositories in `gaps` alongside independent results. A partial result cannot establish absence. Use `check` for full validation. [Catalog format, fragments and fixed index (中文)](docs/catalog.md) · [Release records (中文)](docs/versions.md)
