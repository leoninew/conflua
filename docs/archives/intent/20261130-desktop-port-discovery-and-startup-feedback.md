# Intent / 意图：桌面端启动错误提示、单实例锁与端口自动发现

最后修改时间: 2026-11-30 11:48:00

## Review status / 审查状态

Accepted

## Background / 背景

在 `485d125` 将桌面端与 CLI/MCP 合并为单一 `console=True` 可执行文件 `conflua(.exe)` 后，实测暴露两类阻断桌面用户体验的问题：

1. **启动失败“一闪而过、无任何弹窗”**：
   - `src/conflua/bootstrap/desktop.py` 中的 `_show_startup_error()` 仍按早先 `conflua-gui`（`console=False` 时 `sys.stderr is None`）的假设工作：当 `sys.stderr is not None` 时仅打印到 `stderr` 并在非 macOS frozen 环境下直接 `return`，跳过 `MessageBoxW`。
   - 单入口使用 `console=True` 后，若 Windows 宿主环境（如 Windows Terminal / `cmd` 等）导致 `src/conflua/desktop.py` 的 `_detach_private_console()` 未能将 `sys.stderr` 置为 `None`，绑定 `9081` 失败后会直接向即将关闭的控制台输出并退出，用户在界面上只看到“一闪而过”。
2. **默认端口 `9081` 被开发服务或外部程序占用时缺少自动顺延与发现**：
   - 开发服务（`conflua.server` / `make webapi`）使用项目自身前后端与数据目录（`./data/conflua.db`），默认监听 `9081`；安装版桌面端（`run_desktop`）基于用户数据目录（`user_data_root()`，即 `~/.conflua`）。两者数据目录相互独立，本应互不干扰，却都在启动时硬绑定 `9081`，导致开发服务或外部程序占用 `9081` 时安装版直接失败，必须手工改 `%USERPROFILE%\.conflua\.env`。
   - 若直接顺延端口而不做区分与透传，还会遇到三个问题：同一 `user_root`（`~/.conflua`）不能多开多个桌面端实例竞争同一 SQLite；`src/conflua/bootstrap/http.py` 第 130 行在 `LocalApiServer` 绑定前按静态 `configured.server.port` 向 `antigravity_adapter` 注入 `conflua_url`；且冻结态 `conflua.exe cli`/`conflua.exe mcp` 在未显式传入 `CONFLUA_URL` 时默认连接 `http://127.0.0.1:9081`。

用户在 `seq: 119` 与 `seq: 122` 明确：保持单一 `conflua(.exe)`（不加回 `conflua-gui.exe`）；开发服务保持固定端口不改，安装版桌面端基于 `user_root` 做单实例互斥 + 端口自动顺延 + 运行期发现；因端口可自动顺延，不再在设置页额外新增端口配置项。

## Goals / 目标

- 保持单一可执行文件 `conflua(.exe)` 架构（不重新引入 `conflua-gui.exe`），确保冻结态 GUI 启动路径发生任何未捕获启动异常时必然向用户展示原生错误弹窗（Windows `MessageBoxW` / macOS `NSAlert`）与清晰中英文提示及日志路径。
- 保持开发服务（`conflua.server`）与安装版/桌面端（`run_desktop`）隔离：开发服务无须端口顺延、也不占用 `~/.conflua` 锁；安装版基于 `user_root` 建立单实例互斥锁，防止多开多个安装版竞争同一 `~/.conflua` 数据目录与 Codex daemon，并在同目录已有健康桌面实例运行时弹窗展示其运行地址。
- 当当前 `user_root` 无活跃桌面实例、但首选端口（默认 `9081`）被开发服务或第三方程序占用时，桌面端自动顺延绑定本机空闲回环端口，向 `build_app` / `antigravity_adapter` 透传实际绑定端口，并在 `user_root` 维护运行期发现信息，使未显式指定 `--base-url` 与 `CONFLUA_URL` 的冻结态 `conflua.exe cli`/`conflua.exe mcp` 自动连接该实际端口。

## Non-goals / 非目标

- 不重新拆回 `conflua-gui.exe` 与 `conflua.exe` 双可执行文件架构。
- 不为“彻底消除 Windows `console=True` 启动瞬间的黑窗闪烁”引入额外桌面启动器或快捷方式外壳。
- 不为开发服务（`conflua.server`）添加端口顺延、单实例锁或 `~/.conflua` 运行期发现写入。
- 不在设置页新增端口配置 UI 或修改前端 Preferences 契约（`Q3` 已确认不做）。
- 不实现跨进程强制激活并置顶已打开的 PyWebView 窗口。
- 不修改 `help/` 文档，不执行 Git 提交、打标或发布。

## User stories / scenarios / 用户故事 / 场景

- **场景 1（开发服务或第三方软件占用 `9081`，首次启动安装版）**：本机已有开发服务（使用项目 `./data/conflua.db`）或其他软件占用 `9081`，用户双击 `conflua.exe`；当前 `~/.conflua` 无活跃桌面实例，桌面端自动顺延绑定空闲端口（如 `9082`）打开界面，并将实际端口写入 `~/.conflua` 运行期发现文件与受管运行时注入逻辑；外部通过安装版 `conflua.exe mcp`/`conflua.exe cli` 协作时自动连向 `9082`，与 `9081` 开发服务互不干扰。
- **场景 2（同一 `user_root` 重复启动安装版）**：`~/.conflua` 已有活跃桌面实例在运行，用户再次双击 `conflua.exe`；单实例保护拦截双开，弹出明确原生提示框告知当前桌面实例已运行的地址（如 `http://127.0.0.1:9082/static/`）与无需重复启动，不产生并发写库风险，也不再“一闪而过”。
- **场景 3（其他启动期致命错误）**：即使 Windows 宿主控制台使 `sys.stderr` 保持非空，冻结态 GUI 启动阶段抛出配置、静态资源、WebView 或数据库异常时，依然弹出包含人话说明与日志文件路径的原生 `MessageBoxW`。

