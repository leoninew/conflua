# Intent / 意图：macos-desktop-shell-env

最后修改时间: 2026-12-12 11:10:43

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 场景：在 macOS 上通过 Finder / Dock / Spotlight 启动打包构建的桌面应用 `Conflua.app`，打开智能体设置或拉取模型列表（如 `GET /api/session/models`），启动 `codex` / `claude` / `grok` / `agy` CLI 及后台插件同步。
- 问题：
  1. macOS LaunchServices 启动 `.app` 时仅提供极简默认环境 `PATH=/usr/bin:/bin:/usr/sbin:/sbin`，不会执行 `~/.zprofile` / `~/.zshrc` 等登录或交互式 Shell 初始化脚本。
  2. 通过 `vfox`、`nvm`、`Homebrew`、`volta`、`~/.local/bin`、`~/.grok/bin`、`~/.gemini/antigravity/bin` 等方式安装的 `codex`、`claude`、`grok`、`agy` 及其依赖的 `node`（如 `codex` / `claude` 头部为 `#!/usr/bin/env node`）均无法找到，触发 `[Errno 2] No such file or directory: 'codex'`（前端提示“无法启动 Codex CLI，请检查 Conflua 服务进程的 PATH...”）。
  3. 排查四个运行时一致性时发现：`resolve_claude_command` 已包含 `~/.local/bin/claude` 回退，`plugin_sync.py` 已包含 `~/.local/bin/claude` 与 `~/.grok/bin/grok` 回退，但 `resolve_acp_command`（服务 `grok` 与 `agy`）缺少 `~/.grok/bin/grok`、`~/.gemini/antigravity/bin/agy` 及 macOS `~/Library/Application Support/Antigravity/bin/agy` 回退；同时 `grok/driver.py` 与 `antigravity/dialect.py` 的 `load_cli_models` 未传入 `stdin=subprocess.DEVNULL`。
- 目标：在冻结的 macOS 桌面进程启动时安全补全用户登录 Shell 的 `PATH` 与缺失环境变量，并补齐 `grok` / `agy` 的常见用户安装路径回退与 `stdin=DEVNULL` 防护，使四大智能体 CLI 与插件同步在 macOS 桌面制品中开箱可用。

## Scope / 范围

- 包含：
  - 新增 `src/conflua/bootstrap/shell_env.py`，实现 macOS 登录 Shell 环境补全、智能 `PATH` 合并、常见目录回退与安全环境变量过滤。
  - 在 `src/conflua/bootstrap/desktop.py` 的 `run_desktop()` 中对冻结的 macOS 进程执行环境补全。
  - 在 `src/conflua/infrastructure/acp/rpc.py` 的 `resolve_acp_command` 中为 `grok` 和 `agy` 补充用户级安装目录回退。
  - 在 `src/conflua/infrastructure/grok/driver.py` 与 `src/conflua/infrastructure/antigravity/dialect.py` 的 `load_cli_models` 中显式设置 `stdin=subprocess.DEVNULL`。
  - 补充对应单元测试并重新构建、冒烟验证 macOS 桌面制品。
- 不包含：
  - 不修改 CLI/MCP 子命令入口（避免给 `conflua mcp` 等高频短命令增加子 Shell 启动延迟）。
  - 不修改前端页面、配置结构、依赖锁或 Windows/Linux 运行行为。

## Acceptance criteria / 验收标准

- A01：macOS 桌面环境补全在 `PATH` 仅为系统默认路径（`/usr/bin:/bin:/usr/sbin:/sbin`）时以用户登录 Shell `PATH` 优先合并；当已有自定义 `PATH` 时保留既有顺序在前并追加缺失项；探针按 `-lic` → `-lc` 回退，失败时仍补充已存在的常见目录（含 `/opt/homebrew/bin`、`/usr/local/bin`、`~/.local/bin`、`~/.grok/bin`、`~/.gemini/antigravity/bin`、`~/Library/Application Support/Antigravity/bin`）；仅导入缺失的非临时环境变量并过滤 `CONFLUA_*`、`DYLD_*`、`PYINSTALLER_*`、`_*` 等变量。
- A02：`run_desktop()` 仅在 `sys.platform == "darwin"` 且 `sys.frozen` 为真时、位于 `configure_logging()` 之后且 `LocalApiServer` / `start_plugin_sync` 之前调用 `hydrate_macos_shell_environment()`。
- A03：`codex`、`claude`、`grok`、`agy` 四个运行时均继承补全后的 `os.environ`（含 `PATH` 与 `node`）；`resolve_acp_command` 在 `PATH` 未命中时为 `grok`（`~/.grok/bin/grok`）与 `agy`（`~/.gemini/antigravity/bin/agy` 及 macOS `~/Library/Application Support/Antigravity/bin/agy`）提供用户目录回退；`grok` 与 `antigravity` 的模型列表查询均传 `stdin=subprocess.DEVNULL`。
- A04：全量后端静态检查、单元测试、macOS 打包与 `--smoke` 通过，且在模拟 LaunchServices 极简环境（`PATH=/usr/bin:/bin:/usr/sbin:/sbin`）下补全后能成功定位并运行本机 `codex` 与 `claude`。

## Workload and decomposition / 工作量与拆分

- 变更聚焦于桌面启动环境补全模块及 ACP CLI 解析/模型探针的小范围对齐，无跨端依赖，采用单一计划（不拆分子任务）。

## Questions and decisions / 未决问题与决定

- 为什么选择 `-lic` 优先再回退 `-lc`，而非仅用 `-lc`？
  - 决定：macOS 用户普遍在 `~/.zshrc`（交互式 Shell）中初始化 `vfox`、`nvm`、`fnm`、`volta`、`mise` 等工具链，仅用 `-lc` 会遗漏这些目录；同时通过 `start_new_session=True`、`stdin=DEVNULL`、起止标记与 5s 超时规避交互式噪音与阻塞，失败自动回退 `-lc` 及静态常见目录。
- 是否覆盖进程已有环境变量或导入 `CONFLUA_*`？
  - 决定：否。已有环境变量一律不覆盖；跳过 `CONFLUA_*`、`PYINSTALLER_*`、`DYLD_*`、`LD_*`、`_*` 及 Shell 内部变量，防止开发环境配置误干扰桌面成品。

## Risks and review / 风险与审查记录

- 授权与确认来源：用户在主会话反馈 `req_7c607037aef2427ebac5ab85b07317c4` 无法启动 Codex CLI，并要求检查 `claude`/`grok`/`agy` 同类问题并补齐 SpecFlow 任务记录。
- 剩余风险：若用户 `.zshrc` 存在耗时超过 5 秒的重初始化，首次启动将回退至 `-lc` 与静态目录；本机未安装 `grok` 与 `agy` 可执行文件，该两项回退路径已由单元测试覆盖，实机验证需在安装对应 CLI 的环境进行。
