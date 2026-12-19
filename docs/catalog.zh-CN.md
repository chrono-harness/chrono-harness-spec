# SPEC 协议 v2

[English](catalog.md) · [命令指南](../README.zh-CN.md) · [发行记录](versions.zh-CN.md)

每项能力由一个产品仓维护，地址是 `产品/能力`。例如 `pr/run-watch` 属于 chrono-pr。产品维护者在实现 PR 中修改本仓的 `spec/catalog.json`，同步维护[中文译本](../spec/catalog.zh-CN.json)。验收条件的绑定摘要由英文目录的 JSON 字符串（含引号，不含末尾换行）计算。在组织入口仓可以浏览产品、阅读条款、查依赖和查交付版本。

```sh
mise exec -- chrono-spec list
mise exec -- chrono-spec list pr
mise exec -- chrono-spec show pr/run-watch --format text
mise exec -- chrono-spec needs main/spec-tracking
mise exec -- chrono-spec impact host-release/version-policy
mise exec -- chrono-spec release pr v0.1.22
mise exec -- chrono-spec versions pr/run-watch
```

## 查一条带版本的路径

当索引登记了外部宿主时，`check` 复用图查询的登记结果，核对入口提交和列出的各宿主。绑定失效、条件缺失或登记不可读时退出 2。成功时 `binding_hosts` 是核对的宿主数。传入 `--candidate` 时只代入目录验证前置关系，不验证尚未提交的宿主文件。

在入口仓运行 `chrono-spec graph ci/collect-original-reports`。省略起点可枚举快照。使用 `--reverse` 反查，重复 `--relation` 取并集。沿 `predecessors` 回到起点，按 `edges` 的原方向、关系和来源复核。图遍历只表示可达。引用可互指，证据没有因此通过验证。读取失败的来源列在 `gaps` 中，部分查询退出 0 不表示全图完整。用 `check` 严格核对目录。

条款身份为能力 ID 加 `@版本`。产品版本来自固定索引，入口本地目录用解析后的 JSON 内容摘要标识。条件与证据再加类型和文本摘要。摘要只作区分，不用于认证。定位使用原始数组位置。跨版本迁移或拆分要显式给出新旧端点，不能复用序号。

入口仓提交 `.chrono-harness/criterion-bindings.json` 后，可直接执行 `chrono-spec graph cost.measure --reverse` 或 `chrono-spec graph README.md`。查询按固定 Git 树取得登记和条款。规则由宿主安装的 `chrono-instructions rules --host-root . --trace --embedded` 核对，选择与受管块文件的摘要须与提交匹配。实际是否被 agent 读取仍需要使用回执。工具不支持、来源不一致或不可读时查阅 `gaps`。多个候选共享短名时，按提示改用完整标识。

外部宿主在 `sources.json` 的可选 `hosts` 对象里登记仓库全名和实际采用的规则语言（`en` 或 `zh-CN`）。仓库必须已在 `repositories` 中固定。在线读取通过 HTTPS 取得固定目录，用临时裸仓仅取登记提交的一层快照，不检出工作树。离线读取用 `--checkouts` 指定的 Git 对象。在临时目录中只重建规则输入、指南和已确认的别名。重复短名优先使用入口仓，指定其他仓时用 `graph diagnostics::README.md`。同一范围内有多个匹配项时给出候选。

入口与外部宿主默认共用 `chrono-instructions`。若固定外部宿主需要另一版规则，入口仓负责固定该版本并以 `chrono-provider-instructions` 安装到 PATH，在索引顶层增加 `"provider_instructions": "chrono-provider-instructions"`。此项仅影响外部宿主，在线和离线使用同一选择。外部仓无权选择命令。索引拒绝其他值、路径、附加参数和 `null`。所选工具缺失、执行失败或输出无效时不回退，`graph` 保留缺口，`check` 的宿主绑定检查退出 2。两种命令都按登记语言执行相同的嵌入规则检查，核对已提交的选择和指南摘要。

当前指南与生效选择一致时，宿主通过 `adopts` 指向所选规则。没有相应条件的规则也可按 `产品::规则名` 反查宿主。该边只证明指南采用，不能推出 agent 已经照做。已绑定的文件节点通过 `registration` 返回固定 FILEMAP 原行，包含负责方、成本、直接测试边和已登记的证明根。成本为 unmeasured 时仍未知，实际执行以操作回执为准。

