# Task / 子任务 T03：冻结态启动宿主 CLI 版本检查与低版本覆盖同步

最后修改时间: 2026-11-30 10:54:56

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261130-packaged-skill-mcp-readiness.md](../../intent/20261130-packaged-skill-mcp-readiness.md)
- 权威总计划：`D:\SourceCodes\mywork\conflua` / [docs/plan/20261130-packaged-skill-mcp-readiness.md](../../plan/20261130-packaged-skill-mcp-readiness.md)；任务 ID：T03
- 方案修订：2

任务依赖、执行者、有效分配编号和仲裁结果以总计划为准，本文记录局部方案、执行事实和交付证据。方案 Accepted 不表示交付已接受。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\wangm25\.codex\plugins\cache\specflow-local\specflow\0.2.1\skills\specflow\SKILL.md` 与 `references/task-coordination.md`
- 本次分配与授权来源：权威总计划 `Execution registry` `T03` 行与 `Assignment history`（分配编号 `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003`，执行者 `开发1（0SCPZ6VFW00MN）`；用户在频道 `seq: 49` 指定分工并在 `seq: 60` 授权进入 **Implementation**，不含 `help/` 文档及 Git 提交/推送）
- 代码工作区与基线：`D:\SourceCodes\mywork\conflua`，基线为架构于 `2026-11-30 10:27` 接受的 `T01`+`T02` 共享工作区交付快照（起始提交 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` + `T01` + `T02` 交付；工作区另含另一会话中的 `help/` 未提交改动，本任务不得触碰）
- 执行者可写记录位置：`docs/task/20261130-packaged-skill-mcp-readiness/T03-startup-skill-mcp-version-sync.md` 的 `Reception and progress` 与 `Delivery and review` 章节
- 回报方式：通过 Conflua 频道 `0SCPZ42VM03FH` `@架构`（`0SCQ2BJB4026A`）汇报接收、阻塞与交付摘要

## Goal and acceptance / 目标与验收

- 在**冻结态桌面 GUI（`getattr(sys, "frozen", False)` 的 `run_desktop`）**启动时，通过宿主 CLI 检查本机 Codex 与 Antigravity（`agy`）已安装的 `conflua` Skill/MCP 版本；当缺失或版本更低时，使用渲染了当前 `sys.executable` 路径的制品插件覆盖更新，同时保持 Codex 私有缓存由宿主管理、不破坏其他插件与用户启用态，且逐宿主限时并隔离失败。
- 覆盖意图验收 `A03` 与 `A04`（`make check`、`make test` 及隔离宿主新启会话验证）。

## Inputs and eligibility / 输入与可开始条件

- 直接前置任务：**T01**（单一 `sys.executable` 入口）、**T02**（`resource_root() / "plugins" / "conflua"`、`resources/.agents/plugins/marketplace.json` 及一致版本号）。
- 须待 T01、T02 均由「架构」接受后再分配实施。

## Scope and files / 范围与文件

- 允许修改范围：
  - 新增启动同步模块（如 `src/conflua/bootstrap/plugin_sync.py`）
  - `src/conflua/bootstrap/desktop.py`（在 `run_desktop` 接入冻结态启动同步，复用配置的或探测到的宿主可执行路径）
  - `tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`
- 非目标：不安装 Codex/`agy` 本体，开发态（非 `sys.frozen`）不触发自动覆写，不修改 `conflua` 以外的插件，不修改 `help/` 文档。

## Technical decisions / 局部技术设计

- **触发范围与宿主路径**：仅在 `getattr(sys, "frozen", False)` 的桌面启动流程执行；复用 `preferences.codex_config().command[0]` / `preferences.antigravity_config().command[0]`（若不可解析再探测默认命令名），宿主命令不存在时静默跳过并记录日志。
- **版本检测（宿主 CLI 权威输出）**：
  - Codex：执行 `<codex> plugin list --json`，解析 `installed` 中 `pluginId` / `name == "conflua"` 且 `marketplaceName == "conflua-local"` 的记录读取 `version` 与 `enabled`；
  - `agy`：执行 `<agy> plugin list --json`，解析 `plugins` 中 `name == "conflua"` 的记录读取 `version`、`enabled`、`path`；
  - **版本比较规则**：解析语义化版本元组进行比较。若目标已安装但**无法解析版本号，跳过覆盖并记录日志**；若 `installed_version >= bundled_version`，**不覆盖写入**（并明确记录：同版本下若用户移动了制品目录导致原 MCP 绝对路径失效，不自动覆盖，待升级或手动刷新处理）；仅当缺失 `conflua` 或 `installed_version < bundled_version` 时执行安装/覆盖。
