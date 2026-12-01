# Plan / 计划：在 Conflua 插件中提供 SpecFlow

最后修改时间: 2026-12-01 15:22:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

[在 Conflua 插件中提供 SpecFlow](../intent/20261201-conflua-specflow-skill.md)，依据频道消息 #23 实施。

## Technical decisions / 技术设计与决策

- 以 SpecFlow `0.2.1`（`e288842`）的流程、模板和协作契约为基础，适配到 `plugins/conflua/skills/specflow/`，沿用已有插件发现和分发。将 Conflua 的工具用法链接到同包协作 skill。
- 将任务派发与回报适配到频道成员和工作目录。分配、审查和阶段授权仍以仓库文档为准。独立会话使用可复制交接，保证同一套文档流程可用。
- README 说明入口和客户端替换顺序。桌面包校验要求包含技能入口、引用文件、五份模板和上游许可。

## Implementation steps / 实施步骤

1. 适配四阶段 skill、协作契约和模板，说明定向派发任务与回报、工作区核对和传输状态边界（A01、A02）。
2. 更新插件介绍与 README，接入桌面资源完整性检查（A03）。
3. 核对资源引用、客户端插件校验与打包测试（A01–A03）。

## Checks and recovery / 检查与恢复

运行现有桌面打包和插件同步单元测试，并校验技能入口及相对链接。客户端从旧入口切换时先验证新版插件和新会话发现结果，保留可恢复的旧插件安装来源。
