# 子任务 T01｜核验 Claude Code `stream-json` 协议契约

最后修改时间: 2026-12-02 13:37:00

## 审查状态

Accepted（方案修订 2；2026-12-02 频道 `seq: 7` 随总计划审查接受）。

## 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-claude-code-integration.md)、[总计划](../../plan/20261202-claude-code-integration.md)（任务 `T01`，方案修订 2）。
- 交付与验收：本文件中的可复现协议契约与实机事实记录，支撑 T02 设计与实现（归属 A01–A03）。
- 工作范围与直接依赖：无前置依赖；仅执行只读探测与临时目录实测（不修改 `src/`、`web/` 与用户正式配置），交付仅写入本任务文档。
- 技术方案与检查：对本机安装的 Claude Code CLI 执行 6 组隔离实测，覆盖启动参数、双向 `stream-json` 握手、模型与推理控制、MCP 注入与插件去重、权限模式、图片输入、打断、忙碌并发、恢复与未认证隔离态。

## 交接与接收

- 分配与授权：有效分配 `T01-20261202-01`，执行者 `架构（0SDD6ZB5W01X7）`，依据频道 `seq: 3` 用户指令。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `d858e6f`，无前置任务。
- 回报位置与渠道：执行与实测证据写入本文件，并在 Conflua 频道 `0SDD6VWA80059` 定向汇报 `用户（0SDD6VWBC01JD）`。
- 接收记录：2026-12-02 12:46:17 `架构` 接收 `T01-20261202-01`，确认本机可执行文件位于 `C:\Users\leon\.version-fox\sdks\nodejs\claude.cmd`，内部转发至原生二进制 `node_modules\@anthropic-ai\claude-code\bin\claude.exe`，版本 `2.1.334 (Claude Code)`。

## 进展与交付

- **交付**：2026-12-02 12:58:00，`架构` 完成 `T01-20261202-01` 全部 6 轮 Windows 实机探测（测试模型 `group/ds` / `group/ds[1m]`，全部使用临时工作目录且测试后已清理临时项目目录）。

### 实机核验事实清单（Windows `Claude Code 2.1.334`）

1. **安装形态与认证查询**：
   - `claude.cmd` 实际调用同目录下的 `node_modules\@anthropic-ai\claude-code\bin\claude.exe`，可直接解析原生 `.exe` 配合 `CREATE_NO_WINDOW` 启动，避免 `cmd.exe` 闪窗。
   - `claude auth status` 输出结构化 JSON：已登录返回 `rc=0`、`loggedIn: true`、`projectsDirectory` 与 `configDirectory`；在隔离空 `CLAUDE_CONFIG_DIR`（并剥离 `ANTHROPIC_*` 环境变量）下返回 `rc=1`、`loggedIn: false`、`authMethod: "none"`。
2. **`initialize` 控制握手、模型列表与认证态区分（Probe 1、2、3）**：
   - 启动参数：`-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompts none`。
   - 首轮未发送 `user` 消息前即可立即发送 `{"type":"control_request","request_id":"...","request":{"subtype":"initialize"}}` 并获得 `control_response(subtype="success")`。
   - 返回体包含 `models`、`commands`、`account`、`current_permission_mode`、`claude_code_version`、`session_state`、`pid`、`output_style` 等字段。
   - `models` 列表中除内置别名（`default`/`opus`/`fable`/`sonnet`/`haiku`）外，完整包含用户 `settings.json` 自定义模型（如 `group/gpt-6.1`、`group/gpt-5.6`、`group/ds[1m]`、`auto/gpt-6.2-sol`、`auto/gpt-6.1-terra`），每项携带 `value`、`resolvedModel`、`displayName`、`description`、`supportsEffort`、`supportedEffortLevels: ["low", "medium", "high", "xhigh", "max"]`。因此禁止按 `claude-*` 前缀过滤。
   - 隔离未认证环境下 `initialize` 仍返回 `subtype="success"`，但 `account.tokenSource == "none"`（已认证代理环境为 `"ANTHROPIC_AUTH_TOKEN"`），可与 `claude auth status` 结合精确区分“未登录（`check_claude_login`）”与“CLI 不可启动（`check_claude_cli`）”，无需触发付费 LLM 轮次。
3. **动态控制指令与推理档位（Probe 1、2、3、4）**：
   - `set_model`：`{"subtype":"set_model","model":"group/ds[1m]"}` → 成功返回 `{"model":"group/ds[1m]"}`。
   - `set_permission_mode`：`{"subtype":"set_permission_mode","mode":"plan"}` → 成功返回 `{"mode":"plan"}`。
   - `set_effort`：**不支持**，返回 `error_code: "unsupported_request"`。
   - `apply_flag_settings`：`{"subtype":"apply_flag_settings","settings":{"effortLevel":"high"}}` → **成功**（`subtype: "success"`）；同时启动阶段支持 `--effort <low|medium|high|xhigh|max>`。
   - `set_max_thinking_tokens`：`{"subtype":"set_max_thinking_tokens","max_thinking_tokens":4096}` → 成功。
   - `mcp_status`：返回 `mcpServers` 列表（含 `name`、`status`、`transport`、`scope`、`source`、`config`）。
   - `mcp_toggle`：`{"subtype":"mcp_toggle","serverName":"plugin:conflua:conflua","enabled":false}` → **成功**，可将插件自带同名 MCP 置为 `status: "disabled"`。
