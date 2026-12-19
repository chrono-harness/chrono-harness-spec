# 从产品规格查询发行版本

[English](versions.md) · [目录协议](catalog.zh-CN.md) · [命令指南](../README.zh-CN.md)

在组织入口仓运行以下命令。chrono-spec 读取固定的产品目录，GitHub CLI 使用现有账号读取公开 Release、标签和 Git 对象。

```sh
mise exec -- chrono-spec release pr v0.1.22
mise exec -- chrono-spec versions pr/run-watch
```

第一条返回该版本登记的变化、实际提交与证据链接。第二条查找某条规格的新增、修订、修复及移除记录，分别列出计划和已经发布的变化。结果中的标签是发生变化的点，后继版本的适用范围还需核对后续修订、退役和下游使用情况。输入使用完整的 `vMAJOR.MINOR.PATCH` 标签，可附 SemVer 预发行或构建标识。

反查以产品仓在 GitHub 公开的全部 SemVer Release 为范围。命令按页读取发行清单，按批解析标签提交，再读取各提交的 `spec/catalog.json`。多个标签指向同一提交或目录内容时复用读取结果。这样产品独立发布的新版本、新需求 ID 都可以在入口仓下次更新索引前查到。入口仓固定的目录补充尚在计划中的版本与迁移前的历史凭证。`releases_without_catalog` 表示有多少个公开版本的源码提交缺少目录，这些版本的覆盖情况仅能从具名补录核实。若历史目录违反规格协议，`unverified_releases` 逐条列出受影响的公开标签、源码提交及原始错误，`changes` 为空。其他版本和当前目录中的声明仍可查询。单独查询该无效版本时返回原始错误并退出 2。

例如，`pr/run-watch` 的修复落在 v0.1.22，源码提交为 `71714ad17d32301e0ca1f5cb3f59acbf5258fad2`。原 `workflow_run` 在 macOS arm64 用 v0.1.21 读取时返回 unknown、退出 2，同输入用 v0.1.22 读取时返回 passed、退出 0。example 的两平台作业另有对 push 和 pull_request 的验收记录。[版本及采用证据](https://github.com/chrono-harness/chrono-harness-main/issues/85#issuecomment-7282234294)

## 维护一项变更

1. 在负责仓的 `spec/catalog.json` 中更新对应需求，保留其 ID，同步更新中文译本。确定计划版本时，在 `deliveries` 登记一行。目标版本取自该产品的版本计划。公共接口兼容性与版本选择遵循 host-release 的 `host-release/version-policy` 条款。[负责事项](https://github.com/chrono-harness/chrono-harness-host-release/issues/149)
2. 每行包含 `requirement`、`tag`、`change`、`state`、`evidence`。其中 `change` 可取 `added`、`changed`、`fixed` 或 `removed`。`planned` 表示计划，`evidence` 可以是空数组。实现和行为验证具备后，在产品的变更 PR 中改成 `ready`，附可复核的 HTTPS 原件。保留以前版本的交付行，以便从需求反查变更历史。
3. 发布按负责仓已有流程执行。读取指定的正式版或预览版时，命令先核对 GitHub Release 的标签、预发行标记和公开状态，再沿标签解析具体 Git 提交，读取该提交的规格目录。只有已发布提交里的 `ready` 行进入 `changes`。计划目标 `v1.2.0` 可以出现在同版本核心的自动预览中，每一个预览都需要实际发布，且自身提交中存在该就绪记录。
4. 发行后可从负责 Issue 追加采用证据，写明下游仓、实际提交、平台和行为。原件的 URL 随交付行返回，读者可从原运行核对适用范围。发布者保留原标签和历史证据，修复或移除功能沿用同一需求 ID 登记新版本。

移除现役条款时，从 `requirements` 删除该项，在 `ready` 的 `removed` 行填写 `definition_commit`。其值是本产品曾在 `spec/catalog.json` 的 `requirements` 中定义该 ID 的完整 Git 提交。查询器读取那个提交，核对仓库和 ID，再接纳该能力保留的交付行。迁移前的 `historical` 移除行也可填写这个字段；其原有的 `source_commit` 仍指向发生移除的发行提交。开发者可用 `check` 检出遗留的依赖，用 `versions 产品/能力` 查找已移除能力的交付和证据。

例如，下面是原产品 v0.1.22 的历史交付行。目标仓由同一目录的 `repository` 指定。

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

## 宿主实际用了哪个发行物

先从标签提交的目录获得完整条件 ID。运行方从已核实的宿主运行取得候选提交和原始 check.json，从公开 Release 取得相应平台的原始可执行文件。运行方负责认证宿主和报告来源。

```sh
chrono-spec adoption --criterion "$ID" --tag "$TAG" --asset "$NAME" --received "$BINARY" --host-commit "$CANDIDATE" --report "$REPORT"
```

默认核对 Runner，加 `--operation ID` 核对唯一执行的操作进程。加 `--reverse` 从宿主入口读回条款。工具读取精确标签的目录，核对条款所属提交、公开资产 SHA-256、实收字节、执行摘要和宿主候选。adopted 只说明实际使用过该资产，不表示执行成功或证明每个条件都在本次覆盖。mismatch 给出冲突字段。缺原件、缺少执行回执或只有声明时保留 unknown。回退时用旧标签、旧资产和对应运行回执重新核对。API 和输入格式错误退出 2，成功输出查询结果退出 0。

## 如何解释缺证

| GitHub 与目录中可核对的输入 | 输出 |
| --- | --- |
| 读取到公开正式版或预览版，并且提交中有规格目录 | `publication=stable` 或 `preview`，`coverage=tag-catalog`，列出该提交登记的变化 |
| 公开发行的提交早于目录迁移 | 精确标签、提交和原始证据相符的补录得到 `historical-records`，缺少补录时 `coverage=unknown` |
| 仅有草稿或可见的计划行 | 返回草稿或未知的发布状态，以及计划声明 |
| Release 与标签提交冲突、Release 的预发行标记错误、API 无权限或读取出错 | 退出 2，保留出错的对象与原因 |

查询正式版和预览版会分别获得其原始 Release。迁移前的 `historical` 行只适用于它指名的精确标签；要追踪另一个历史版本，可单独登记该版本的原件。新版本直接从标签提交读目录，`ready` 行无需填写该提交自身的哈希值。
