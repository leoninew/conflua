# Plan / 计划：agent-install-assistant

最后修改时间: 2026-12-17 09:42:00

## Review status / 审查状态

Accepted（依据 2026-12-17 Conflua 频道 `0SJ620RDC01VH` `seq: 5` 用户指令「按需拉起agy+neon成员协作，统筹协作验收 $conflua:lead」）

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261217-agent-install-assistant.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`
- 仓库基线：`ac95ef29`（分支 `conflua/1217-2`，工作区 `D:/SourceCodes/mywork/conflua-1217-2`）

## Technical decisions / 技术设计与决策

### 1. 后端架构分层与核心能力（`T01`）

#### 1.1 四端官方原生安装白名单目录（`src/conflua/infrastructure/agent_setup/catalog.py`）
将全部官方安装与登录元数据收敛在后端单一静态白名单中（**严禁接收前端传入 URL、命令或参数**）：

| Runtime | 默认命令 | Windows 推荐原生命令（PowerShell，免 Node） | macOS / Linux 推荐原生命令（Shell，免 Node） | 官方来源域名 | 常见原生安装目录（用于探测与运行时回退） | 备选命令（展示用） | 登录 / 校验命令 | 官方文档 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `codex` | `codex` | `powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 \| iex"` | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | `chatgpt.com` | Win: `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe`、`%USERPROFILE%\.codex\bin\codex.exe`；POSIX: `~/.local/bin/codex`、`~/.codex/bin/codex` | `npm install -g @openai/codex`（需 Node.js）；macOS 另含 `brew install --cask codex` | `codex login` / `codex login status` | `https://developers.openai.com/codex/cli/` |
| `antigravity` | `agy` | `irm https://antigravity.google/cli/install.ps1 \| iex` | `curl -fsSL https://antigravity.google/cli/install.sh \| bash` | `antigravity.google` | Win: `%LOCALAPPDATA%\agy\bin\agy.exe`、`%USERPROFILE%\.gemini\antigravity\bin\agy.exe`；macOS: `~/.local/bin/agy`、`~/.gemini/antigravity/bin/agy`、`~/Library/Application Support/Antigravity/bin/agy`；Linux: `~/.local/bin/agy`、`~/.gemini/antigravity/bin/agy` | 无（仅官方原生安装器） | `agy` / `agy --version` | `https://antigravity.google/docs/getting-started?tab=cli` |
| `grok` | `grok` | `irm https://x.ai/cli/unified/install.ps1 \| iex` | `curl -fsSL https://x.ai/cli/unified/install.sh \| bash` | `x.ai` | Win: `%USERPROFILE%\.grok\bin\grok.exe`；POSIX: `~/.grok/bin/grok`、`~/.local/bin/grok` | `npm install -g @xai-official/grok`（需 Node.js） | `grok login` / `grok --version` | `https://docs.x.ai/build/overview` |
| `claude` | `claude` | `irm https://claude.ai/install.ps1 \| iex` | `curl -fsSL https://claude.ai/install.sh \| bash` | `claude.ai` | Win: `%USERPROFILE%\.local\bin\claude.exe`；POSIX: `~/.local/bin/claude` | Win: `winget install Anthropic.ClaudeCode`；macOS: `brew install --cask claude-code`；全平台: `npm install -g @anthropic-ai/claude-code`（需 Node.js） | `claude` / `claude auth status` | `https://docs.anthropic.com/en/docs/claude-code/overview` |

- 平台枚举：`AgentSetupPlatform = Literal["windows", "macos", "linux"]`（由 `sys.platform` 映射：`win32 -> windows`、`darwin -> macos`、其余 `-> linux`）。
- 前置依赖提示（`prerequisites`）：
  - 在 Windows 上针对 `claude` 额外探测 `git` / Git Bash（`shutil.which("git")` 或常见 `Program Files\Git\bin\bash.exe` / `usr\bin\bash.exe`）；未满足时返回 `{"id": "git-bash", "satisfied": False, "required": True, "docsUrl": "https://git-scm.com/downloads/win"}`，仅作前置提醒不阻断安装按钮。

