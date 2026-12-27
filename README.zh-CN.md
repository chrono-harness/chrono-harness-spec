# chrono-spec

[English](README.md) · [目录和关系图](docs/catalog.zh-CN.md) · [发行与采用](docs/versions.zh-CN.md) · [开发环境](.chrono-harness/USAGE.zh-CN.md) · [产品规范](spec/catalog.zh-CN.json)

查询各产品的能力、前置依赖、验收证据和发行历史。各产品维护自己的目录，[组织入口仓](https://github.com/chrono-harness/chrono-harness-main)在 `spec/sources.json` 中固定外部仓库。

## 首次查询

执行 `cargo build --release --locked` 构建，将生成的 `target/release/chrono-spec` 放到 PATH。在入口仓运行下例前三条命令，先选产品，再找条款 ID，最后阅读正文。可在子命令前用 `--spec-dir DIR` 选择包含 catalog.json 和 sources.json 的目录。证据求值示例使用[样例输入](docs/catalog.zh-CN.md#判断一项结论能否复用)。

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

## 选择命令

用 `chrono-spec COMMAND --help` 查看参数。默认输出 JSON。文本模式保留条款原文，Acceptance criteria 表示验收条件，Prerequisites 表示前置能力，Evidence 表示证据。中文条款见产品仓对应版本的 `spec/catalog.zh-CN.json`。

| 命令 | 用途 |
| --- | --- |
| `list [PRODUCT]` | 列出产品或指定产品的能力。 |
| `show ID --format text` | 阅读定义和验收条件。 |
| `needs ID` | 查询全部前置能力。 |
| `impact ID` | 查找受影响的使用方。 |
| `graph [ID]` | 沿固定关系查找路径和缺口。 |
| `plan --report FILE` | 比对计划与报告。用 --base 和 --candidate 预测影响。 |
| `trace --repository REPO --run RUN --collection-attempt N` | 查找原始操作和判定。 |
| `assess --policy FILE --records FILE` | 判断证据能否复用。 |
| `decide --case FILE --window FILE --policy FILE --records FILE` | 判断继续取证会不会改变行动。 |
| `check` | 核对目录、依赖图和已登记的宿主绑定。 |
| `release PRODUCT TAG` | 查询某次公开发行。 |
| `versions ID` | 查询发行、计划及历史缺证。 |
| `adoption` | [核对实收文件与执行回执](docs/versions.zh-CN.md#宿主实际用了哪个发行物)。 |

查询 graph、plan 和 trace 时，请安装支持 `chrono-bulk-v1` 的对端组件。小型 JSON 消息通过管道传递。请求和响应各自达到 64 MiB 时转用私有文件，读取方核对交换身份、长度和摘要后才使用原件。批量消息最多 256 MiB。CI 的运行定位请求仍限 64 KiB。命令失败或回执不匹配时结束该次查询，不重试。

## 处理失败和部分结果

查询成功退出 0。计划受阻退出 1，此时只继续 `order` 内的操作。输入错误、校验失败或外部命令失败可导致退出 2。先看标准错误，核对条款 ID、固定提交和来源读取权限。发行查询需要已登录的 GitHub CLI。关系图可同时返回独立结果和 `gaps`，应先恢复缺失来源，再判断某项关系是否不存在。

在子命令前用 `--checkouts DIR` 读取 `DIR/<产品>` 的固定 Git 对象。重复给出 `check --candidate PRODUCT FILE` 可代入多个待审目录，只核对目录依赖。直接执行 `check` 时通过 `chrono-judge-registration` 和 `chrono-instructions` 核对入口提交与固定宿主。绑定失效或覆盖不足时退出 2。

固定外部宿主采用另一版规则时，入口仓可将该版本以 `chrono-provider-instructions` 安装到 PATH，在 `spec/sources.json` 顶层填写 `"provider_instructions": "chrono-provider-instructions"`。只接受这一显式值。入口始终使用 `chrono-instructions`，外部宿主缺省也用它。所选工具缺失或执行失败时保留缺口，绑定检查失败。
