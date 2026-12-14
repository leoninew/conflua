# Intent / 意图：Windows 无黑窗闪动 GUI 与同步 CLI 转发垫片

最后修改时间: 2026-11-30 12:58:00

## Review status / 审查状态

Accepted

## Background / 背景

在 `485d125` 合并 `conflua-gui.exe` 与 `conflua.exe` 为单一 `console=True`（`SUBSYSTEM:CONSOLE`）可执行文件后，Windows 下无参双击启动 `conflua.exe` 仍会在操作系统内核加载阶段立即打开控制台窗口，直到 `src/conflua/desktop.py` 的 `_detach_private_console()` 调用 `FreeConsole()` 才关闭，造成约 200–400ms 的明显黑窗闪动。

在 `seq: 134`–`seq: 140` 讨论中，用户要求保留“**不恢复第二份 `conflua-gui.exe` PyInstaller 包**”的原则，在记录全部 4 类评估方案的基础上选定 **方案 2**：将主程序 `conflua.exe` 设为 `console=False`（`SUBSYSTEM:WINDOWS`），同时在同目录构建一个极薄的原生 `conflua.com` 控制台转发垫片，兼顾 Windows 资源管理器双击零黑窗与终端 CLI 同步可用。

## Evaluated options / 四类备选方案评估记录

1. **方案 1：仅留单文件 `conflua.exe` 改 `console=False` + CLI 时 `AttachConsole`**
   - 优点：彻底消除 GUI 启动黑窗，单一文件；父进程重定向管道（如 `conflua.exe mcp`）在继承有效标准句柄时可正常通信。
   - 缺点：Windows `cmd.exe` 等交互终端运行 `SUBSYSTEM:WINDOWS` 进程时**不会同步等待退出**，提示符立即返回并与输出交错，`%ERRORLEVEL%` 不可靠。
2. **方案 2（已选定）：`conflua.exe`（`console=False`）+ 极薄 `conflua.com` 原生 CLI 转发垫片**
   - 原理：利用 Windows `PATHEXT` 默认 `.COM` 优先于 `.EXE` 的机制（如 Visual Studio `devenv.com`/`devenv.exe`）。
   - 优点：双击 `conflua.exe` **零黑窗闪动**；宿主调用 `conflua.exe mcp` 走管道重定向无需黑窗；终端输入 `conflua ...` 自动命中几十 KB 的 `conflua.com` 控制台垫片，同步等待并透传标准流与退出码；无需恢复第二套 PyInstaller GUI 可执行文件。
   - 代价：同目录增加一个极小的 `conflua.com` shim 文件；显式输入带后缀的 `conflua.exe --help` 仍属 GUI 子系统等待语义（输入 `conflua` 则完全同步）；Windows 构建流程需编译该 C#/.NET shim。
3. **方案 3：保持现状单 `conflua.exe`（`console=True`）**
   - 优点：绝对单文件，所有终端和管道行为 100% 原生可靠。
   - 缺点：无法消除 Windows PE 加载阶段的控制台黑窗闪烁；即使自研修改 PyInstaller C bootloader 在加载 Python 前立刻 `FreeConsole()`，仍存在约 ~30ms 闪烁且维护成本极高。
4. **方案 4：仅通过安装器或 `.lnk` 快捷方式设置隐藏/最小化窗口**
   - 缺点：仅覆盖快捷方式入口，便携 ZIP 解压后直接双击 `conflua.exe` 依然黑窗闪烁。

## Goals / 目标

- Windows 桌面打包产物 `conflua.exe` 切换为 `console=False`（`IMAGE_SUBSYSTEM_WINDOWS_GUI`），实现无参启动桌面 GUI 彻底零黑窗闪烁；不恢复 `conflua-gui.exe`。
- 在同目录构建极薄原生 `conflua.com` 控制台转发垫片，确保终端调用 `conflua` CLI 同步等待、完整继承标准流与精确退出码，并兼容交互式无重定向终端（通过按需附着父控制台）与管道重定向（含 `conflua.exe mcp` stdio JSON-RPC）。
- 打包校验与冒烟检查（`scripts/binary.py` 与 CI）同时验证 `conflua.exe` 与 Windows `conflua.com`。
- 消除桌面窗口首屏“先白、再闪再白、再出界面”现象：窗口在页面就绪前保持隐藏并匹配初始底色，前端不再因异步拉取 `/api/preferences` 而阻塞首屏挂载，并缓存上次主题/语言避免首帧亮暗跳变。

## Non-goals / 非目标

