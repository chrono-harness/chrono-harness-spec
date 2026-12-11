# SPEC 协议 v2

每项能力由一个产品仓维护，地址是 `产品/能力`。例如 `pr/run-watch` 属于 chrono-pr。产品维护者在实现 PR 中修改本仓的 `spec/catalog.json`。在组织入口仓可以浏览产品、阅读条款、查依赖和查交付版本。

```sh
mise exec -- chrono-spec list
mise exec -- chrono-spec list pr
mise exec -- chrono-spec show pr/run-watch --format text
mise exec -- chrono-spec needs main/spec-tracking
mise exec -- chrono-spec impact host-release/version-policy
mise exec -- chrono-spec release pr v0.1.22
mise exec -- chrono-spec versions pr/run-watch
```

## 写一项能力

目录的顶层对象有四个字段。`schema` 为整数 2，`repository` 为 GitHub 仓库全名，`requirements` 列出本仓能力，`deliveries` 记录这些能力的版本变化。下面的条款摘写自 chrono-pr。

```json
{
  "id": "pr/run-watch",
  "title": "读取指定运行的终态",
  "behavior": "维护者提供运行 ID 和期望提交，工具核对并返回该运行的真实作业结果。",
  "acceptance": [
    "对匹配提交且所有作业成功的已完成运行，返回 passed 并退出 0。"
  ],
  "requires": []
}
```

| 字段 | 编辑约定 |
| --- | --- |
| `id` | 产品简称加英文能力名，能力名用小写单词和连字符。标题、章节、工作项或目标版本变化时沿用同一 ID。 |
| `title`、`behavior` | 用读者能理解的标题说明谁在什么条件下获得什么行为。 |
| `acceptance` | 至少一项可观察结果。例如给出固定输入、预期输出或失败退出码。 |
| `requires` | 列出验收这项能力所需的直接前置 ID。没有前置时写空数组。 |
| `details`、`evidence` | 可选。保留必要的接口细节或证据的 HTTPS 地址。对变更范围或采用的主张须核对原件。 |

Issue 和 PR 可以承载计划、讨论、实现与验收原件，milestone 表达目标版本。把需要长期兑现的行为写入产品条款。退役能力前，先核对真实消费者和所有反向依赖，迁移受影响方，从现役目录移除条款，并用该能力的 ID 登记 `removed` 交付及曾定义它的 `definition_commit`。历史记录由固定发布标签和 Git 提交保管。[版本与发布协议](versions.md)

## 连接不同产品

只有 `requires` 形成依赖 DAG，方向从使用方指向前置能力。每条边在使用方登记一次。例如 `spec/release-queries` 依赖 `host-release/version-policy`。索引固定这项能力后，修改版本政策时可用 `impact` 找到受影响的发行查询。使用 `needs judge-mixed/mixed-change-warning` 可查看混合改动告警依赖的成本证据、工作流和其他产品能力。Issue 链接、验收证据和版本关联各有含义，其中的互相引用不会形成依赖环。

提交产品 PR 前，可把工作树中的待审目录代入固定图验证。对需要配套修改的产品重复传入 `--candidate 产品 目录文件`。这样能在合入前发现删掉一项能力会影响哪个仓。

```sh
mise exec -- chrono-spec check --candidate pr ../chrono-harness-pr/spec/catalog.json
```

产品 PR 合入后，将组织入口的 `spec/sources.json` 更新到该产品的落地提交；涉及多个负责仓时，在同一索引变更中更新所有相关提交。索引固定每个外部产品的完整 Git SHA，本仓目录来自入口仓同一检出。条款增删及依赖修改由 `mise run spec-check` 检查。重复 ID、错误归属、悬空依赖、环或不符合协议的条款会报错。

安装入口仓固定的 chrono-spec 后即可查询。在线使用 `curl` 读取索引中公开产品仓在固定提交的原始目录。版本查询使用 `gh` 读取 GitHub Release 和 Git 元数据。`list PRODUCT` 和 `show` 仅读该产品，`needs` 按需加载前置仓，`impact` 与 `check` 读取全图。成功退出 0，输入或校验失败退出 2。已有产品检出时，离线查询可通过固定 Git 对象重现同一张图。

```sh
mise exec -- chrono-spec --checkouts /path/to/product-checkouts check
```

目录布局为 `/path/to/product-checkouts/<产品简称>`。版本查询另外核对负责仓的 GitHub Release 及标签提交。
