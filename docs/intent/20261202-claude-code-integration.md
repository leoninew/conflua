# 意图｜Claude Code 接入

最后修改时间: 2026-12-02 13:37:00

## 审查状态

Accepted（2026-12-02 频道 `seq: 7` 用户批准并授权按 Lead 统筹思路推进实现）。

## 背景与目标

Conflua 当前已支持 Codex（共享 daemon）、Antigravity（ACP stdio）与 Grok Build（ACP stdio）三类运行时，并在前期完成了 SQLite / PostgreSQL `sessions.runtime` 约束放宽、`RuntimeRouter`、`hosted.py`、`SessionTerminalHub`、Web `RUNTIME_REGISTRY` 与 Claude 插件同步基础能力。

本次目标是引入本地 **Claude Code CLI（`claude`）** 作为第 4 种托管智能体运行时，使用户能够在 Conflua 中发现同目录 Claude Code 已有会话或新建会话、绑定为频道成员、定向投递文本与图片消息、查看只读实时终端、切换模型与推理档位、打断运行中轮次，并由 Claude Code 通过 `conflua` MCP 以绑定成员身份显式回帖。

## 范围

- **纳入本轮交付**：
  - 独立 `infrastructure/claude/` 托管运行时（直连本地 `claude` CLI 双向 `stream-json` 协议、`control_request` 控制面、本地 `~/.claude/projects/` JSONL 会话索引、`ClaudeAnsiFormatter` 只读终端流）。
  - 运行时枚举 `"claude"`、配置与偏好（可执行文件路径、权限档位默认 `full-access`、可用模型白名单、`HTTPS_PROXY`）、`plugin_sync.py` 读取自定义路径与代理、可操作的 CLI/认证失败恢复码；同步将 Grok Build 默认权限从 `default` 对齐为 `full-access`，使全部 4 个运行时默认策略一致。
  - CLI、MCP、HTTP API、Web UI（设置页、添加成员、图标、中英文文案）、`SKILL.md`、帮助文档与四运行时共存测试。
- **非目标**：
  - 不引入第三方 ACP 桥接包（如 `@agentclientprotocol/claude-agent-acp`）或 Python `claude-agent-sdk` 运行时依赖。
  - 不改造数据库 Schema（SQLite 与 PostgreSQL 均已允许非空 `sessions.runtime`）。
  - 不暴露 Claude Code `plan` 模式（实测 `plan` 模式下即使配置 `--allowedTools mcp__conflua__*`，`mcp__conflua__message_publish` 仍会被拒绝，导致成员无法回帖）。

## 验收标准

- **A01｜配置、模型与会话发现**：支持配置 Claude Code 可执行文件路径（含 Windows `.cmd`/`.ps1` 解析至原生 `claude.exe`）、权限档位、允许模型列表与 `HTTPS_PROXY`；可从当前工作目录发现 `~/.claude/projects/` 下的已有会话并列出实时可用模型及推理档位；缺失 CLI 或未认证时返回统一的 `503/session_model_unavailable` 与可操作恢复码（`check_claude_cli` / `check_claude_login`）。
- **A02｜托管会话全生命周期**：支持预分配 UUID 创建空会话（首轮前不依赖磁盘 JSONL）、绑定已有会话、恢复历史上下文、切换模型与推理档位、打断当前轮次、关闭托管连接，并正确同步成员空闲/忙碌/离线状态与只读终端流。
- **A03｜频道协作与 MCP 身份隔离**：定向投递文本、技能/MCP 引用与 base64 图片走 `stream-json`；托管会话注入绑定 `CONFLUA_SESSION_ID` 的动态 `conflua` MCP 并停用重复的 `plugin:conflua:conflua`（保留插件技能与用户其他 MCP）；在 `default`/`accept-edits`/`full-access` 下均能通过 `conflua` MCP 以绑定成员身份回帖；忙碌期间保守延后后续消息，断线后保持不确定投递语义。
- **A04｜用户入口一致性**：Web、CLI、MCP、桌面插件同步（使用已配置的 `claude` 路径与代理）和协作文档完整覆盖 `claude` 运行时，能力限制与错误恢复提示在各入口一致。
- **A05｜四运行时共存与实机回归**：自动化验证 Codex / Antigravity / Grok / Claude 四运行时共存与全仓质量门禁通过；使用真实本地 `claude` CLI（模型 `group/ds`）验证新建回帖、打断、切模型与服务重启恢复，分别记录替身与真实客户端证据。

## 工作量与拆分

与 Grok Build 接入相比，入口接线层高度对称，但 Claude Code 无内置原生 ACP，需要新建独立的 `infrastructure/claude/` 协议栈、JSONL 会话扫描器与终端格式化器，整体工作量约为 Grok 接入的 2～2.5 倍。沿用 Grok 接入已验证的四段式拆分：

1. **T01｜`stream-json` 协议与实机契约核验**（已完成 Windows `2.1.334` + `group/ds` 实机探测，归属 A01–A03）。
2. **T02｜Claude 托管运行时与后端接线**（依赖 T01，归属 A01–A03）。
3. **T03｜CLI / MCP / Web 用户入口与文档**（依赖 T02，归属 A04）。
4. **T04｜四运行时共存集成与实机验收**（依赖 T02、T03，归属 A05）。

## 未决问题与决定

- **已确认决定（频道 `seq: 5`）**：
  - **技术路线**：采用 **路线 A（直连本地 `claude` CLI 双向 `stream-json`）**，运行时 ID 为 `"claude"`，不引入第三方 ACP 桥接或 `claude-agent-sdk`。
  - **权限档位与默认策略**：全部 4 个 Agent 默认均为权限放行（`full-access`）。Claude Code 提供 3 档：`full-access`（默认，`--permission-mode bypassPermissions`）、`accept-edits`（`--permission-mode acceptEdits --allowedTools mcp__conflua__*`）、`default`（`--permission-mode dontAsk --allowedTools mcp__conflua__*`），统一附带 `--permission-prompts none`；同时顺带将现有 Grok Build 默认权限 `DEFAULT_GROK_PERMISSION` 由 `default` 对齐为 `full-access`（已保存的用户偏好不受影响）。
  - **插件同步**：桌面启动插件同步将复用用户配置的 Claude 路径与 `HTTPS_PROXY`。
- **待用户确认**：
  - 确认更新后的方案与异同对照后，授权进入 `T02 → T03 → T04` 实施与验证（及协作分工）。

## 风险与审查记录

- **主要风险**：
  - 本地 JSONL 会话扫描需兼容 Windows 路径编码与大转录文件性能，避免阻塞 `inspect_sessions`。
  - 预分配 UUID 空会话在未发送首条消息前无磁盘 `.jsonl` 文件，服务重启后需正确区分 `--session-id`（空会话）与 `--resume`（已落盘会话）。
  - 不同 Claude Code 版本/账号配置下模型列表与 `apply_flag_settings(effortLevel)` 的兼容边界需在单测与实机回归中覆盖。
- **审查记录**：
  - 2026-12-02 频道 `seq: 1`：用户要求评估引入 Claude Code 支持；`seq: 2` 架构提交可行性评估与路线对比。
  - 2026-12-02 频道 `seq: 3`：用户确认本机 `Claude Code v2.1.334` 已就绪（模型 `group/ds`），指示继续测试并完成 SpecFlow 记录。
  - 2026-12-02 频道 `seq: 5`：用户拍板采用路线 A，明确各 Agent 默认均采用权限放行（`full-access`）策略，要求更新任务并列出与现有 Agent 实现的异同。
