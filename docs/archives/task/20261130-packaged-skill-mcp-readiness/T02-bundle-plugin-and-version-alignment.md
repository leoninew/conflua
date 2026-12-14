# Task / 子任务 T02：制品内置 `plugins/conflua`、Marketplace 契约与版本对齐

最后修改时间: 2026-11-30 10:25:21

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261130-packaged-skill-mcp-readiness.md](../../intent/20261130-packaged-skill-mcp-readiness.md)
- 权威总计划：`D:\SourceCodes\mywork\conflua` / [docs/plan/20261130-packaged-skill-mcp-readiness.md](../../plan/20261130-packaged-skill-mcp-readiness.md)；任务 ID：T02
- 方案修订：2

任务依赖、执行者、有效分配编号和仲裁结果以总计划为准，本文记录局部方案、执行事实和交付证据。方案 Accepted 不表示交付已接受。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\wangm25\.codex\plugins\cache\specflow-local\specflow\0.2.1\skills\specflow\SKILL.md` 与 `references/task-coordination.md`
- 本次分配与授权来源：权威总计划 `Execution registry` `T02` 行与 `Assignment history`（分配编号 `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002`，执行者 `开发1（0SCPZ6VFW00MN）`；用户在频道 `seq: 49` 指定分工并在 `seq: 60` 授权进入 **Implementation**，不含 `help/` 文档及 Git 提交/推送）
- 代码工作区与基线：`D:\SourceCodes\mywork\conflua`，基线为架构于 `2026-11-30 10:16` 接受的 `T01` 共享工作区交付快照（起始提交 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` + `T01` 交付；工作区另含另一会话中的 `help/` 未提交改动，本任务不得触碰）
- 执行者可写记录位置：`docs/task/20261130-packaged-skill-mcp-readiness/T02-bundle-plugin-and-version-alignment.md` 的 `Reception and progress` 与 `Delivery and review` 章节
- 回报方式：通过 Conflua 频道 `0SCPZ42VM03FH` `@架构`（`0SCQ2BJB4026A`）汇报接收、阻塞与交付摘要

## Goal and acceptance / 目标与验收

- 固定以 `resource_root() / "plugins" / "conflua"` 作为跨开发态与冻结态的插件资源路径，将 `plugins/conflua` 与 `.agents/plugins/marketplace.json` 打入 Windows / macOS 制品，由 `validate_package()` 校验文件完整性、相对路径与 manifest 版本，并打通 `scripts/version-calc.py` 与两份插件 manifest 的版本对齐。
- 覆盖意图验收 `A02`。

## Inputs and eligibility / 输入与可开始条件

- 直接前置任务：**T01**（需 T01 已交付且由「架构」接受，确保 `conflua.spec` 与 `scripts/binary.py` 单一入口结构稳定）。

## Scope and files / 范围与文件

- 允许修改范围：
  - `packaging/conflua.spec`
  - `scripts/binary.py`、`tests/unit/packaging/test_binary.py`
  - `scripts/version-calc.py`（及对应单测如有）
  - `plugins/conflua/plugin.json`、`plugins/conflua/.codex-plugin/plugin.json`
- 非目标：不实现启动时宿主检查与覆盖逻辑（属 T03），不修改 `help/` 文档。

## Technical decisions / 局部技术设计

- **固定资源位置**：`resource_root()` 在开发态已返回仓库根目录，冻结态返回 `resources/`。`packaging/conflua.spec` 将 `plugins/conflua` 打入 `resources/plugins/conflua`，同时将 `.agents/plugins/marketplace.json` 打入 `resources/.agents/plugins/marketplace.json`，使开发态与冻结态均统一通过 `resource_root() / "plugins" / "conflua"` 与 `resource_root() / ".agents" / "plugins" / "marketplace.json"` 定位。
- **打包完整性与契约校验**：`scripts/binary.py` `validate_package()` 校验：
  - `resources/plugins/conflua/` 下 `skills/conflua/SKILL.md`、`plugin.json`、`.codex-plugin/plugin.json`、`.mcp.json`、`mcp_config.json` 存在；
  - `resources/.agents/plugins/marketplace.json` 存在且其中 `conflua` 的 `source.path` 相对路径解析到 `resources/plugins/conflua`；
  - 两份插件 manifest `"version"` 与当前 Conflua `version` 一致。