使用 `--fragment FILE` 添加一份声明，可重复指定。文件顶层为 `schema` 等于 `chrono-concepts/v1`、仓库全名 `repository`、完整提交 `commit`、数组 `nodes` 与 `edges`。每个节点有 `kind`、`stage`、`instance`、`key` 和 `source`，按 `产品@提交:类型:阶段:实例:键` 引用。阶段和实例中不能有冒号。类型可选 intent、document、source、rule、test、proof、input、operation、artifact、claim、decision、release 或 host。

边用 `from`、`to` 指向完整的固定身份，至少一端是本片段所属仓库和提交的扩展节点。`source` 写原件定位，`relation` 表达 references、implements、checks、produces、consumes、waits、supports、refutes、supersedes、adopts 或 decides。条款的 requires 和 acceptance 由目录提供。只有 requires 前置可沿同类边查询传递依赖。片段来自调用方，不能据此授予权限或启动操作。

## 哪些结果经过证明

生产程序和 Verus 都读取 `src/catalog_policy.rs`。在给定的有限有向边集合中，reach 以节点数和每行邻接表长度为界。成功输出前，parents_valid 要求起点深度为零，每个其余已到达节点都有真实入边且前驱深度严格递减。沿此前驱链一定回到起点。closed_set 要求每条从已达集合出发的边都留在集合中，故从起点出发的路径不会漏报。两者合起来确定可达集合。反查使用相反方向的同一批边。

对删除、改名与登记变更，宿主分别提供两端的显式关系和种子，分别求可达集合，再按固定身份取并集。若任一端缺失就不能断言没有影响。文件登记、种子与操作选择由宿主判官负责。等待查询另用 valid_order 检查每个可执行操作的前置位置，用 valid_cycle 检查非空闭合见证。构造见证的原生程序若生成无效结果会报错。

采信政策固定时，按前置顺序求值。path_ready 只接纳所有项均为真的非空路径。只有原件集合相同且每条路径的前提真值向量逐项相同才复用原行。same_premises 证明此时路径的完整性不变，独立替代的集合也保持不变。否则重新求值。observation 对未更正的反证不要求仍可读。can_stop 要求联合范围完整，且每种情形的首选均是同一非零行动。

规则求值先用 scope_authorized 检查目标、用途、宿主、规则摘要、直接支持和当前可复用性。表格装配拒绝重复元组与越界取值。can_stop 核对选择数与各域大小之积相同，所有首选相同且非零。affordable 只接受相同工作量内有正剩余的可比窗口与不超过余额的正成本。trace_order 限定生产、作业和汇总尝试的次序，trace_registered 要求恰有一项登记且不存在该条件的缺口。

核验时对照 Cargo 与 verify.catalog 的依赖清单、实际源文件和对应 SHA-256。缺少编译输入、版本不同或证明未通过时不能将另一版的结论用于本次构建。文件、哈希库、网络、存储、GitHub、索引与 JSON 转换、宿主的声明是否完整、原生策略装配、有限表能否代表实际场景和工具链均在证明边界外。真实读取与使用要查对应回执。局部重算先按新时点重判原件，再检查每条前提路径是否可复用。改变政策时重新求值。

## 哪些操作现在可以执行

独立检查生成的 chrono-check-report/v1 可以直接交给 `plan --report`。查询器从 request 核对请求、提交和配置，从 response.evidence 核对原计划、工具、变更路径、选测、退役项和实际执行顺序。汇总格式另有完整的 Git 变更记录。matched 仅表示这些记录一致，运行是否通过请看 execution_status。

在变更所在仓运行 `chrono-spec plan --base BASE --candidate HEAD`，两个参数均为完整提交 ID。从 `selection.witnesses.impact` 查看选测、受影响的使用方和前驱。运行后用 `chrono-spec plan --report FILE` 读取原始检查报告。查询从固定候选取平台配置与产品目录，调用 FILEMAP 和 routes 判官，核对选中的测试、退役义务、计划与实收操作顺序。matched 仅表示这些内容相符。实际结果仍见 execution_status。blocked 退出 1，输入错误退出 2。

`chrono-spec plan --fragment plan.json` 可重复传入完整的操作片段。计划生产者负责列齐操作和未就绪产物，并在 `waits` 的 source 写明产物与原件位置。两个端点都必须是固定的 operation，由消费者指向生产者。计划查询不裁剪阶段。已具备的工具用 consumes 连接，文档互引和反查均不参与排序。

退出 0 时返回全部操作顺序。退出 1 时只可继续 order 内的操作。blocked 为每个受阻操作指向一个尚未满足的前提，沿链可达 cycles 中逐边闭合的见证。waits 保留全部等待边。比如两个构建各等对方的接口时，把接口抽到一个无前置的库，再让双方分别等它，二者便可独立构建。输入缺项或端点类型不符退出 2。声明范围的完整性由计划生产者保证。