- 不重新构建第二套 PyInstaller GUI 可执行文件（`conflua-gui.exe`）。
- 不修改 macOS `.app` 包结构与启动路由（macOS 本无 Windows 控制台闪烁问题）。
- 不修改 `help/` 文档，不自动执行 Git 提交或推送。

## User stories / scenarios / 用户故事 / 场景

- **场景 1（双击启动桌面 GUI）**：用户在 Windows 资源管理器双击 `conflua.exe`，直接打开 Conflua 桌面窗口，无任何黑色控制台窗口闪现。
- **场景 2（终端交互执行 `conflua` CLI）**：用户在 `cmd.exe` 或 `pwsh` 中输入 `conflua --help` 或 `conflua -o json room list`，`PATHEXT` 命中同目录 `conflua.com`，同步输出 stdout/stderr、完整保留引号与中文编码并返回准确退出码。
- **场景 3（宿主/管道调用 MCP 或 CLI）**：Codex / Antigravity 或 CI 脚本以管道重定向直接启动 `conflua.exe mcp` 或 `conflua.exe --help`，不弹窗、无多余控制台、JSON-RPC stdio 与退出码完全正常。

## Acceptance criteria / 验收标准

- **A01（`console=False` 零闪窗桌面端）**：`packaging/conflua.spec` 在 Windows 将 `conflua.exe` 构建为 `console=False`；无参启动时无控制台窗口创建（`GetConsoleWindow() == 0`），GUI 窗口与冻结态报错弹窗正常显示。
- **A02（`conflua.com` CLI 垫片与标准流支持）**：Windows 打包产物包含 `conflua.com`（且禁止 `conflua-gui.exe` 等无关可执行文件）；`src/conflua/desktop.py` 在 Windows 冻结态 CLI 路径下，对已继承管道保持透传、对缺失流的交互控制台按需附着父控制台；`scripts/binary.py --smoke` 验证 `conflua.exe`（CLI + stdio MCP）与 `conflua.com`（CLI）均通过。
- **A03（测试与真实验证）**：前后端/Python 全套质量门禁与单测通过；实际重打包并在 Windows 实测无参 `conflua.exe` 零控制台窗口、`conflua.com`（及交互 `cmd.exe`）CLI 同步输出与退出码、`conflua.exe mcp` stdio 握手。
- **A04（首屏去白屏与显窗同步）**：`desktop.py` 依据偏好/配置设置匹配 `background_color`（而非 `#FFFFFF`）并传入 `hidden=True`，待 `window.events.loaded` 触发（含超时兜底）后再调用 `window.show()`；前端 `index.html`、`preferences` store 与 `main.ts` 缓存上次主题/语言且非阻塞挂载 `#app`，重编 `web/dist` 与桌面包后单测与启动体验验证通过。

## Workload assessment / 工作量评估

- **主要交付结果**：仅 1 项内聚打包与入口改动——新增 `packaging/conflua_com.cs` 垫片源码、`conflua.spec` 切换 `console=False`、`desktop.py` 改为按需附着父控制台、`scripts/binary.py` 编译并校验 `conflua.com` 与更新单测。
- **职责与影响范围**：局限于 `packaging/`、`scripts/binary.py`、`src/conflua/desktop.py` 及相关打包/入口单测，不触及业务领域层、HTTP、数据库或前端代码。
- **结论**：保持单任务（不拆分 task）。

## Candidate tasks and dependencies / 候选子任务与依赖

不适用（单任务实施）。

## Open questions / 待定问题

- 暂无需要用户确认的未决事项（`seq: 140` 已明确选定方案 2 并授权记录后立即实施）。

## Decisions / 决策

- `seq: 140`：选定 **方案 2**（`conflua.exe` `console=False` + `conflua.com` CLI 垫片），记录 4 类方案评估结果后直接推进 Plan 与 Implementation。

## Risks / assumptions / 风险 / 假设

- `packaging/conflua_com.cs` 使用 Windows OS 自带的 `.NET Framework 4.x` `csc.exe` 编译（`C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe`），已在本地实测可用且 GitHub Actions `windows-latest` 均预装；若未来精简版 Windows 容器缺失 `.NET Framework 4.x`，需额外提供 C 编译器回退。
- 显式携带 `.exe` 后缀在交互式 `cmd.exe` 中执行 `conflua.exe --help` 仍受 Windows `SUBSYSTEM:WINDOWS` 异步等待规则限制，推荐 CLI 用户省略后缀直接执行 `conflua`。

## User review notes / 用户审查记录

- `seq: 140`：用户确认采用方案 2、要求将 4 类方案记录在文档中并授权进入 Plan 与 Implementation。
- `seq: 149`：用户授权在当前任务上继续调整（纳入首屏去白屏/显窗同步优化 A04，不另行立项）。