- **暂存渲染与宿主原生安装契约**：
  - 将 `resource_root() / "plugins" / "conflua"` 与 `resource_root() / ".agents" / "plugins" / "marketplace.json"` 复制渲染到用户数据下的受控暂存目录（如 `user_data_root() / "plugin-stage"`），把其中 `.mcp.json` 与 `mcp_config.json` 的 `"command"` 写为当前 `sys.executable` 绝对路径，保持安装包内部资源只读。
  - **Codex**：沿用 `codex plugin marketplace add <stage_root> --json` 与 `codex plugin add conflua@conflua-local --json` 契约，私有缓存仍由 Codex 宿主管理。若 Codex 已从别处（如源码仓或搬迁前旧路径）注册同名 `conflua-local` marketplace，需在升级/迁移时更新或替换 marketplace 注册源（并保留用户原有 `enabled` 状态）。
  - **`agy`**：沿用 `agy plugin validate <stage_plugin>` 与 `agy plugin install <stage_plugin>` 契约覆盖更新 `conflua` 插件目录，保留或恢复原有状态。
- **逐宿主限时与失败隔离**：每个宿主同步操作设置明确超时（并采用非阻塞后台线程或限时启动，避免拖慢或阻塞桌面窗口启动）；单个宿主超时或 CLI 失败仅记日志，不影响另一个宿主或 Conflua 桌面运行，且允许下次启动重试。

## Implementation outline / 实施安排

1. 实现 `plugin_sync` 模块：宿主命令解析、版本 CLI 解析与语义比较、受控暂存目录渲染（写入 `sys.executable`）、Codex marketplace 源迁移处理与 `agy` 安装刷新、逐宿主限时与异常隔离。
2. 在 `bootstrap/desktop.py` 的 `run_desktop()` 中仅于 `sys.frozen` 下触发同步。
3. 编写单元测试（缺失安装、低版本覆盖、同/高版本跳过、无法解析版本跳过、同版本搬迁记录、同名 marketplace 迁移与保留 `enabled`、逐宿主超时/失败隔离、非 frozen 跳过）。
4. 在隔离宿主环境（独立 `CODEX_HOME` / 隔离 `agy` 配置目录）中验证：已有源码插件升级、制品目录搬迁、可重试失败，以及新启会话能发现 `conflua` Skill 并连接制品提供的 MCP。
5. 运行 `make check`、`make test` 与 `plugin check`。

## Checks and delivery / 检查与交付

- `uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py`
- `make check`、`make test`、`uv run --locked --no-sync python scripts/install.py plugin check --codex --agy`
- 隔离宿主实测记录（已有源码升级、目录搬迁、可重试失败、新启会话发现 Skill 与连接制品 MCP）。

## Risks / 风险

- Codex 若在移除/重注册 `conflua-local` marketplace 时重置了用户 `enabled` 状态，需在同步后显式核对并在隔离宿主验证保留策略。

## Reception and progress / 接收与进展

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 10:28:19 | `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003` / 开发1（`0SCPZ6VFW00MN`） | 已接收修订 2。核对 T01 和 T02 的已接受工作区基线。 | 总计划执行登记、频道 `seq: 60` 实施授权与 `seq: 79` 派发。 |
| 2026-11-30 10:54:56 | `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003` / 开发1（`0SCPZ6VFW00MN`） | Windows 制品已重建。冻结态启动同步、Codex 新会话及全量自动检查已通过。隔离 `agy` 的新会话创建超时，待补验。 | 本文交付记录。 |

## Delivery and review / 交付与审查

**2026-11-30 10:54:56 · 交付待审查 · `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003`**