## 从条件查到报告和操作

在独立报告中，`--failure-id` 可定位尚未启动进程时的唯一失败判定。此时 `trace.status` 为 `resolved`，原件见 `judgment.failure`，操作列表可以为空。指定 `--input` 仍需匹配操作输入。

具备目标仓 Actions 读取权限时，在已固定来源的入口仓运行

```sh
chrono-spec trace --repository "$REPO" --run "$RUN" --collection-attempt "$ATTEMPT"
```

可按 `--unit`、`--job-id`、`--failure-id` 或 `--input` 缩小范围。用 `--candidate` 核对提交。默认由 chrono-ci trace-run-v1 读取原件。先查 trace.status 和 diagnostics，再分别查 collection、judgment 和各单元的 admission。缺件不表示操作成功。输入可以是单元的请求摘要、输入身份或操作的标准输入摘要。单元身份只定位上下文。进程声明、实际写入和实际读取分开报告。

catalog.entries 列出固定条件、实现、使用方和 observation。可加 `--criterion` 选择返回的完整标识。负责仓在对应 source 绑定的 trace 字段登记合同。report-bytes/v1 要求独立取得生产原件与收集副本。attempts/v1 核对原生产、最新作业和汇总尝试。process/v1 只指向有进程终态的操作回执。observed 限于列出的运行事实。未知合同、登记缺口和缺件不能给出肯定结论。未能读取的来源见 catalog.gaps 和 unbound。

由工作流直接上传独立检查报告时，查看 standalone 中的上传作业、报告摘要和请求身份。operations 保存匹配的操作与进程，judgment 给出原判定。此时没有收集和副本，不能核实跨尝试复用或副本一致性。例如查询 runner 运行 49022349058 第 1 次的 `--failure-id runner.verify` 可以看到失败进程。缺汇总原件时看 diagnostics 和已取得的 operations，不能从已知部分推出整体判定。

离线比对时，使用者从已核对仓库、运行和归档摘要的两个独立归档提供输入。不要在解压目录同时修改文件。

```sh
chrono-spec trace --criterion "$ID" --repository "$REPO" --candidate "$SHA" --run "$RUN" --collection-attempt "$ATTEMPT" --unit "$UNIT" --collection "$COLLECTION" --original "$UNIT_DIR/check.json"
```

工具读取收集目录根部的 gather.json、manifest.json、check.json 和清单指定副本。按生产尝试与单元查找原件，核对清单摘要和报告字节，再返回操作、进程退出状态、输入身份及条款的反向使用方。加 `--input` 指定 effective_inputs.identity 可从同一输入反查。条款 ID 不匹配退出 2。查询输出 JSON 时退出 0，须读 trace.state。equal 仅表示所问报告字节一致，conflict 保留摘要和首处差异，unverified 表示错绑或缺证并返回原因。旧回执没有 latest_job_attempt 时 reused 未知。不能据此认定每个输入都影响每项操作，逐项归因还需具体操作的输入回执。

从汇总包的受信身份传入 ATTEMPT。from_earlier_attempt 表示该包使用了较早的报告。reused 只比较原生产尝试与已记录的最新作业尝试。

## 判断一项结论能否复用

接收方用独立维护的政策文件限定目标。下面的 `policy.json` 要求读者按指定版本的报告决定是否复用。生产者名称只代表接收方已经确认的来源身份。

```json
{
  "hash": {"object":"unit","revision":"r1","purpose":"reuse","sources":["ci"],"any":[]},
  "use": {"object":"unit","revision":"r1","purpose":"reuse","sources":[],"any":[["hash"]]}
}
```

接收方可以在命题中登记 `origins`，使用者执行 `chrono-spec assess --policy policy.json --claim use --purpose reuse`。默认使用系统 Unix 秒，可用 `--at` 指定求值时刻，`--since` 比较同一组记录在前一时刻的结论。命题的 object 是完整条件 ID，revision 是运行的候选或采用方提交。sources 列入有权说明该事实的 trace 或 adoption。

origins 的键是唯一原件 ID，值含 source、issued、expires 和 request。有效区间由接收方规定，包含起始秒，不含截止秒。request 按命令的长参数填写 JSON，连字符改为下划线。trace 需要 criterion、repository、candidate、run、collection_attempt、unit。adoption 需要 criterion、tag、asset、received、host_commit 和 report，另在 request 外固定已认证报告的 report_sha256。原件路径相对于执行目录。结果的 originals 保留各来源回答，claims 列出完整路径、缺项及反证，changed 标识受影响的命题。合同只支持其声明的运行事实，不能推导程序读过所有输入或满足全部需求。

