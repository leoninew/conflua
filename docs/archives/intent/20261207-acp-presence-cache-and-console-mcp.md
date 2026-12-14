# Intent / 意图：消除 ACP 轮询进程风暴、Windows 无头 MCP 弹窗与 `agy` 重复 MCP 拉起

最后修改时间: 2026-12-07 15:56:30

## Review status / 审查状态

Accepted（依据 2026-12-07 频道 `#82` 现场报错、`#83` 诊断报告与 `#85` 用户指令「`$conflua:specflow 记录任务 $conflua:lead 推进修复`」直接推进）。

## Background / 背景

2026-12-07 使用桌面端打包产物（`D:\SourceCodes\mywork\conflua\dist\conflua\conflua.exe`）期间，桌面弹出 PyInstaller 原生阻塞错误框：

> `Failed to load Python DLL 'D:\SourceCodes\mywork\conflua\dist\conflua\_internal\python312.dll'.`
> `LoadLibrary: The paging file is too small for this operation to complete.`（Win32 `1455` / `ERROR_COMMITMENT_LIMIT`）

现场排查证实本机 64 GB 物理内存空闲约 40 GB、开机后全局 `CommitPeak` 仅 32.58 GB / 67.76 GB，并非系统内存耗尽，而是由以下 3 个 Conflua 工程缺陷叠加引发：

1. **后台 5 秒在线状态轮询引发 `agy.exe` / `conflua.exe mcp` 启停风暴**：
   - `MemberService.refresh_presence()` 默认每 5 秒轮询一次（`src/conflua/application/config.py:28`）。
   - `AcpRuntimeAdapter.inspect_sessions()`（`src/conflua/infrastructure/acp/adapter.py:440-483`）在发现任意绑定会话不在当前进程 `self._workers`（即离线）时，每次都会调用 `self._list_summaries(None)` → `self._metadata_rpc()` **冷启全新 `agy.exe acp --stdio` 进程**，查询 `session/list` 后 2–4 秒内调用 `rpc.close()` 终止。
   - 现场 `C:\Users\leon\.gemini\antigravity-cli\log` 单日已生成 **2,666** 份 `acp-server-*.log`（每小时 350–400 次，历史累计 25,664 份 / 310.5 MB），短命 `agy.exe` 启动期间同步拉起 MCP 子进程并在数秒后被强行取消，造成高频冷启与中途强杀竞争。
2. **`console=False` GUI 主程序被直接复用为无头 MCP 子进程**：
   - 依据 `docs/intent/20261130-windows-zero-flash-cli-shim.md`，`packaging/conflua.spec` 将 `conflua.exe` 构建为 `console=False`（`IMAGE_SUBSYSTEM_WINDOWS_GUI`）以消除双击黑窗闪烁，并禁止在包顶层恢复第二份面向用户的 `.exe`。
   - 但 `hosted.py` 与 `plugin_sync.py` 在 Windows 冻结态直接用 `conflua.exe mcp` 启动后台 MCP 子进程；PyInstaller `console=False` 引导器遇到任意 DLL 加载失败均会弹出阻塞式原生 `MessageBoxW`。
3. **`agy` 会话双开 `conflua.exe mcp`，且插件侧实例缺少会话身份**：
   - `AntigravityDialect.build_resume_params()` 已为每个托管 `agy` 会话注入带 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL` 的 Eager `# conflua` MCP；而 `plugins/conflua/mcp_config.json` 又使每个 `agy.exe`（含短命探测进程）额外拉起一个 Lazy `# conflua_conflua` 进程（每进程约 90 MB WS / 67 MB Commit）。
   - 实测 `agy` 不会向插件 MCP 传入 `ANTIGRAVITY_CONVERSATION_ID` 或 `meta.conversationId`，调用 `# conflua_conflua` 的会话态工具直接报 `session_required`，在托管与探测场景下均属无效冗余开销。

## Goals / 目标

