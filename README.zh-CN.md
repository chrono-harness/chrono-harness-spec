# chrono-spec

查询 Chrono Harness 各产品的能力、前置依赖、变更影响及发行记录。各产品维护自己的目录，组织入口仓提供固定索引。开发者执行 `cargo build --release --locked` 构建二进制。在 chrono-harness-main 检出根目录运行命令，或用 `--spec-dir DIR` 指定含 catalog.json 与 sources.json 的目录。

| 命令 | 用途 |
| --- | --- |
| `chrono-spec list [PRODUCT]` | 列出产品或指定产品的能力 |
| `chrono-spec show ID --format text` | 阅读负责仓的条款和验收 |
| `chrono-spec needs ID` | 查询全部前置能力 |
| `chrono-spec impact ID` | 查询受影响的能力 |
| `chrono-spec check` | 核对目录、依赖和环。索引登记宿主时还核对提交中的条件绑定 |
| `chrono-spec release PRODUCT TAG` | 读取某次公开发行与固定源码的关系 |
| `chrono-spec versions ID` | 从一项能力反查版本、计划及缺证 |

`check --candidate PRODUCT FILE` 用于代入尚未合入的目录，多个改动可重复给出该参数。`--checkouts DIR` 从 DIR/<产品> 的固定 Git 对象读取外部目录。默认通过 HTTPS 读取固定目录。发行查询使用已经登录的 GitHub CLI。查询成功退出 0，输入错误、缺证或外部命令失败退出 2，具体原因进入 stderr。[产品规范](spec/catalog.json)

固定外部宿主采用另一版规则时，入口仓可将该版本以 `chrono-provider-instructions` 安装到 PATH，在 `spec/sources.json` 顶层填写 `"provider_instructions": "chrono-provider-instructions"`。只接受这一显式值。入口始终使用 `chrono-instructions`，外部宿主缺省也用它。所选工具缺失或执行失败时保留缺口，绑定检查失败。

[条款格式与固定索引](docs/catalog.md) · [发行登记与缺证](docs/versions.md)
