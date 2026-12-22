# Project tool guide

[简体中文](USAGE.zh-CN.md) · [Command guide](../README.md) · [Setup verification](verification/README.md)

## Set up development on dev

Find components, repositories and examples in the [Chrono Harness project index](https://github.com/chrono-harness/chrono-harness-main).

Setup binds the repository and default branch from origin. Selected components: `cache`, `ci`, `diagnostics`, `distribution`, `harness`, `host-bootstrap`, `host-release`, `inputs`, `instructions`, `judge-ci`, `judge-cost`, `judge-filemap`, `judge-mixed`, `judge-projects`, `registration`, `judge-routes`, `judge-workflow`, `pr`, `test-git`, `worktree`, `verus`.

[Contribution guidelines](https://github.com/chrono-harness/chrono-harness-instructions/blob/dev/docs/contributing.md)

On first checkout, run `mise trust` and `mise run harness-setup`. Each setup resolves the latest public stable release for the 21 commands in the [installation request](installer/request.json). The [pinned recipe](../.config/mise/conf.d/chrono-harness.toml) supplies the Rust and Verus versions and the initial tool versions. Set per-command overrides in the Copier answer `tool_versions`. To change the selection for one setup, run `CHRONO_TOOL_CHANNEL=preview mise run harness-setup`. You can also use `stable` or an exact `v` tag. Run ordinary setup to restore the saved choices. [CI bootstrap](ci/bootstrap.sh) calls the same installer for the registered Chrono commands and the diagnostics publisher. Compare the versions in `.chrono-harness/state/tool-selection/versions.toml` when installations run at different times.

## Validate a candidate

Commit your candidate and run `mise exec -- chrono-harness check` in the registered task worktree. Read the report for selected proofs and tests. Submit the PR to `dev`. The required check is `check`.

Refresh the root guide with `mise run harness-setup`. In `.chrono-harness/rules.json`, select `all` with optional `exclude`, `only` with `include`, or `off` to disable inheritance.

Run `mise exec -- chrono-pr pr-reminders` to see local reminders and `mise exec -- chrono-pr pr-status --pr NUMBER --head-sha SHA` to query GitHub.

## Change language

To change language in a clean checkout, run the command below and select English or Simplified Chinese. Commit the generated files and answers together.

```sh
uvx --from copier==9.19.1 copier update --vcs-ref :current: --answers-file .chrono-harness/template-answers.yml --skip-answered --ask language
```

<a id="rust-verus"></a>
<a id="保存各工具的版本选择"></a>
<a id="添加业务文件"></a>
<a id="依赖更新"></a>

[Template setup, file registration, Verus and dependency updates](TEMPLATE.md) · [简体中文](TEMPLATE.zh-CN.md)

## Scheduled maintenance

In the primary checkout, `mise run harness-setup` installs the [pinned worker](maintenance-worker.toml) for this clone. Every two hours it checks [registered outputs](cleanup.json) and linked worktrees. After six idle hours the worker checks for active users and preserves source changes before removal. The original branch remains unchanged. Protected directories stay in place. Use the receipt’s original commit, index and working tree references to [restore saved work](https://github.com/chrono-harness/chrono-harness-worktree/blob/v0.1.36/README.md#到期工作树在哪一轮进入清理).

CI and linked checkouts skip installation. `CHRONO_WORKTREE_TIMER=off mise run harness-setup` skips installation once. To disable a previously installed worker, run `mise exec -- chrono-worktree host-maintenance-uninstall --host-root . --label-prefix chrono.worktree` from the primary checkout.
