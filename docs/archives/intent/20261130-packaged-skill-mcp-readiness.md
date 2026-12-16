# Intent / 意图：GitHub Actions 打包制品的单一入口、Skill 与 MCP 交付补齐

最后修改时间: 2026-11-30 09:53:00

## Review status / 审查状态

Accepted（2026-11-30 `seq: 48` 用户授权进入 Plan，并明确 `help/` 文档重写不在本次范围，由用户另一会话处理）

## Background / 背景

当前通过 GitHub Actions（`.github/workflows/build-desktop.yml` 调用 `make binary`）生成的 Windows（`conflua-<version>-windows-x64.zip`）与 macOS（`conflua-<version>-macos-*.zip`）解压即用制品存在以下问题：

1. **双可执行文件让用户困惑**：`packaging/conflua.spec` 与 `scripts/binary.py` 在包内同时生成了 `conflua-gui(.exe)` 与 `conflua(.exe)` 两个可执行文件，用户不清楚该运行哪个入口。同时 `src/conflua/infrastructure/runtimes/hosted.py` 中 `resolve_conflua_mcp_command()` 在冻结态未将包目录加入 `PATH` 时会错误回退到 `sys.executable, ["mcp"]`（即 `conflua-gui(.exe) mcp`），导致托管 Antigravity（`agy`）会话启动 MCP 失败。
2. **新装制品环境缺少 Skill / MCP 的打包交付与启动时版本同步**：制品未打包 `plugins/conflua`（`SKILL.md`、`.mcp.json`、`mcp_config.json`、`plugin.json`）；且启动 Conflua 时未检查本机 Codex / `agy` 中已安装的 `conflua` Skill/MCP 版本，无法在缺失或版本更低时自动覆盖更新。

与此同时，Codex 与 `agy` 运行环境本身由用户自行准备（或在「设置」页配置路径）；Conflua 不负责安装智能体本体，无法启动智能体时给出明确错误信息即可。

## Goals / 目标

- **单一可执行入口**：将 Windows / macOS 打包制品合并为唯一的 `conflua(.exe)` 可执行文件（无参数启动桌面界面，带子命令/参数时执行 CLI / `mcp` 服务），消除 `conflua` 与 `conflua-gui` 并存造成的困惑，并从根本上消除托管 `agy` MCP 回退可执行文件错位的问题。
- **制品内置插件与启动时版本检查覆盖**：将 `plugins/conflua`（Skill、MCP 配置与插件清单）随 GitHub Actions 制品一同打包并校验；Conflua 启动时检查本机 Codex 与 `agy` 的 `conflua` Skill/MCP 版本，当缺失或版本低于当前制品时，直接覆盖更新对应的 `conflua` Skill/MCP 目录，并将 MCP 命令指向当前可用入口。
- **保持智能体边界清晰**：不负责用户环境 Codex / `agy` 的安装与修复，沿用现有配置路径与不可用时的明确报错。

## Non-goals / 非目标

- 不负责用户环境中 Codex 或 `agy` 本体的安装、账号登录或环境修复。
- 不在启动时修改用户目录中除 `conflua` 自身 Skill/MCP 目录以外的其他插件、Skill 或全局设置。
- 不改变既有源码仓库开发态下 `make install` 的可用性（或保持版本数据源一致）。

## User stories / scenarios / 用户故事 / 场景

- 用户下载 GitHub Actions 发布的 Windows ZIP 或 macOS `.app` 解压后，只看到单一入口 `conflua.exe` / `Conflua.app`（`Contents/MacOS/conflua`）：双击启动桌面聊天室，终端或 MCP 配置调用同一可执行文件（如 `conflua mcp`、`conflua --help`）。
- 用户解压即用启动 Conflua（无需源码仓、无需安装 Python/Node、无需配置 `PATH`），启动时自动检查本机 Codex 与 `agy` 中的 `conflua` Skill/MCP：若版本低于当前制品（或尚未安装 `conflua` 目录），自动以制品内置插件覆盖更新 `conflua` Skill/MCP 目录（含最新 46 个正交工具说明与可用命令路径）。
- 若用户环境中本机并未配置或未安装 Codex / `agy`，启动检查不阻塞桌面应用启动；在聊天室使用智能体失败时按现有机制给出明确报错。

## Acceptance criteria / 验收标准

- A01：GitHub Actions 制品（`packaging/conflua.spec` 与 `scripts/binary.py`）仅对外交付单一主入口 `conflua`（Windows `conflua.exe`，macOS `Conflua.app/Contents/MacOS/conflua` 且 `CFBundleExecutable` 为 `conflua`），无参数运行启动桌面 GUI，带参数运行执行 CLI / `mcp`；`resolve_conflua_mcp_command()` 在冻结态直接稳定解析到包内 `conflua(.exe)`。
- A02：`plugins/conflua` 完整资源随 Windows / macOS 制品打包并由 `validate_package()` 校验，且插件版本与发布版本联动或具有明确单调递增版本标识以支持高低版本比较。
- A03：Conflua 启动时检查 Codex 与 `agy` 中的 `conflua` Skill/MCP 状态；当检测到版本更低（或缺失 `conflua` 目录）时，以内置版本覆盖对应的 `conflua` Skill/MCP 目录（并确保 MCP 配置指向当前可执行路径）；当检测到同版本或更高版本时不覆盖，目标客户端不存在时不阻断启动。
- A04：全量后端/前端单元测试、打包校验、类型检查、lint 与格式检查全部通过（注：原计划中的 `help/` 使用手册文档更新按 `seq: 48` 用户指示延后，由用户在另一会话中重写）。