- **消除 ACP 后台轮询进程风暴**：为 `AcpRuntimeAdapter` 的离线会话摘要查询引入 TTL 缓存与并发合并（single-flight），保持存活 worker 实时状态（`available` / `busy`）零延迟，同时将离线会话的后台 `session/list` 冷启频次从每 5–10 秒降为每 5 分钟至多 1 次，且不破坏显式刷新与生命周期操作的权威性。
- **消除 Windows 后台 MCP/CLI 的 GUI 错误弹窗且保持顶层单一用户入口**：在 Windows 打包产物 `_internal/` 目录内置 `console=True`（`IMAGE_SUBSYSTEM_WINDOWS_CUI`）的 `conflua-cli.exe`（顶层 `dist/conflua/` 仍仅保留 `conflua.exe` 与 `conflua.com`），将冻结态 MCP 调用、插件同步 MCP 路径与 `conflua.com` 有参 CLI 转发统一指向 `_internal/conflua-cli.exe`。
- **消除 `agy` 中无效的重复 `conflua_conflua` MCP 进程**：移除 `plugins/conflua/mcp_config.json` 及相关打包/同步校验依赖，保留 `plugin.json`、`skills/` 与供 Codex/Claude/Grok 使用的 `.mcp.json`，确保托管 `agy` 会话仅拉起单一有效 `# conflua` MCP，短命 `agy` 探测不再拉起 `conflua` MCP。

## Non-goals / 非目标

- 不在 Windows 包顶层目录新增面向用户的第二份 `.exe`（严格遵守 `20261130-windows-zero-flash-cli-shim.md` 与 `20261130-packaged-skill-mcp-readiness.md` 的单一顶层入口约束）。
- 不修改 macOS `.app` 包结构与启动逻辑。
- 不修改数据库 Schema、前端代码（`web/`）、Android 客户端（`mobile/`）或 Go Gate（`gate/`）。
- 不自动删除用户本机 `~/.gemini/antigravity-cli/log` 历史日志或修改 Windows 系统虚拟内存设置。
- 不在验收阶段覆盖当前正在运行的 `dist/conflua/` 目录，不自动执行 Git 提交或推送。

## User stories / scenarios / 用户故事 / 场景

