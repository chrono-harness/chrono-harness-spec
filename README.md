# chrono-spec

[简体中文](README.zh-CN.md) · [Catalog and graph](docs/catalog.md) · [Releases and adoption](docs/versions.md) · [Contributor setup](.chrono-harness/USAGE.md) · [Product contract](spec/catalog.json)

Inspect a product’s capabilities, prerequisites, acceptance evidence and release history. Each product owns its catalog. The [entry repository](https://github.com/chrono-harness/chrono-harness-main) pins external repositories in `spec/sources.json`.

## Read your first requirement

Build with `cargo build --release --locked` and put the resulting `target/release/chrono-spec` on PATH. In the entry checkout, run the first three commands below. Choose a product, find its requirement ID, then read its text. Use `--spec-dir DIR` before the command to select a directory containing catalog.json and sources.json. The assessment example uses [sample inputs](docs/catalog.md#decide-whether-a-claim-is-reusable).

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

## Choose a command

Run `chrono-spec COMMAND --help` for arguments. JSON is the default output. Text mode labels the owner’s fields and preserves their original language.

| Command | Use |
| --- | --- |
| `list [PRODUCT]` | List products or one product’s requirements. |
| `show ID --format text` | Read the definition and acceptance criteria. |
| `needs ID` | List transitive prerequisites. |
| `impact ID` | Find affected consumers. |
| `graph [ID]` | Follow pinned relationships and inspect gaps. |
| `plan --report FILE` | Compare a report with its plan. Use --base and --candidate for prediction. |
| `trace --repository REPO --run RUN --collection-attempt N` | Find original operations and verdicts. |
| `assess --policy FILE --records FILE` | Evaluate whether evidence is reusable. |
| `decide --case FILE --window FILE --policy FILE --records FILE` | Decide whether more evidence changes the action. |
| `check` | Validate the catalog, graph and registered host bindings. |
| `release PRODUCT TAG` | Inspect a published tag. |
| `versions ID` | Find releases, plans and historical gaps. |
| `adoption` | [Match received bytes to execution](docs/versions.md#verify-what-the-host-ran). |

For graph, plan and trace queries, install peers that support `chrono-bulk-v1`. Spec sends smaller JSON messages through pipes. At 64 MiB each direction independently switches to a private file. The reader verifies the exchange identity, length and digest before using the bytes. Bulk messages are limited to 256 MiB. The CI run locator still has a 64 KiB limit. A failed command or mismatched receipt ends that query without a retry.

## Recover a failed or partial query

Successful queries exit 0. A blocked plan exits 1. Continue only the operations in `order`. Invalid input, validation errors and external command failures can exit 2. Read stderr and check the ID, exact commit and source permissions. For release queries authenticate the GitHub CLI. A graph can return independent results and `gaps` together. Repair unreadable sources before relying on absence.

Use `--checkouts DIR` before the command for local Git objects in `DIR/<product>`. Repeat `check --candidate PRODUCT FILE` to substitute proposed catalogs. Candidate checks validate dependencies only. Use plain `check` with `chrono-judge-registration` and `chrono-instructions` to validate the committed entry and pinned hosts. Stale bindings or missing coverage exit 2.

When pinned hosts use a different rule version, the entry can install that version as `chrono-provider-instructions` on PATH and set `"provider_instructions": "chrono-provider-instructions"` at the top level of `spec/sources.json`. This is the only accepted explicit value. The entry always uses `chrono-instructions`. External hosts use it by default. A missing or failing selected reader leaves a gap and fails the binding check.
