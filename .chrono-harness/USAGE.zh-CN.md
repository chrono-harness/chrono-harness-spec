# 项目工具指南

[English](USAGE.md) · [命令指南](../README.zh-CN.md) · [安装脚本验证](verification/README.zh-CN.md) · [中文规则原文](https://github.com/chrono-harness/chrono-harness-instructions/blob/8dcd13aca90e4ec070799c7b94e22cfcf90b0835/rules.json)

## 准备 dev 开发环境

从[项目入口](https://github.com/chrono-harness/chrono-harness-main)查找组件、仓库和示例。安装从 origin 绑定仓库和默认分支。本仓选择 `cache`, `ci`, `diagnostics`, `distribution`, `harness`, `host-bootstrap`, `host-release`, `inputs`, `instructions`, `judge-ci`, `judge-cost`, `judge-filemap`, `judge-mixed`, `judge-projects`, `registration`, `judge-routes`, `judge-workflow`, `pr`, `test-git`, `worktree`, `verus`。

首次检出运行 `mise trust` 和 `mise run harness-setup`。每次普通安装会为[安装请求](installer/request.json)中的 21 个命令解析最新公开正式版。[固定配方](../.config/mise/conf.d/chrono-harness.toml)提供 Rust、Verus 配对版本和工具初始版本。Copier 的 `tool_versions` 可逐项覆盖。临时使用预览版时运行 `CHRONO_TOOL_CHANNEL=preview mise run harness-setup`，也可换成 `stable` 或精确的 `v` 标签。再次普通安装恢复保存的选择。[CI 引导脚本](ci/bootstrap.sh)为登记的 Chrono 命令和诊断工具调用同一安装器。不同时间安装时，可比较 `.chrono-harness/state/tool-selection/versions.toml` 中的实际版本。

## 验证候选

在登记的任务工作树提交候选后运行 `mise exec -- chrono-harness check`，从报告核对所选证明和测试。向 `dev` 提交 PR，必需检查为 `check`。[贡献约定](https://github.com/chrono-harness/chrono-harness-instructions/blob/dev/docs/contributing.md)

运行 `mise run harness-setup` 刷新根指南。在 `.chrono-harness/rules.json` 中用 `all` 全选并可用 `exclude` 排除个别项，用 `only` 和 `include` 指定清单，或用 `off` 关闭继承。

运行 `mise exec -- chrono-pr pr-reminders` 查询本地提醒，用 `mise exec -- chrono-pr pr-status --pr NUMBER --head-sha SHA` 查询 GitHub。

## 切换语言

在干净的检出中执行以下命令，选择英文或简体中文。生成文件和模板答案一起提交。

```sh
uvx --from copier==9.19.1 copier update --vcs-ref :current: --answers-file .chrono-harness/template-answers.yml --skip-answered --ask language
```

[模板接入、文件登记、Verus 和依赖更新](TEMPLATE.zh-CN.md)

## 工作树自动维护

在主检出运行 `mise run harness-setup` 会安装[固定版本](maintenance-worker.toml)的维护程序，每两小时检查一次[本仓登记](cleanup.json)。关联工作树连续闲置六小时后，维护程序核对使用者并先保全源码。原分支保持不变。未解除保护的目录继续保留。需要恢复时按[工作树恢复说明](https://github.com/chrono-harness/chrono-harness-worktree/blob/v0.1.36/README.md#到期工作树在哪一轮进入清理)读取回执中的原提交、暂存和工作区引用。

CI 和关联检出跳过安装。`CHRONO_WORKTREE_TIMER=off mise run harness-setup` 只跳过本次安装。停用已有服务请从主检出执行 `mise exec -- chrono-worktree host-maintenance-uninstall --host-root . --label-prefix chrono.worktree`。
