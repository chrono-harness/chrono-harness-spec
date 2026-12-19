<a id="从产品规格查询发行版本"></a>
# Find releases for a requirement

[简体中文](versions.zh-CN.md) · [Catalog protocol](catalog.md) · [Command guide](../README.md)

Run these commands in the entry repository. Chrono-spec reads pinned product catalogs and uses the authenticated GitHub CLI to read public releases, tags and Git objects.

```sh
mise exec -- chrono-spec release pr v0.1.22
mise exec -- chrono-spec versions pr/run-watch
```

The first query returns registered changes, the actual commit and evidence links. The second finds additions, changes, fixes and removals for one ID, separating plans from published changes. A tag marks a change point. Check subsequent revisions, retirement and consumer use before applying it to a later version. Supply a full `vMAJOR.MINOR.PATCH` tag with optional SemVer prerelease or build identifiers.

Reverse lookup pages through all public SemVer releases of the owner, resolves tag commits in batches and reads each commit’s `spec/catalog.json`. It reuses results for shared commits or catalog content. This exposes independent releases and new IDs before the next index update. The pinned catalog adds plans and historical evidence from before migration.

`releases_without_catalog` counts public source commits without a catalog. Only named historical records can establish coverage there. Invalid historical catalogs appear in `unverified_releases` with tag, source commit, original error and empty `changes`. Other versions and current declarations remain available. Querying the invalid release directly returns the original error and exits 2.

For example, the `pr/run-watch` fix shipped at v0.1.22 in `71714ad17d32301e0ca1f5cb3f59acbf5258fad2`. On macOS arm64, v0.1.21 read the original `workflow_run` as unknown and exited 2. With the same input, v0.1.22 returned passed and exited 0. The example repository also checked push and pull_request jobs on both platforms. See [release and adoption evidence](https://github.com/chrono-harness/chrono-harness-main/issues/85#issuecomment-7282234294).

<a id="维护一项变更"></a>
## Record a change

1. Update the owner’s `spec/catalog.json` and its Chinese translation. Keep the requirement ID. Once a target is known, add a row to `deliveries` using the product’s plan. Apply [host-release/version-policy](https://github.com/chrono-harness/chrono-harness-host-release/issues/149) for compatibility and version choice.
2. Include `requirement`, `tag`, `change`, `state` and `evidence`. Choose added, changed, fixed or removed for change. A planned row can have empty evidence. Once implementation and behavior checks are available, set ready in the product PR and attach verifiable HTTPS originals. Retain prior rows for reverse lookup.
3. Follow the owner’s release process. The reader verifies tag, prerelease flag and public status, resolves the Git commit and reads its catalog. Only ready rows from a published commit enter changes. A planned v1.2.0 can appear in automatic previews with the same core version. Each preview must be published and contain that ready row in its own commit.
4. Add downstream repository, commit, platform and behavior evidence to the owner issue. Delivery rows return original URLs so readers can verify scope. Preserve tags and historical evidence. Record fixes or removals at a new version under the same requirement ID.

When removing an active requirement, delete it from requirements and add `definition_commit` to its ready removed row. Use the full commit where this product previously defined the ID in its catalog. The reader verifies repository and ID there before accepting retained history. Historical removals may also supply that field. Their `source_commit` still points to the removal release. Use `check` to find lingering dependencies and `versions PRODUCT/CAPABILITY` to find retained delivery evidence.

This historical example records v0.1.22. The same catalog’s repository field identifies the target.

```json
{
  "requirement": "pr/run-watch",
  "tag": "v0.1.22",
  "change": "fixed",
  "state": "historical",
  "source_commit": "71714ad17d32301e0ca1f5cb3f59acbf5258fad2",
  "evidence": [
    "https://github.com/chrono-harness/chrono-harness-pr/issues/110#issuecomment-7260453925"
  ]
}
```

<a id="宿主实际用了哪个发行物"></a>
## Verify what the host ran

Get the full criterion ID from the tag commit’s catalog. Authenticate the host and report source. Obtain the candidate commit and original check.json from the verified host run and the original platform executable from the public release.

```sh
chrono-spec adoption --criterion "$ID" --tag "$TAG" --asset "$NAME" --received "$BINARY" --host-commit "$CANDIDATE" --report "$REPORT"
```

By default this checks Runner. Select one uniquely executed operation process with `--operation ID`. Use `--reverse` to trace from the host entry back to the requirement. The query checks the exact tag catalog, criterion commit, public asset SHA-256, received bytes, execution digest and host candidate. An adopted result establishes use only. Check execution success and individual criterion coverage separately. A mismatch lists conflicting fields. Missing originals, missing execution receipts or declarations alone leave use unknown. For rollback, repeat with the earlier tag, asset and corresponding receipts. API and input errors exit 2. Successful queries exit 0.

<a id="如何解释缺证"></a>
## Interpret gaps

| Available evidence | Result |
| --- | --- |
| Public stable or preview release with a catalog at its commit | `publication=stable` or `preview`, `coverage=tag-catalog` and changes registered at that commit |
| Public commit predates migration | Exact tag, commit and original evidence yield `historical-records`. Missing records yield `coverage=unknown`. |
| Only a draft or visible plan | Draft or unknown publication state and planned declarations |
| Release and tag conflict, wrong prerelease flag, denied API access or read error | Exit 2 with the object and cause |

Stable and preview queries each read their own release. A historical row applies only to its exact tag. Register separate originals for another old version. New versions read the tag commit’s catalog directly. A ready row needs no self-referential commit hash.