## Acceptance criteria / 验收标准

- **A01（冻结态 GUI 报错必弹窗与单一入口保留）**：
  - 仍只构建单一 `conflua(.exe)`（无 `conflua-gui.exe`）；
  - 处于冻结态 GUI 启动路径时，无论 `sys.stderr` 是否为 `None`，启动异常均触发原生弹窗（Windows `MessageBoxW` / macOS `NSAlert`），常见实例重复/端口绑定失败具有清晰中英文说明与日志路径提示。
- **A02（`user_root` 单实例互斥与隔离边界）**：
  - `conflua.server` 开发服务行为不变，不占用 `user_root` 单实例锁或顺延端口；
  - 桌面端在同一 `user_root` 只允许运行一个实例；重复启动时识别同目录活跃实例并向用户弹出清晰原生提示框（含当前运行 URL），不触发 SQLite 并发冲突或闪退。
- **A03（桌面端端口自动顺延与运行期服务发现）**：
  - 当无同目录桌面实例占用 `user_root`、但首选端口被占用（`EADDRINUSE` / `WinError 10048`）时，桌面端自动顺延绑定可用 `127.0.0.1` 端口并将实际绑定 URL 透传至 `build_app` / `antigravity_adapter`；
  - 桌面端运行期间在 `user_root` 维护运行期发现信息（含服务地址与进程 PID，正常退出时清理，读取时做 PID 存活校验），使未显式指定 `--base-url` 与 `CONFLUA_URL` 的冻结态 `conflua.exe cli`/`conflua.exe mcp` 自动发现并使用该实际端口；显式 `--base-url` 与 `CONFLUA_URL` 仍优先，源码/开发态默认地址保持 `http://127.0.0.1:9081`。
  - 后端全量单测、静态检查与打包/冒烟（含隔离环境端口占用顺延与 `conflua.exe` CLI/MCP 自动发现验证）通过。

## Workload assessment / 工作量评估

- **主要交付结果**：仅 1 项内聚交付——桌面端运行期报错弹窗兜底、`user_root` 单实例锁、首选端口被占自动顺延、`http.py` 实际端口透传，以及冻结态 `conflua.exe` CLI/MCP 运行期服务发现。
- **职责与影响范围**：
  - 集中在 Python 后端/入口层：`src/conflua/desktop.py`、`src/conflua/bootstrap/desktop.py`、`src/conflua/bootstrap/desktop_messages.py`、`src/conflua/bootstrap/http.py`、`src/conflua/interfaces/cli.py`，以及少量新增独立辅助模块（如单实例锁/运行期发现文件工具）；不改前端 UI、不改 `conflua.spec` 构建产物结构、不改 `conflua.server`。
- **关键未知项与风险**：
  - Windows 文件锁（如 `msvcrt.locking` 或独占锁文件）与 POSIX 文件锁（`fcntl.flock`）跨平台实现与异常退出残留清理；
  - 冻结态 CLI/MCP 读取运行期发现文件时，若发现文件残留（进程已死）需要快速忽略并回退默认值，避免误连或长等待。
- **拆分依据**：由于 `Q3`（设置页端口配置）已取消，整个变更加减范围完全收口在桌面启动生命周期与冻结态 CLI/MCP 默认地址解析这一组紧密耦合的契约上，没有前端/后端拆开交付的必要；保持单任务不建立子任务 task 文档。
- **结论**：保持单任务（不拆分 task，进入 Plan 后直接用单份计划文档统筹）。

## Candidate tasks and dependencies / 候选子任务与依赖

不适用（单任务实施）。

## Open questions / 待定问题

- 暂无需要用户确认的未决事项（`Q1`–`Q3` 已在 `seq: 122` 确认完毕）。

## Decisions / 决策

- `seq: 119`：采用方案 B，且不恢复 `conflua-gui.exe`，保持单一 `conflua(.exe)` 入口。
- `seq: 122`：
  - `Q1` 确认：同 `user_root` 已有实例运行时弹窗提示当前运行 URL（不另起第二实例）；
  - `Q2` 明确边界：开发服务（`conflua.server`）使用项目自有前后端与数据目录，不做端口顺延也不与安装版共享单实例锁；端口顺延与发现仅是安装版/桌面端基于 `user_root` 检查并修复默认端口的行为；
  - `Q3` 取消：因端口可自动顺延且与开发服务互不干扰，不在设置页新增端口配置项。

## Risks / assumptions / 风险 / 假设

- Windows 保持单一 `console=True` 可执行文件的前提下，双击启动瞬间仍会有操作系统层面的短暂控制台窗口闪现（直至 `_detach_private_console()` 执行），本意图仅保证不静默吞掉启动失败弹窗、且自动解决 `9081` 端口占用问题。
- 若桌面端异常强杀导致锁或运行期发现文件残留，需通过 OS 文件锁自动释放及发现文件 PID 存活核验兜底。
- 外部早已启动且在启动时固化了不同 `CONFLUA_URL` 的旧会话不会热切换端口；仅新建或未固定 `CONFLUA_URL` 的冻结态 `conflua.exe` CLI/MCP 会话会自动发现桌面端最新端口。

## User review notes / 用户审查记录

- `seq: 122`：用户确认 Q1、明确 Q2（开发服务与安装版隔离，安装版基于 `user_root` 做单实例与端口顺延）、取消 Q3（不做设置页端口配置）。
- `seq: 125`：用户接受意图并授权自行推进 Plan 与 Implementation（“接受，自行实现”）。