另有独立认证记录时可传 `--records`，该文件不得冒用 trace 或 adoption。键是不可重用的原件 ID。下例使用相对 Unix 纪元的合成秒数。

```json
{
  "r1": {"claim":"hash","object":"unit","revision":"r1","purpose":"reuse","source":"ci","locator":"job-1/check.json","kind":"supports","issued":90,"expires":110,"readable":true}
}
```

执行 `chrono-spec assess --policy policy.json --records records.json --at 100`，查看 `claims.use`。再加 `--withdraw r1` 模拟丢失唯一支持，结果从 supported 变为 unknown。可重复撤回多个 ID。调用方须完整保留反证身份，切勿将当前读不到的原件从输入中删除。命令不会验证来源签名、证明输入全集或读取定位符。退出 0 代表求值成功，使用方须读具体命题的 reusable。

直接依据和每个完整的 `any` 分支分别可支持命题。分支内必须满足所有前提。支持在 issued 时生效，在 expires 时失效。已接纳的 refutes 即使后来不可读也阻止复用；同一来源在较晚时刻提交的有效 corrects 记录须用 target 指向原反证，作用域也须一致。更正本身不提供正面支持。计算撤回时重新判断观测资格，再复用前提未改变的推导。输出 evaluated 表示实际求值的命题，changed 给出含理由变化的结果。

## 何时停止补证

显式结果表的 `scope_source=caller-table` 只表示按调用方给出的范围对照。需要宿主范围授权时，使用规则输入并核实 `scope_source=receiver-grant`。两条路径都要求工作量相同、窗口可比且余额为正。

使用 `chrono-spec decide --case case.json --window window.json --policy policy.json --records records.json`。宿主登记目标、比较的分辨率、硬前提、风险上限和按优先级排列的规则。例如同一交付中，两个上游都未就绪才要改排期。

```json
{
  "goal":"finish","owner":"host","scope":"domain","workload":"pair","resolution":"one build",
  "risk_limit":3,"risk":{"ship":2,"defer":0},"actions":{"ship":["verified"],"defer":[]},
  "rules":[{"when":{"lateA":true,"lateB":true},"prefer":["defer"]},{"when":{},"prefer":["ship","defer"]}]
}
```

接收方对 domain 要求 object 等于 goal、purpose 为 define-scope、sources 只有 owner。revision 为保留键序的紧凑 case JSON 的 SHA-256，须有接收方独立认证的直接支持记录。摘要固定字节，范围是否完整由负责方保证。程序取首项匹配规则。命题支持时用真，反驳时用假，未知时只展开规则引用的布尔变量。冲突、未覆盖赋值、超过 65536 种组合或没有可比预算时保持 hold。硬前提未满足或风险越界的行动不得入选。

window.json 使用 `chrono-judge-cost window-v1` 的同一 workload 回执。证据成本须有来源和非零毫秒数。joint 给出相对全假基点改变行动的最小事实集合，witness 给出可区分的单项取证，opportunity 记录该次花费与预算余额。仅在所有联合情形都允许同一首选行动时 stop。按 reopen_on 中的变化重新求值。

对照已有完整结果表时，使用相同命令输入显式 outcomes。下例中两次读取可能各增加 3 秒，合计超过剩余的 5 秒时应暂停。

```json
{
  "goal":"满足截止时间","owner":"host","workload":"pair","closed":true,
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

使用窗口 `{"workload":"pair","status":"comparable","remaining_ms":5}` 表示另有 5 毫秒可用于补证。结果为 acquire，区分事实是 b。窗口不可比或余额为零时返回 hold。若剩余的执行时间改为 7 秒，四行均首选 continue，且硬前提 use 成立时返回 stop。停止只表示无需继续细分，不执行行动。调整范围、时点、证据或偏好后重新查询。

未列为首选或备选的行动在该行不可用。actions 中各项必须列出对应的全部硬前提，空数组表示无需证据。common 只反映共同允许的行动。witness 的元组按变量名排序。作用域只覆盖调用方提供的有限表。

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

Issue 和 PR 可以承载计划、讨论、实现与验收原件，milestone 表达目标版本。把需要长期兑现的行为写入产品条款。退役能力前，先核对真实消费者和所有反向依赖，迁移受影响方，从现役目录移除条款，并用该能力的 ID 登记 `removed` 交付及曾定义它的 `definition_commit`。历史记录由固定发布标签和 Git 提交保管。[版本与发布协议](versions.zh-CN.md)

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