- **场景 1（离线 Antigravity 成员长期驻留频道）**：Conflua 桌面端启动并存在离线 Antigravity 成员，首次巡检将其准确标记为 `offline` 后，后续数分钟内的每 5 秒 presence 轮询全部命中缓存，不再持续冷启/强杀 `agy.exe`；存活 worker 发起/结束对话仍实时更新 `busy`/`available`。
- **场景 2（显式刷新或恢复离线成员）**：用户打开「绑定已有会话」列表（`list_sessions`）或点击单成员「恢复」/「关闭会话」（`resume_session` / `close_session`），仍向底层 ACP 发起权威查询并刷新缓存，不会静默复活已删除会话。
- **场景 3（Windows 冻结态后台启动 MCP / CLI）**：宿主运行 `dist/conflua/_internal/conflua-cli.exe mcp`（或用户终端执行 `conflua --help` 经 `conflua.com` 转发），以 `SUBSYSTEM:CONSOLE` 运行，标准流与退出码正常，即使底层引导器发生加载失败也仅输出 stderr 并以非零退出，绝不弹出阻塞式 Windows GUI 弹窗；无参双击 `conflua.exe` 保持 `SUBSYSTEM:WINDOWS` 零黑窗闪烁。
- **场景 4（Antigravity 插件加载与托管会话）**：安装/校验 `plugins/conflua` 后，`agy` 正常加载 `conflua` / `lead` / `specflow` 技能；Conflua 托管的 `agy` 会话仅启动 1 个携带 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL` 的 `conflua` MCP 进程，不再额外拉起失效的 `conflua_conflua`。

## Acceptance criteria / 验收标准

- **A01（ACP 离线摘要 TTL 缓存与并发收敛）**：`AcpRuntimeAdapter` 引入默认 `300.0` 秒（可配置）的离线会话全量摘要缓存与单飞锁；`inspect_sessions()` 对存活 worker 实时返回 `worker.snapshot()`，对离线会话在缓存有效期内零进程冷启，仅在首次或 TTL 过期时合并执行一次 `_list_summaries(None)`；`find_session()` / `inspect()` 在离线且缓存有效时复用缓存；`list_sessions()`、`resume_session()`、`close_session()` 保持权威查询并在 `create_session()` / `close_session()` 后正确更新或失效缓存。单测覆盖缓存命中、TTL 过期刷新、并发合并、生命周期更新/失效及取消短路。
- **A02（Windows 内置控制台入口 `_internal/conflua-cli.exe`）**：`packaging/conflua.spec` 在 Windows 额外构建 `console=True`、`contents_directory="."` 的 `conflua-cli.exe` 并收入 `_internal/conflua-cli.exe`（顶层仍仅允许 `conflua.exe` 与 `conflua.com`）；新增共享解析函数使冻结态 `hosted.py`、`plugin_sync.py` 在 Windows 优先解析到 `_internal/conflua-cli.exe`（缺失时回退当前可执行文件）；`packaging/conflua_com.cs` 有参时优先转发 `_internal/conflua-cli.exe`、无参仍启动 `conflua.exe`；`scripts/binary.py` 校验 `_internal/conflua-cli.exe` 存在性及 PE 子系统类型（`conflua.exe` 为 GUI `2`，`_internal/conflua-cli.exe` 为 CUI `3`），并对 `conflua-cli.exe` 执行 CLI 与 stdio MCP 冒烟检查（支持传入 `--package` 或隔离目录验证）。
- **A03（移除 `plugins/conflua/mcp_config.json` 消除 `agy` 双开）**：删除 `plugins/conflua/mcp_config.json`，同步更新 `src/conflua/bootstrap/plugin_sync.py`、`scripts/binary.py`、`scripts/refresh_plugin.py`、`tests/unit/packaging/test_binary.py` 与 `tests/unit/bootstrap/test_plugin_sync.py`；保留 `.mcp.json`、`plugin.json`、`.codex-plugin/plugin.json`、`.claude-plugin/plugin.json` 与全部 `skills/`，`agy plugin validate` 对更新后的插件目录通过。
- **A04（全套质量门禁与隔离实机打包冒烟）**：后端 `mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest` 与 `git diff --check` 全绿；在隔离目录（不触碰运行中的 `dist/conflua`）实测 Windows PyInstaller 打包、PE 子系统核验、`conflua-cli.exe` CLI & stdio MCP 冒烟、`conflua.com` 转发与 `agy plugin validate`，验收报告落盘 `docs/verification/20261207-acp-presence-cache-and-console-mcp.md`。

## Workload assessment / 工作量评估

- **主要交付结果**：聚焦 Python 后端运行时、Windows 打包与插件配置三处内聚变更，不涉及前端、Android、Go Gate 或数据库迁移。
- **任务拆分结论**：拆分为 1 个实现任务（`T01`）+ 1 个独立代码审查（`R01`）+ 1 个独立验收任务（`T02`），串行闭环，避免多人在打包脚本与测试文件上冲突。

## Candidate tasks and dependencies / 候选子任务与依赖

- **T01（后端与打包实现：ACP 摘要缓存、Windows 内置控制台入口与 `agy` 插件去重）**：覆盖 `A01`、`A02`、`A03` 及对应单元测试。依赖：无。
- **R01（独立代码与打包安全审查）**：对照 `A01`–`A03` 及既有架构不变量（`20261129`、`20261130`）执行只读审查。依赖：`T01`。
- **T02（独立全量测试与隔离实机打包验收）**：覆盖 `A04`，产出 `docs/verification/20261207-acp-presence-cache-and-console-mcp.md`。依赖：`R01`。

## Decisions / 决策

- 2026-12-07（`#85`）：用户确认按 `#83` 诊断的 3 项方案立即通过 SpecFlow 记录任务并以 Lead 流程推进修复。
- 2026-12-07（架构设计）：为严守 `20261130` 顶层单一用户入口约定，将新增的 `console=True` 入口内置于 `_internal/conflua-cli.exe`（利用 PyInstaller `contents_directory="."` 共享同目录 DLL 与 `resources/`），不在顶层 `dist/conflua/` 增加第二份 `.exe`。
- 2026-12-07（架构设计）：实测证实 `agy` 不向插件 `mcp_config.json` 注入会话 ID（`conflua_conflua` 调用会话工具报 `session_required`），而托管 `agy` 已通过 ACP `session/resume` 注入携带 `CONFLUA_SESSION_ID` 的 `# conflua`，故直接移除 `plugins/conflua/mcp_config.json`。

## Risks / assumptions / 风险 / 假设

- **运行中 `dist/conflua` 文件锁风险**：用户本机桌面端及当前协作会话正运行于 `D:\SourceCodes\mywork\conflua\dist\conflua\conflua.exe`，验收打包严禁直接写入 `dist/conflua`，必须使用隔离 `--distpath`（如 `build/verify-dist`）验证并在结束后清理。
- **已有同版本插件路径缓存**：本机已安装的 `0.128.3` 插件在版本未递增前不会被启动时的 `plugin_sync` 自动覆盖；代码修复后需在下一发布版本或通过本地重装插件生效（本次不擅自改动版本号或篡改用户主目录正在运行中的插件，以免影响当前协作会话）。
- **离线会话标题/删除外部变更延迟**：TTL 设为 300 秒后，外部删除或重命名离线 ACP 会话在后台巡检中最多延迟 5 分钟反映；显式刷新列表或点击恢复仍即时查询，可接受。