- **版本同步机制**：`scripts/version-calc.py --no-dry-run` 同步更新 `plugins/conflua/plugin.json` 与 `plugins/conflua/.codex-plugin/plugin.json` 的 `"version"`；`scripts/binary.py --check-version` 同样校验其一致性。

## Implementation outline / 实施安排

1. 更新 `packaging/conflua.spec` 纳入 `plugins/conflua` 与 `.agents/plugins/marketplace.json`。
2. 扩展 `scripts/binary.py` `validate_package()` 与 `--check-version`，更新 `tests/unit/packaging/test_binary.py`。
3. 更新 `scripts/version-calc.py` 与两份插件 manifest 版本号至当前版本。
4. 运行打包单测、`plugin check`、`make check`、`make test`。

## Checks and delivery / 检查与交付

- `uv run --locked --no-sync pytest tests/unit/packaging/test_binary.py`
- `uv run --locked --no-sync python scripts/binary.py --check-version`
- `uv run --locked --no-sync python scripts/install.py plugin check --codex --agy`
- `make check`、`make test`

## Risks / 风险

- 更新两份插件 manifest 版本后需确认 `scripts/install.py plugin check --codex --agy` 与 `agy plugin validate` 仍能正常解析。

## Reception and progress / 接收与进展

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 10:17:07 | `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` / 开发1（`0SCPZ6VFW00MN`） | 已接收方案修订 2。以架构验收通过的 T01 共享工作区交付为基线。 | 总计划执行登记，频道 `seq: 60` 实施授权及 `seq: 74` 派发。 |
| 2026-11-30 10:25:21 | `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` / 开发1（`0SCPZ6VFW00MN`） | 已完成插件资源打包和版本联动，提交审查。 | 下方记录 Windows 制品、升版演练和检查结果。 |

## Delivery and review / 交付与审查

- `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` 按修订 2 交付，前置版本为架构接受的 T01 共享工作区快照（起始提交 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` 加 T01 交付）。变更和新增测试位于共享工作区，范围与派发一致。
- `packaging/conflua.spec` 将插件和本地 Codex marketplace 放入 `resources/plugins/conflua` 与 `resources/.agents/plugins/marketplace.json`。`scripts/binary.py` 校验 Skill、两份 MCP 配置、两份插件 manifest、marketplace 本地来源 `./plugins/conflua` 和版本匹配。T03 可使用 `resource_root() / "plugins" / "conflua"` 与 `resource_root() / ".agents" / "plugins" / "marketplace.json"`。
- `--check-version` 输出 `0.87.1`，两份 manifest 已与项目版本对齐。`version-calc.py` 默认模式和显式 `--dry-run` 均在临时目录算出 `0.88.0`，文件逐字节保持一致。`--no-dry-run` 在临时目录将项目、运行时、两份 manifest 和锁文件一同升到 `0.88.0`。回归测试覆盖锁刷新失败时恢复所有元数据。
- Windows 制品 `dist/conflua-0.87.1-windows-x64.zip` 已重建，SHA-256 为 `dbce1e78d7eda014e62132144d745eb706466aa61aeffd953fc661fda3a9d522`。解压后 `validate_package()` 通过，插件与 marketplace 共 6 个文件与源码逐字节一致。`scripts/binary.py --smoke`、`scripts/install.py plugin check --codex --agy` 均通过。`agy plugin validate` 对解包插件识别到 1 项 Skill 和 1 个 MCP 服务，提示 `.mcp.json` 由其他宿主使用，`agy` 读取的是 `mcp_config.json`。T01 的原 ZIP 可在 `dist/t01/conflua-0.87.1-windows-x64.zip` 按原 SHA-256 复核。
- 本机按 `make check` 和 `make test` 的命令逐项运行。后端 771 项测试通过，mypy 检查 320 个文件，Ruff lint、格式和 `git diff --check` 通过。前端类型、lint、格式检查通过，Vitest 47 个文件 349 项通过。macOS 平台包结构有单测覆盖，双架构真制品由现有 CI 验收。