4. **空会话持久化、JSONL 结构与恢复边界（Probe 1、2）**：
   - 仅执行 `initialize`、未发送 `user` 消息前，磁盘**不生成** `<session-id>.jsonl`（实测返回空列表）。
   - 发送首条 `user` 消息后，在 `<projectsDirectory>/<encoded-cwd>/<uuid>.jsonl` 落盘；Windows 编码将 `:` 与 `\` 均替换为 `-`（例：`D:\SourceCodes\mywork\conflua` → `D--SourceCodes-mywork-conflua`）。
   - 真实会话 JSONL 包含 `user`、`assistant`、`system`、`attachment`、`last-prompt`、`custom-title`、`agent-name` 等多类行；其中 `user`/`assistant` 行带 `cwd`、`sessionId`、`isSidechain`；`--name <title>` 会写入 `{"type":"custom-title","customTitle":...}` 与 `{"type":"agent-name","agentName":...}`。
   - `--resume <已落盘UUID>` 成功保留上下文记忆（跨进程准确复述前轮口令 `ZEBRA42`）；配合 `--system-prompt-snapshot off` 可保证后续恢复时重新渲染 `--append-system-prompt`。
   - `--resume <未落盘UUID>` 返回 `result(subtype="error_during_execution", is_error=true, errors=["No conversation found with session ID ..."])`。
   - `--session-id <已落盘UUID>` 直接退出并输出 stderr `Error: Session ID <uuid> is already in use.`。
   - **架构结论**：启动 worker 前必须根据磁盘是否存在 `<uuid>.jsonl` 决定传 `--resume <uuid>`（存在）或 `--session-id <uuid>`（尚未落盘的空会话）。
5. **MCP 注入、环境变量与插件去重（Probe 2、3、4）**：
   - `--mcp-config <json>` 注入动态 `conflua` stdio MCP（含 `env: {"CONFLUA_SESSION_ID": ..., "CONFLUA_URL": ...}`）后，`system/init` 报告 `{"name":"conflua","status":"connected","source":"dynamic"}`，MCP 子进程实测收到精确的 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL`。
   - 若用户同时安装了 `conflua` 插件（含 `.mcp.json`），会同时存在 `plugin:conflua:conflua`（`source: "plugin"`）与 `conflua`（`source: "dynamic"`）。在 `initialize` 后立刻调用 `mcp_toggle("plugin:conflua:conflua", enabled=False)` 可将其状态置为 `disabled`，仅保留单一路动态 `conflua` MCP，同时完整保留插件技能与用户其他 MCP。
   - 将 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL` 同步写入 `claude.exe` 子进程环境后，插件侧 MCP 进程在初始化阶段同样会继承正确的会话身份，避免误读空身份。
6. **权限模式与非交互 `conflua` MCP 放行（Probe 5、6）**：
   - `--permission-prompts none` 下绝不会弹出交互提示或挂死：
     - `dontAsk`（无白名单）：拒绝 `Write`、`Bash`，且**同时拒绝 `mcp__conflua__message_publish`**（`permission_denials` 非空）。
     - `dontAsk --allowedTools mcp__conflua__*`：继续拒绝 `Write`/`Bash`，但**成功调用 `mcp__conflua__message_publish`**（`denials=[]`）。
     - `acceptEdits --allowedTools mcp__conflua__*`：放行文件编辑与 `conflua` MCP。
     - `bypassPermissions`：全量放行（`denials=[]`）。
     - `plan --allowedTools mcp__conflua__*`：**仍拒绝 `mcp__conflua__message_publish`**。
   - **架构结论**：权限档位映射为 `full-access`（默认，`bypassPermissions`）、`accept-edits`（`acceptEdits` + `--allowedTools mcp__conflua__*`）、`default`（`dontAsk` + `--allowedTools mcp__conflua__*`），不暴露会导致无法回帖的 `plan` 档位（默认放行策略已在频道 `seq: 5` 确认）。
7. **图片输入、打断、忙碌并发与进程关闭（Probe 1、2）**：
   - `user` 消息 `content` 数组支持标准 `{"type":"image","source":{"type":"base64","media_type":"image/png","data":"..."}}` 与 `text` 混排，实测 1×1 PNG 正常完成轮次。
   - 轮次流式输出中发送 `control_request(subtype="interrupt")`：收到 `control_response(subtype="success", response={"still_queued":[]})`，随即收到 `result(subtype="error_during_execution", is_error=true, stop_reason=null, terminal_reason="aborted_streaming")`。
   - 连续背靠背写入两条 `user` 帧时，Claude CLI 顺序执行并依次返回两次 `result(subtype="success")`；为保持队列可观测性与取消一致性，Conflua 侧仍采用忙碌期返回 `SubmissionDeferredError` 的保守串行策略。
   - 关闭 `stdin`（EOF）后 `claude.exe` 以 `rc=0` 正常退出。

- **风险与未完成项**：
  - 本次探测仅覆盖 Windows 平台 + 代理 `group/ds`；macOS 路径与原厂 OAuth 账号路径留待后续或 T04 补充标注。
  - `apply_flag_settings(effortLevel)` 在运行中切换后对下游模型实际生效程度需在 T04 实机验证中复核。