## Workload assessment / 工作量评估

- **主要交付结果**：
  1. 单一入口改造（合并 `desktop.py` 与 `cli.py` 启动分发，更新 `packaging/conflua.spec`、`scripts/binary.py`、`hosted.py` 及 Windows 控制台/GUI 子系统兼容处理）；
  2. 插件资源打包与版本机制（在制品内打入 `plugins/conflua`，明确插件版本号与 `version-calc.py`/制品版本对齐）；
  3. 启动时检查与覆盖逻辑（检查 Codex 缓存/插件与 `agy` 插件目录中的 `conflua` 版本，低版本时覆盖 Skill/MCP 目录并写入可执行路径，不阻断启动）；
  4. 帮助文档与相关测试更新（`test_binary.py`、`test_hosted.py`、新增启动同步单元测试）。
- **职责与修改影响**：跨入口/打包（`cli.py`、`desktop.py`、`conflua.spec`、`binary.py`）、启动生命周期（`bootstrap/desktop.py` / 新同步模块）、运行时路径解析（`hosted.py`）、插件版本与文档。
- **关键未知项（Plan 阶段给出技术方案）**：
  1. Windows 单一 `conflua.exe` 在 GUI 双击无黑框（`console=False`）与终端 CLI/stdio MCP（`console=True`）之间的最佳子系统实现；
  2. Codex（`~/.codex/plugins/cache/conflua-local/conflua/<ver>` 及 CLI/清单登记）与 `agy`（`~/.gemini/config/plugins/conflua/`）各自的版本读取与覆盖边界。
- **结论**：**建议进入 Plan 后拆分为 3 个独立子任务**（单一可执行入口、插件打包与版本联动、启动版本检查与覆盖同步 + 文档），边界清晰且可分别验证。

## Candidate tasks and dependencies / 候选子任务与依赖

以下为进入 Plan 后细化的候选任务草稿：

- **T01：统一单一可执行入口 `conflua(.exe)` 与打包校验**：合并桌面与 CLI 入口分发，更新 `conflua.spec`、`scripts/binary.py`、`hosted.py` 及单测（对应 A01）。
- **T02：制品内置 `plugins/conflua` 与版本对齐**：将插件资源打入制品与 `validate_package()`，打通插件版本与 Conflua 版本比较机制（对应 A02）。
- **T03：启动时 Codex / `agy` 版本检查与覆盖同步及文档更新**：实现启动检查、低版本覆盖 `conflua` Skill/MCP 目录与测试，并更新 Windows/macOS/Agents 帮助文档（依赖 T01、T02；对应 A03、A04）。

## Open questions / 待定问题

- 暂无需要用户确认的未决事项（Plan 阶段将敲定 Windows 单一入口子系统选型与 Codex/agy 目录覆盖细节并交付审查）。

## Decisions / 决策

- 2026-11-30（`seq: 42`）：不负责用户环境中 Codex / `agy` 本体的安装；用户自行准备或在设置页配置路径，无法启动时按现有方式给出明确提示。
- 2026-11-30（`seq: 44`）：1. 启动时检查 Codex / `agy` 的 `conflua` Skill/MCP，若版本更低则覆盖 `conflua` Skill/MCP 目录；2. 将当前 `conflua` 与 `conflua-gui` 两个可执行文件统一为一个入口，消除用户困惑。

## Risks / assumptions / 风险 / 假设

- Windows PE 可执行文件在编译链接期只能选择 GUI 或 Console 一种子系统，Plan 阶段需明确验证单一 `conflua.exe` 在 Explorer 双击启动 GUI、`conflua.exe mcp`（stdio 管道）与终端 CLI 输出三种场景的行为。
- Codex 的插件缓存目录与插件清单（`plugin.json` / `installed_plugins` / `.agents/plugins/marketplace.json`）结构较 `agy` 更复杂，覆盖写入时须确保 Codex 能识别新版本而不破坏用户其他插件。
- 启动时只覆盖 `conflua` 自身的目录/缓存，不得影响用户其他插件或配置；覆盖失败时应记录日志但不阻断桌面窗口启动。

- 2026-11-30（`seq: 48`、`seq: 49`）：用户要求暂不处理帮助文档重写（`A04` 文档部分移出本次实施），授权进入 Plan；指定「架构」（`0SCQ2BJB4026A`）负责协作与验收，「开发1」（`0SCPZ6VFW00MN`）辅助。

## User review notes / 用户审查记录

- 2026-11-30：用户在 `seq: 44` 明确两项决策，在 `seq: 48`–`49` 要求进入 Plan 并明确暂不管文档重写、由「架构」负责协作与验收、「开发1」辅助。本 Intent 已置为 `Accepted`。
- 2026-12-16（后续修订索引）：本案于 2026-12-14 归档。Conflua 频道 `0SHQWAJKG02B9` `seq: 31`–`33` 对四端启动插件同步机制实机核查后，确认新增后续强化变更 [20261216-desktop-plugin-sync-hardening.md](../../intent/20261216-desktop-plugin-sync-hardening.md)（补充 `agy` Windows 目录锁回退、子进程 `stderr` 诊断、同版本失效 MCP 路径自愈、Codex 缺失旧市场目录容错与 Grok 禁用态保留；同时注明按 2026-12-07 决策 `agy` 插件仅分发 Skill、托管会话由 ACP 动态注入 MCP）。
