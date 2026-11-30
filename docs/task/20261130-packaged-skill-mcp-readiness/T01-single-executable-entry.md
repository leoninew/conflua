# Task / 子任务 T01：统一单一可执行入口 `conflua(.exe)` 与打包校验

最后修改时间: 2026-11-30 10:13:58

## Review status / 审查状态

Accepted

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261130-packaged-skill-mcp-readiness.md](../../intent/20261130-packaged-skill-mcp-readiness.md)
- 权威总计划：`D:\SourceCodes\mywork\conflua` / [docs/plan/20261130-packaged-skill-mcp-readiness.md](../../plan/20261130-packaged-skill-mcp-readiness.md)；任务 ID：T01
- 方案修订：2

任务依赖、执行者、有效分配编号和仲裁结果以总计划为准，本文记录局部方案、执行事实和交付证据。方案 Accepted 不表示交付已接受。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\wangm25\.codex\plugins\cache\specflow-local\specflow\0.2.1\skills\specflow\SKILL.md` 与 `references/task-coordination.md`
- 本次分配与授权来源：权威总计划 `Execution registry` `T01` 行与 `Assignment history`（分配编号 `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001`，执行者 `开发1（0SCPZ6VFW00MN）`；用户在频道 `seq: 49` 指定分工并在 `seq: 60` 授权进入 **Implementation**，不含 `help/` 文档及 Git 提交/推送）
- 代码工作区与基线：`D:\SourceCodes\mywork\conflua`，基线提交 `3afa057d89d1e3b1fd9e359d86016c1450b586bb`（工作区另含另一会话中的 `help/` 未提交改动，本任务不得触碰）
- 执行者可写记录位置：`docs/task/20261130-packaged-skill-mcp-readiness/T01-single-executable-entry.md` 的 `Reception and progress` 与 `Delivery and review` 章节
- 回报方式：通过 Conflua 频道 `0SCPZ42VM03FH` `@架构`（`0SCQ2BJB4026A`）汇报接收、阻塞与交付摘要

## Goal and acceptance / 目标与验收

- 合并打包制品中的 `conflua-gui` 与 `conflua` 为唯一的 `conflua(.exe)` 可执行文件（无参数启动桌面 GUI，带参数运行 CLI / `mcp`），并确保冻结态 `resolve_conflua_mcp_command()` 只认当前 `sys.executable`。
- 覆盖意图验收 `A01`：
  - Windows ZIP 根目录仅交付 `conflua.exe`，macOS `Conflua.app/Contents/MacOS/` 仅交付 `conflua` 且 `Info.plist` `CFBundleExecutable` 为 `conflua`；
  - Windows 真制品通过全部 5 项门槛：Explorer 无参启动、`cmd`/`pwsh` 直调、`--help` 捕获与退出码、错误退出码、重定向管道下 MCP `initialize`/`tools/list` 往返且 `stdout` 只含协议帧；
  - `.github/workflows/build-desktop.yml` 对 macOS 两架构真制品增加 CLI 与 stdio MCP 冒烟检查；
  - `resolve_conflua_mcp_command()` 在 `sys.frozen` 下只返回 `(sys.executable, ["mcp"])`。

## Inputs and eligibility / 输入与可开始条件

- 无前置任务依赖。
- 须在总计划 `Review status` 为 `Accepted`、用户授权进入 Implementation，且由「架构」登记分配后方可开始修改代码。

## Scope and files / 范围与文件

- 允许修改范围：
  - `src/conflua/cli.py`、`src/conflua/desktop.py`（或新增统一入口模块）
  - `src/conflua/infrastructure/runtimes/hosted.py`
  - `packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml`
  - `tests/unit/packaging/test_binary.py`、`tests/unit/infrastructure/acp/test_hosted.py`、入口分发单元测试
- 非目标：不打包 `plugins/conflua`（属 T02），不实现启动时插件同步（属 T03），不修改 `help/` 文档。

## Technical decisions / 局部技术设计

- **统一入口分发**：过滤 macOS Finder 传入的 `-psn_*` 参数后，无剩余参数调用 `bootstrap.desktop.main()`，否则调用 `interfaces.cli.main(args)`。
- **Windows 子系统方案**：以 **`console=True`** 作为优先原型，确保 `cmd`/`pwsh`、退出码与 MCP SDK 直接接管 fd 0/1 的重定向 stdio 完全原生可靠；仅在无参桌面分支处理控制台（如 `FreeConsole()`），并如实记录 Explorer 双击的黑窗闪烁取舍。若改用 `console=False`，须以完整真制品测试证明其能从有效系统句柄恢复 CLI/MCP stdio 与交互等待行为。
- **macOS CI 冒烟**：在 `.github/workflows/build-desktop.yml` 打包校验后，对真制品可执行文件运行 `--help` 与一段式 stdio MCP `initialize`/`tools/list` 冒烟（不依赖外部服务端也能完成握手与工具目录返回）。
- **冻结态 MCP 路径**：`hosted.py` `resolve_conflua_mcp_command()` 在 `getattr(sys, "frozen", False)` 时直接返回 `(sys.executable, ["mcp"])`，不查 `PATH`。

## Implementation outline / 实施安排

1. 实现无参 GUI / 有参 CLI 统一入口分发及单元测试。
2. 更新 `packaging/conflua.spec`、`scripts/binary.py` 移除 `conflua-gui`，更新 `Info.plist` `CFBundleExecutable="conflua"` 与 `test_binary.py`。
3. 更新 `hosted.py` 的 `resolve_conflua_mcp_command()` 及 `test_hosted.py`。
4. 在 `.github/workflows/build-desktop.yml` 补充 macOS/Windows 真制品 CLI 与 stdio MCP 冒烟步骤。
5. 运行单元检查及 Windows `make binary` 真制品 5 项门槛验证。

## Checks and delivery / 检查与交付

- `uv run --locked --no-sync pytest tests/unit/packaging/test_binary.py tests/unit/infrastructure/acp/test_hosted.py` 及入口测试
- `make check`、`make test`
- Windows `make binary` 真制品 5 项实测证据记录。

## Risks / 风险

- `console=True` 在 Explorer 双击时可能存在短暂控制台闪烁；实测评估后在交付记录中明确说明。

## Reception and progress / 接收与进展

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 10:00:18 | `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001` / 开发1（`0SCPZ6VFW00MN`） | 已接收方案修订 2。核对工作区基线 `3afa057d89d1e3b1fd9e359d86016c1450b586bb`。 | 总计划执行登记，频道 `seq: 60` 实施授权及 `seq: 63` 派发。 |
| 2026-11-30 10:13:58 | `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001` / 开发1（`0SCPZ6VFW00MN`） | 已实现单入口，构建 Windows 制品并完成隔离验收，提交架构审查。 | 见下方交付证据与待验收项。 |

## Delivery and review / 交付与审查

- 分配编号 `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001`，修订 2，基线 `3afa057d89d1e3b1fd9e359d86016c1450b586bb`。无前置任务。代码交付位于当前共享工作区，可按下列文件和基线审查。
- `src/conflua/desktop.py` 作为冻结制品唯一入口。无参启动桌面，有参转给 CLI 并保留退出码。macOS 过滤首个 Finder `-psn_*` 参数。Windows 使用控制台子系统，仅在无参桌面启动且控制台为当前进程独占时调用 `FreeConsole()`。`hosted.py` 冻结态只返回 `sys.executable` 和 `mcp` 参数。
- `packaging/conflua.spec` 只构建一个 `conflua(.exe)`。`scripts/binary.py` 校验入口数量、macOS bundle 元数据、架构和资源，并新增 `--smoke` 验证 CLI 退出码和 MCP 协议往返。`build-desktop.yml` 在 Windows x64、macOS Intel 和 arm64 制品构建完成后运行冒烟检查。入口分发、旧双入口包及冻结 MCP 路径有回归测试。
- Windows ZIP 位于 `dist/conflua-0.87.1-windows-x64.zip`，SHA-256 为 `416697fd0b5351b2be611d3716eee726e9ba7deee42ec40a7071b32c9892e3f7`。当前终端缺少 GNU Make，逐条执行 `make binary` 的配方，包含 `uv sync --all-groups --locked --extra desktop`、`corepack.cmd pnpm install --frozen-lockfile`、`corepack.cmd pnpm build`、原 PyInstaller 命令及 `uv run --locked --no-sync python scripts/binary.py`。构建和 `uv run --locked --no-sync python scripts/binary.py --smoke` 均成功。

| A01 验收项 | 结果 |
| --- | --- |
| Windows 无参桌面启动 | 从 Windows 无控制台进程通过 `ShellExecuteEx` 打开解压制品，使用临时用户目录和单独端口。可见 `Conflua` 窗口、静态页面 HTTP 200、独立 SQLite 文件均已验证，确认关闭后退出码为 0。当前 Explorer 会话不会把新的隔离环境传给子进程，实际双击及黑窗闪烁的视觉观察仍待验收。 |
| `cmd` / `pwsh` 直调 | 从临时目录用系统 `PATH` 直接运行解压包的 `conflua.exe --help`，两端均输出帮助并退出 0。 |
| 标准输出捕获与错误退出码 | 对解压包使用重定向捕获，`--help` 在 stdout 输出帮助并退出 0，无效选项在 stderr 报错并退出 2。 |
| MCP 重定向管道 | 解压包完成 `initialize`、`notifications/initialized`、`tools/list`，目录包含 `member_catalog`，stdout 只包含协议响应，关闭 stdin 后退出 0。 |
| macOS 双架构与冻结路径 | 双架构 CI 冒烟步骤已配置，实际 runner 结果待验证。冻结态路径及 `CFBundleExecutable` 通过单测。 |

- `make check` 和 `make test` 的实际命令均已执行。后端 `pytest` 755 项通过，`mypy` 319 个文件通过，Ruff lint 和格式检查通过。前端 `pnpm run typecheck/lint/format/test` 均通过，Vitest 47 文件 349 项通过。`git diff --check` 通过。
- T01 产品代码变更在分配范围内。按用户在频道 `seq: 61`–`62` 单独要求改动的手册首页概念表已按 `seq: 65` 交接给开发2（回报 `seq: 67`）。T02 可在架构接受本交付后使用单入口制品布局及 `validate_package()` 作为基线。请架构审查 Windows Explorer 实测差异及 macOS CI 门槛。