#### 1.2 统一可执行文件探测与运行时回退
- 在 `src/conflua/infrastructure/agent_setup/runner.py`（或同包独立模块 `locator.py`）提供统一公共解析函数 `resolve_agent_executable(runtime: AgentRuntime, configured_path: str) -> ExecutableProbe`：
  1. 区分**裸命令名**（无路径分隔符、等于该 runtime 默认命令名或任意裸命令）与**显式路径**（含 `/`、`\` 或盘符/绝对路径）。
  2. 解析顺序：
     - 若为显式路径：校验文件存在且可执行（Windows 兼容 `shutil.which(configured_path)` 匹配 `.exe/.cmd`）；若不存在则标 `status = "invalid_path"`，并额外探测默认位置填入 `detectedDefaultPath`（若默认位置可用，便于前端提示一键采用）。
     - 若为裸命令名：依次查 ① 当前进程 `shutil.which(configured_path)` → ② 刷新后的用户级 PATH（Windows 读 `HKCU\Environment` / `HKLM\...\Environment` 展开后合并；macOS 结合常见 Homebrew/用户 bin 目录）→ ③ 该 runtime 官方已知默认原生安装目录表。命中则标 `status = "installed"` 并记录 `resolvedPath`，未命中标 `status = "missing"`。
  3. 同步更新既有运行时入口与插件同步以复用官方默认目录回退（保持既有 `.cmd`/`.ps1` 安全校验不降级）：
     - `src/conflua/infrastructure/codex/rpc.py`：`_launch_command` 在 `shutil.which` 未命中且 `command[0]` 为默认裸命令 `codex` 时，回退查询 Codex 原生默认目录与刷新后的用户 PATH。
     - `src/conflua/infrastructure/acp/rpc.py`：`_fallback_acp_executable` 补齐 `agy` 在 Windows 的 `%LOCALAPPDATA%\agy\bin\agy.exe` 及 POSIX 的 `~/.local/bin/agy`。
     - `src/conflua/infrastructure/claude/protocol.py`：`resolve_claude_command` 保持 `~/.local/bin/claude` 回退并兼容刷新后的用户 PATH。
     - `src/conflua/bootstrap/plugin_sync.py`：`_sync_safely` 复用统一探测覆盖四端（修复原仅对 `claude`/`grok` 做回退的缺口），并新增单宿主触发入口 `sync_host_plugin_async(runtime: AgentRuntime, config: AgentRuntimeConfigProvider, resources: Path, user_root: Path) -> bool`。
- **版本号探测**：
  - 对已解析的可执行文件运行 `[resolved_cmd, "--version"]`（超时 `3.0s`，`CREATE_NO_WINDOW`，经各 runtime 安全命令包装器如 `resolve_codex_command` / `resolve_claude_command` / `resolve_acp_command`），提取首个语义化版本或首行精简文本（截断 80 字符），探测失败返回 `None` 不影响 `installed` 判定。
  - 状态快照增加轻量 TTL 缓存（如 15 秒，可被 `?refresh=true`、偏好路径更新或安装作业完成主动失效），避免频繁拉起子进程。

#### 1.3 受控一键安装作业状态机与代理兼容
- **核心类**：`AgentSetupService`（`src/conflua/application/agent_setup/service.py`）+ `LocalAgentInstaller`（`src/conflua/infrastructure/agent_setup/runner.py`）。
- **并发与生命周期**：
  - 按 `runtime` 维护单个最新作业记录（内存态，重启后自然清空）；同一 `runtime` 存在 `status == "running"` 作业时拒绝新启动，抛出 `AgentInstallConflictError`（HTTP `409`，`code: "agent_install_in_progress"`）。
  - 单次安装超时预算默认 `600s`（10 分钟，支持通过构造参数注入测试短超时）。
  - 实时日志按行写入有界循环缓冲（最多保留最近 `400` 行，单行截断 `500` 字符，超限置 `logsTruncated = True`），配合单调递增 `logCursor`（从 `0` 开始的累计行号），支持前端 `?after=<cursor>` 增量拉取。
- **跨平台非交互执行与代理透传**：
  - 代理仅读取 `PreferencesService` 当前已保存的对应智能体 `HTTPS_PROXY`：注入 `HTTPS_PROXY`、`https_proxy`、`HTTP_PROXY`、`http_proxy`、`NO_COLOR=1`、`CI=1`，对 Codex 额外注入 `CODEX_NON_INTERACTIVE=1`。
  - **Windows 执行策略**：
    - 优先查找 `pwsh`（PowerShell 7+），其次 `powershell.exe`（Windows PowerShell 5.1），均以 `-NoProfile -NonInteractive -ExecutionPolicy Bypass -File <temp_ps1>` 执行，绝不把未转义字符串拼进 `cmd /c`。
    - 脚本下载由后端优先用 `curl.exe -fsSL`（天然尊重 `HTTPS_PROXY`）或 Python 受控 HTTPS 请求下载到临时目录的 `.ps1` 文件；并在包装 `.ps1` 头部设置 `[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12`，且当存在代理时同时设置 `[System.Net.WebRequest]::DefaultWebProxy = New-Object System.Net.WebProxy($env:HTTPS_PROXY)`，确保 Windows PowerShell 5.1 内部 `Invoke-RestMethod` / `Invoke-WebRequest` 下载真实安装包也 100% 走通代理！下载完成后清理临时脚本文件。
  - **macOS / Linux 执行策略**：
    - 优先由 `curl -fsSL` 下载官方 `.sh` 到临时文件后通过 `bash`（`codex` 用 `sh`）非交互执行，继承代理环境变量，使用 `start_new_session=True` 便于整组取消。
  - **取消机制**：
    - 取消时置取消标志并终止子进程树：Windows 调用 `taskkill /T /F /PID <pid>`（回退 `proc.kill()`），POSIX 调用 `os.killpg(proc.pid, signal.SIGTERM)` 等待短宽限后 `SIGKILL`。最终态记为 `status = "cancelled"`、`errorCode = "install_cancelled"`。
  - **安装成功后自动闭环**：
    1. 立即执行一次强制重探测（刷新用户级 PATH + 默认目录回退），更新最新 `AgentSetupState`；
    2. 若重探测仍为 `missing`/`invalid_path` 且退出码为 0，在作业中如实保留退出结果并提示用户检查路径/重启终端（不伪造已安装）；
    3. 若已注入 `on_install_succeeded` 回调（冻结态桌面端注入 `sync_host_plugin_async`），在重探测命中后触发单宿主异步插件同步并置 `pluginSyncTriggered = True`。

#### 1.4 本机打开终端登录
- `open_login_terminal(runtime: AgentRuntime)`：
  - 先通过探测拿到 `resolvedPath`（若未安装则抛 `AgentNotInstalledError` → `409 agent_not_installed`）；
  - 仅按后端白名单登录子命令组装（`codex -> [exe, "login"]`、`antigravity -> [exe]`、`grok -> [exe, "login"]`、`claude -> [exe]`）并注入已保存的 `HTTPS_PROXY`；
  - Windows：拉起可见终端窗口执行并保持窗口不闪退（优先 `wt.exe` 或 `powershell.exe -NoExit` 借助安全参数/临时脚本传递，或 `cmd.exe /k` + `CREATE_NEW_CONSOLE`）；
  - macOS：生成临时 `.command` 引导脚本或通过 `osascript` 调用 `Terminal.app` 执行；
  - Linux：依次尝试 `x-terminal-emulator` / `gnome-terminal` / `konsole` / `xfce4-terminal` / `xterm`，无可用终端或无桌面会话时抛出 `LoginTerminalUnavailableError`（`503 login_terminal_unavailable`）。

---

### 2. HTTP 接口契约与安全边界（锁定供 `T02`、`T03` 严格对齐）

#### 2.1 路由与安全守卫
路由前缀：`/api/preferences/agents`（挂载于 `api_router`，由 `RequestTransactionMiddleware` 按 `path.startswith("/api/preferences/agents")` 免除 DB 事务）。

**本机同源守卫 `require_local_agent_setup_access(request: Request)`**：
- 复刻 `LocalPeerGuard` 的严格校验逻辑：
  1. 若 `request.scope.get("conflua_remote")` 为真 → 拒绝；
  2. 若 `request.client is None` 或 `request.client.host not in {"127.0.0.1", "::1", "localhost", "testclient"}` → 拒绝；
  3. 若请求包含 `Origin` 头：必须唯一且严格匹配 `^https?://(?:127\.0\.0\.1|\[::1\]|localhost)(?::([0-9]{1,5}))?$`（端口合法 `1..65535`）→ 否则拒绝。
- **拒绝响应**：HTTP `403`，`{"code": "local_only_operation", "error": "...", "requestId": "..."}`。
- **分级应用**：
  - `GET /api/preferences/agents/setup`、`GET /api/preferences/agents/{runtime}/setup`、`GET /api/preferences/agents/{runtime}/install`：允许只读访问；若为远端请求（不满足本机守卫），返回 `canInstall: false`、`canOpenLoginTerminal: false`、`installJob: null`，状态只做安全展示（远端仍可读取对应宿主机或当前平台的安装文档指南）。
  - `POST /api/preferences/agents/{runtime}/install`、`POST /api/preferences/agents/{runtime}/install/cancel`、`POST /api/preferences/agents/{runtime}/login-terminal`：**必须通过本机同源守卫**，否则一律返回 `403 local_only_operation`。

#### 2.2 精确 JSON 契约（camelCase 响应，strict Pydantic 校验）

1. **`GET /api/preferences/agents/setup?refresh=false`** → `200 OK`
```json
{
  "platform": "windows",
  "canInstall": true,
  "canOpenLoginTerminal": true,
  "agents": {
    "codex": { "...AgentSetupItem..." },
    "antigravity": { "...AgentSetupItem..." },
    "grok": { "...AgentSetupItem..." },
    "claude": { "...AgentSetupItem..." }
  }
}
```
2. **`GET /api/preferences/agents/{runtime}/setup?refresh=false`** → `200 OK`
   - 响应：`AgentSetupItem`（另带外层或同级 `platform` / `canInstall` / `canOpenLoginTerminal`？为统一与简洁，返回：
     `{"platform": "...", "canInstall": true, "canOpenLoginTerminal": true, "agent": { ...AgentSetupItem... }}`）
3. **`AgentSetupItem` 字段定义**：
```json
{
  "runtime": "codex",
  "status": "installed | missing | invalid_path",
  "configuredPath": "codex",
  "resolvedPath": "C:\\Users\\...\\codex.exe",
  "detectedDefaultPath": null,
  "version": "0.118.0",
  "httpsProxy": "http://127.0.0.1:7897",
  "prerequisites": [
    {
      "id": "git-bash",
      "satisfied": true,
      "required": true,
      "docsUrl": "https://git-scm.com/downloads/win"
    }
  ],
  "guide": {
    "docsUrl": "https://developers.openai.com/codex/cli/",
    "recommended": {
      "id": "native",
      "shell": "powershell",
      "command": "powershell -ExecutionPolicy ByPass -c \"irm https://chatgpt.com/codex/install.ps1 | iex\"",
      "sourceDomain": "chatgpt.com",
      "targetDir": "%LOCALAPPDATA%\\Programs\\OpenAI\\Codex\\bin",
      "requiresNode": false
    },
    "alternatives": [
      {
        "id": "npm",
        "command": "npm install -g @openai/codex",
        "requiresNode": true
      }
    ],
    "loginCommand": "codex login",
    "verifyCommand": "codex login status"
  },
  "installJob": null
}
```
4. **`POST /api/preferences/agents/{runtime}/install`**
   - 请求体：`{"confirmed": true}`（`confirmed: Literal[True]`，`extra="forbid"`）
   - 响应：`202 Accepted`，返回 `AgentInstallJobResponse`：`{"job": { ...AgentInstallJob... }}`
   - 错误码：
     - `403 local_only_operation`
     - `409 agent_install_in_progress`（该智能体已有运行中作业）
     - `422 validation_error`（非法 runtime 或缺少 `confirmed: true`）
     - `503 installer_unavailable`（本机缺少必要系统工具如 `powershell` / `curl`）
5. **`GET /api/preferences/agents/{runtime}/install?after=0`**
   - 响应：`200 OK`
   ```json
   {
     "job": {
       "jobId": "job_...",
       "runtime": "codex",
       "status": "running | succeeded | failed | cancelled",
       "usingProxy": true,
       "startedAt": "2026-12-17T01:00:00Z",
       "finishedAt": null,
       "exitCode": null,
       "errorCode": null,
       "errorMessage": null,
       "logCursor": 15,
       "logs": ["==> Downloading...", "..."],
       "logsTruncated": false,
       "pluginSyncTriggered": false
     },
     "agent": null
   }
   ```
   - 说明：`job` 在未发起过安装时为 `null`；`logs` 仅包含 `index >= after` 的增量行（未传 `after` 返回当前缓冲全部行）；当 `job.status` 进入终态（`succeeded` / `failed` / `cancelled`）时，`agent` 字段返回最新一次 `AgentSetupItem` 探测快照，前端无需二次请求即可同步更新卡片。
6. **`POST /api/preferences/agents/{runtime}/install/cancel`**
   - 请求体：无（允许空体）
   - 响应：`200 OK`，返回 `{"job": { ...AgentInstallJob... } | null}`
   - 错误码：`403 local_only_operation`、`404 agent_install_not_found`（从未发起过安装且无作业时）
7. **`POST /api/preferences/agents/{runtime}/login-terminal`**
   - 请求体：无（允许空体）
   - 响应：`200 OK`，`{"launched": true, "command": "codex login"}`
   - 错误码：`403 local_only_operation`、`409 agent_not_installed`、`503 login_terminal_unavailable`

---

### 3. 前端设置页设计与状态管理（`T03`）

- **API 客户端（`web/src/services/agentSetupApi.ts`）**：
  - 完整 TypeScript 类型定义严格对齐第 2 节 JSON 契约；
  - 所有请求支持 `{ local?: boolean }` 透传给 `apiClient`（在 `SettingsPage.vue` 中 `AgentSettingsCard` 传 `local`，沿用「桌面端改设置永远作用于本机」的边界）；
  - 封装 `fetchAgentsSetup`、`fetchAgentSetup`、`startAgentInstall`、`fetchAgentInstallStatus`、`cancelAgentInstall`、`openAgentLoginTerminal`。
- **Pinia Store（`web/src/stores/agentSetup.ts`）**：
  - 管理 `platform`、`canInstall`、`canOpenLoginTerminal`、按 `runtime` 索引的 `items`、各 `runtime` 的轮询定时器与增量合并后的 `logs`（保留安装中状态，用户切换设置分组再切回不会丢进度与日志！）；
  - 暴露：`loadAll(options)`、`refreshRuntime(runtime, options)`、`startInstall(runtime, options)`、`cancelInstall(runtime, options)`、`openLoginTerminal(runtime, options)`；
  - 当检测到某 `runtime` 返回的 `installJob.status === "running"`（如刷新页面后恢复），自动挂载增量轮询（间隔 `600ms`）；作业进入终态后停止轮询并用响应里的 `agent` 更新快照，若 `succeeded` 触发回调通知对应卡片刷新模型列表。
- **组件拆分与交互（遵循现有 CSS tokens、字号层级与表单校验规范）**：
  1. **`AgentSettingsCard.vue`**：
     - 保留原有「CLI 路径」「权限策略」「HTTPS_PROXY」「可用模型」布局结构；
     - 在「CLI 路径」输入框下方渲染紧凑的**检测状态行**：
       - 已安装：绿色状态点/标签 + `已安装` + 版本号（如有）+ 解析路径（当配置为裸命令名时显示实际解析路径，单行省略带 `title`）+ 右侧轻量操作「重新检测」「安装指南 / 重新安装」（展开/收起）；
       - 未检测到 / 路径无效：警告标签 + 简明原因；若 `detectedDefaultPath` 存在，提供「使用检测路径」按钮（点击直接保存该路径并复检）；
     - 卡片激活或路径保存变更后自动调用 `agentSetup.refreshRuntime(runtime, { local })`；
     - **模型列表联动**：给 `useAgentRuntimeModels` 增加可选 `enabled?: () => boolean`（默认 `true`，兼容现有测试）；当 `setupStatus` 明确为 `missing` 或 `invalid_path` 时传 `enabled: false`，模型区直接渲染友好引导文案（不发无意义的 `/api/sessions/models` 请求）；当状态变为 `installed` 或安装成功后，`enabled` 恢复 `true` 并立即触发 `loadAllModels(true)`。
  2. **`AgentInstallGuidePanel.vue`**：
     - 展示逻辑：未安装/路径无效默认展开，已安装默认折叠（可手动展开）；若该智能体正有安装作业（`running` / 最近完成或失败）则保持展开。
     - 内容分区：
       - **前置提示**（仅存在未满足项时展示，如 Windows 下 Claude Code 缺失 Git Bash，附官方文档链接）；
       - **推荐安装方法**：按宿主机平台展示官方免 Node 原生安装命令（代码块 + 「复制命令」按钮 + 「官方文档」链接），标注「无需 Node.js / npm」；
       - **操作区**：
         - 本机支持安装时（`canInstall && !isRemoteMode()`）：主按钮「一键安装」（未安装态）或「重新安装 / 更新」（已安装态）；
         - 远端/移动端模式：不渲染可点击安装按钮，展示简洁说明「一键安装仅支持在本机桌面端操作，可复制上方命令在目标电脑终端执行」；
       - **安装作业区**（存在 `installJob` 时展示）：状态徽标（安装中 / 安装完成 / 安装失败 / 已取消）、代理标记、中途「取消」按钮、可折叠只读等宽日志区（自动滚底 + 「复制日志」）、失败时提供「重试」；
       - **安装后登录引导**：展示 `loginCommand`（及 `verifyCommand`）带「复制」按钮；本机支持且已安装时展示「打开终端登录」按钮（调用 `openAgentLoginTerminal`，并在装完后引导「登录完成后点击刷新模型」）；
       - **折叠区「其他安装方式」**（仅当 `alternatives.length > 0` 时显示）：列出 `npm` / `Homebrew` / `WinGet` 命令（带复制按钮，标注是否需要 Node.js）。
  3. **`AgentInstallDialog.vue`**：
     - 基于现有 `AppDialog`；
     - 展示目标智能体名称、即将执行的完整官方命令、官方来源域名、默认安装目录、代理信息（若已配置 `HTTPS_PROXY` 明确展示地址；若卡片中代理输入框存在未保存修改且合法，在确认弹窗给出提示并在点击「保存代理并安装」时先保存再触发安装，避免用户刚填代理未失焦就点安装导致走直连失败！）；
     - 底部按钮：「取消」（默认焦点）与「允许并安装」（loading 态防双击）。
- **双语 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：补齐全部状态、安装指南、弹窗、日志、登录与错误码文案（含 `local_only_operation`、`agent_install_in_progress`、`installer_unavailable`、`agent_not_installed`、`login_terminal_unavailable`）。

## Implementation steps / 实施步骤

1. **并行执行 `T01`（后端探测与安装引擎）与 `T03`（前端设置页安装引导与交互）**：
   - `T01` 仅修改后端 `application/`、`infrastructure/`、`bootstrap/plugin_sync.py` 与对应后端单测，严格遵守本计划第 1 节设计；
   - `T03` 仅修改 `web/` 源码与前端单测，严格遵守本计划第 2、3 节锁定契约；
2. **执行 `T02`（后端 HTTP 接口、安全守卫与装配接入，依赖 `T01` 验收通过）**：
   - 修改 `interfaces/http/`、`bootstrap/{dependencies,http,desktop}.py` 与对应 HTTP 单测，严格遵守第 2 节锁定契约；
3. **执行 `T04`（主责集成审查、帮助文档同步与整体验证，依赖 `T01`、`T02`、`T03` 均验收通过）**：
   - 逐项审查 `T01`、`T02`、`T03` 真实 diff 与前后端契约字段一致性；
   - 同步更新 `help/content/getting-started/agents.md` 与 `help/content/en/getting-started/agents.md`；
   - 运行全量前后端质量门禁、构建与 `git diff --check`，产出 `docs/verification/20261217-agent-install-assistant.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua-1217-2` ｜ 主责 `产品`（`0SJ62JMPR03GD`，频道 `0SJ620RDC01VH`）
- 阶段授权：频道 `0SJ620RDC01VH` `seq: 3` 确认全部 4 项推荐决策并授权按 SpecFlow 记录与拆分任务；`seq: 5` 批准总计划并授权按 Lead 规范拉起 `antigravity + gemini-4-neon (high)` 成员并行协作、统筹与验收（未授权自动 `git commit` / `git push`）。
- 频道任务板同步（频道 `0SJ620RDC01VH`）：
  - 频道 `T1`（`0SJ65PYBM024Z`）对应 `T01`（无前置）
  - 频道 `T2`（`0SJ65PZA80045`）对应 `T03`（无前置，可与 `T01` 并行）
  - 频道 `T3`（`0SJ65QS4802P7`）对应 `T02`（前置 `T1`）
  - 频道 `T4`（`0SJ65S190030A`）对应 `T04`（前置 `T1`、`T2`、`T3`）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261217-agent-install-assistant/T01-backend-agent-setup-engine.md` | 无（基线 `ac95ef29`） | 四端白名单安装目录、跨平台探测与统一路径回退解析（含 4 个 runtime 与 `plugin_sync.py`）、受控白名单安装作业引擎（代理透传/日志/取消/防并发/装后单端插件同步触发）、本机登录终端拉起 + 后端单测（A01、A02、A04、A05、A06） |
| T02 | `docs/task/20261217-agent-install-assistant/T02-backend-agent-setup-http-wiring.md` | `T01`（需 `T01` 已验收的 `AgentSetupService`、DTO 与错误类型） | `/api/preferences/agents/*` HTTP 路由、本机回环与同源 Origin 守卫、`confirmed: true` 严格校验、免 DB 事务中间件白名单、异常映射、依赖与桌面冻结态插件同步回调装配 + HTTP 单测（A03、A04、A05、A06） |
| T03 | `docs/task/20261217-agent-install-assistant/T03-web-settings-agent-install-ui.md` | 无（基线 `ac95ef29`，遵循本计划第 2 节锁定契约，可与 `T01` 并行） | `agentSetupApi.ts`、`useAgentSetupStore`、`AgentInstallGuidePanel.vue`、`AgentInstallDialog.vue`、`AgentSettingsCard.vue` 集成与模型加载联动、远端只读降级、双语 i18n + 前端单测（A01、A02、A03、A04、A05、A06） |
| T04 | `docs/task/20261217-agent-install-assistant/T04-integration-docs-and-verification.md` | `T01`、`T02`、`T03`（全部验收通过） | 跨端契约与真实 diff 复核、中英文帮助文档同步、全量前后端质量门禁与构建复跑、整体验证报告 `docs/verification/20261217-agent-install-assistant.md`（A01–A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SJ69C0E400KY`） | `A01-T01` | 基线 `ac95ef29` + 后端引擎/探测/回退/单测变更 | 主责审查真实 diff 并独立复跑 93 项核心单测 + `mypy`(472 files) + `ruff` 全部通过，验收通过 |
| T02 | accepted | 后端开发（`0SJ69C0E400KY`） | `A01-T02` | 基线 `ac95ef29` + HTTP 路由/安全守卫/装配/20 项单测变更 | 主责审查真实 diff 并独立复跑全量后端门禁（1284 passed + `mypy` 474 files + `ruff`）全部通过，验收通过 |
| T03 | accepted | 前端开发（`0SJ69D6RG03JD`） | `A01-T03` | 基线 `ac95ef29` + `web/` 12 文件变更 | 主责审查真实 diff 与跨端契约对齐，并合入 3 项细分错误码文案与插件同步提示微调，全量前端门禁（126 文件 908 单测 + prod build）通过 |
| T04 | accepted | 产品（`0SJ62JMPR03GD`） | `A01-T04` | 基线 `ac95ef29` + 帮助文档同步、前端收口微调与验证报告 | 主责完成跨端 diff 审查、双语帮助文档更新、全量前后端门禁复跑、只读实机探测冒烟与 `docs/verification/20261217-agent-install-assistant.md` 落盘 |

- 集成顺序与责任：`T01`（后端引擎）与 `T03`（`web/`）文件范围完全互斥，获授权后立即并行派发；`T01` 验收通过后派发 `T02`（后端 HTTP 路由与装配）；三项交付全部验收后由主责执行 `T04` 集成核验与文档收口。
- 分配历史：
  - `2026-12-17 09:10:30`：`T01`（频道 `T1` / `0SJ65PYBM024Z`）分配给 `后端开发`（`0SJ69C0E400KY`，`A01-T01`，`antigravity/gemini-4-neon/high`）；`T03`（频道 `T2` / `0SJ65PZA80045`）分配给 `前端开发`（`0SJ69D6RG03JD`，`A01-T03`，`antigravity/gemini-4-neon/high`）；依据频道 `0SJ620RDC01VH` `seq: 5`。
  - `2026-12-17 09:33:30`：`T01`（频道 `T1`）与 `T03`（频道 `T2`）均审查验收通过；正式派发 `T02`（频道 `T3` / `0SJ65QS4802P7`）给 `后端开发`（`0SJ69C0E400KY`，`A01-T02`）；依据频道 `0SJ620RDC01VH` `seq: 5`。
  - `2026-12-17 09:42:00`：`T02`（频道 `T3`）与 `T04`（频道 `T4`）均完成审查验收，整体验证报告已落盘。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run test`
  - `corepack.cmd pnpm run build`
- **卫生与文档检查**：
  - `git diff --check`
- **测试红线**：所有单元测试严禁执行真实外部网络下载或修改用户真实本机目录，统一通过 mock/fake subprocess 与临时目录验证。
- **审查结论**：`T01`、`T02`、`T03`、`T04` 全部验收通过，全量后端（1284 单测 + `mypy` + `ruff`）与前端（126 文件 908 单测 + `format`/`lint`/`typecheck`/`prod build`）及只读实机探测冒烟全绿，详见 `docs/verification/20261217-agent-install-assistant.md`，待用户终审与授权提交。