- 代码基线为 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` 加架构已接受的 T01 与 T02 共享工作区交付。T03 变更位于 `src/conflua/bootstrap/plugin_sync.py`、`src/conflua/bootstrap/desktop.py`、`tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`。范围偏差无。
- Windows 制品位于 `dist/conflua-0.87.1-windows-x64.zip`，SHA-256 为 `a08c20a56e939b8f94602397d19ac0104e1c07c0f3c0f26911d7b2c83ae26442`。

| 验收项 | 结果与证据 |
| --- | --- |
| A03 冻结态启动与路径 | 解压最终 ZIP 到带空格的目录，通过无参数入口启动。临时 `USERPROFILE`、`HOME`、`CODEX_HOME`、`APPDATA`、`LOCALAPPDATA` 隔离宿主配置。可见 `Conflua` 窗口，`/static/` 返回 HTTP 200，生成独立 SQLite。后台日志确认 Codex 与 `agy` 均安装 `0.87.1`，核对两端已安装 MCP 配置的 `command` 均为解压后的 `conflua.exe` 绝对路径。 |
| A03 升级、迁移与失败重试 | 用 Codex `0.172.0` 和 `agy` `1.5.20` 隔离实测，已有源码插件由 `0.1.0` 升级至 `0.87.1`，两端原禁用状态得以保留。Codex 通过 `config/batchWrite` 迁移专属 `conflua-local` 市场源，原生 CLI 负责安装。注入安装超时后仍可查询旧版本，下次同步重试成功。同版本迁移至另一可执行文件位置只查询，不刷新 MCP 路径。单测覆盖高版本及不可解析版本跳过、专属市场检查、未找到宿主、异常隔离、非冻结态跳过，以及为 Codex 禁用状态恢复保留命令时间。 |
| A03 隔离 Codex 新会话 | 最终 ZIP 经临时目录安装后，用 `thread/start` 创建临时会话。`skills/list` 返回 `conflua:conflua`，路径落在已安装 `0.87.1` 的 Skill 目录。`mcpServerStatus/list` 返回 `conflua` 与 46 个工具。 |
| A03 隔离 `agy` 新会话 | `agy plugin list --json` 报告 `conflua` Skill 和 MCP，已装 MCP 命令独立通过 `initialize` 与 `tools/list`。隔离环境 ACP `initialize` 成功，但 `session/new` 超时。空白配置、无插件基线同样超时。新会话内能力发现和 MCP 连接待使用可新建会话的隔离 `agy` 环境补验。 |
| A04 自动检查 | 当前 Windows 环境缺少 GNU Make，已逐项执行现有 `make check` 和 `make test` 配方。`uv run --locked --no-sync mypy src tests` 检查 322 个文件通过，`ruff check .`、`ruff format --check .` 通过。`uv run --locked --no-sync pytest -q` 共 785 项通过，其中 T03 相关 23 项。前端 `vue-tsc --build`、`eslint .`、`prettier --check .` 通过，`vitest run` 共 47 文件、349 项通过。 |
| A04 制品与插件检查 | 使用 `packaging/conflua.spec` 调用 PyInstaller 重建 Windows x64 制品，`uv run --locked --no-sync python scripts/binary.py` 校验并生成 ZIP，`--smoke` 验证 CLI 输出、退出码及 MCP stdio。`uv run --locked --no-sync python scripts/install.py plugin check --codex --agy` 与 `git diff --check` 通过。 |

- 已知边界：若 Codex 原市场根已删除，`plugin list --json` 本身可能失败。启动同步记录异常并跳过该宿主。同版本搬迁按修订 2 规则保留已安装配置，需升级或手动刷新 MCP 路径。
- 待仲裁事项：隔离 `agy` 新会话验收尚缺。其余实施证据由架构审查。下游影响为整体 A03 验收仍需补齐 `agy` 会话证据。其他未完成项无。
- 2026-12-16 后续演进：该任务后续已扩展支持 Claude Code / Grok Build，并于 2026-12-16 依据频道 `0SHQWAJKG02B9` `seq: 31`–`33` 实机审计开启续作子任务 [T01-plugin-sync-reliability-fixes.md](../../../task/20261216-desktop-plugin-sync-hardening/T01-plugin-sync-reliability-fixes.md)，修复 `agy` Windows 锁冲突升级失败、`stderr` 日志丢失、同版本失效 MCP 路径自愈、Codex 缺失 `old_stage` 容错与 Grok 禁用态保留。
