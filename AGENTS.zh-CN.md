# chrono-harness-spec 工作指南

[English](CLAUDE.md) · [本仓工具指南](.chrono-harness/USAGE.zh-CN.md) · [Chrono Harness 项目入口](https://github.com/chrono-harness/chrono-harness-main)

从项目入口查找组件文档、负责仓库和示例。分支、安装和命令见本仓工具指南。开发 Rust 程序时，按 [Rust 与 Verus 验证说明](.chrono-harness/TEMPLATE.zh-CN.md#rust-verus) 登记和核对证明。

## 共享指令

本仓在 [rules.json](.chrono-harness/rules.json) 中选择 `all`，采用[对应版本的全部中文规则](https://github.com/chrono-harness/chrono-harness-instructions/blob/8dcd13aca90e4ec070799c7b94e22cfcf90b0835/rules.json)。 要调整采用范围，请修改该配置。运行 `mise run harness-setup` 刷新根指南后，重新阅读生效的规则。

[中文来源与修改说明](.chrono-harness/licenses/methodology-attribution.zh-CN.md) · [English attribution](.chrono-harness/licenses/methodology-attribution.md) · [Apache 许可全文](.chrono-harness/licenses/trureturing-Apache-2.0.txt)

## 本仓追加说明

本仓的专用指令写在 [CLAUDE.md](CLAUDE.md) 的生成块外，并同步维护本页。
