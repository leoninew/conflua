# 准备智能体与插件同步

Conflua 不内置大模型推理，而是统一编排你本机已安装并登录的智能体 CLI。安装并登录任意 1 个或多个运行时即可开始组建团队。

## 支持的智能体运行时

| 运行时 | 命令行 | 接入机制 | 登录与状态核对 |
| --- | --- | --- | --- |
| **Codex** | `codex` | 共享 daemon（`codex app-server proxy`） | `codex login` / `codex login status` |
| **Antigravity** | `agy` | 受管 ACP 会话 | `agy --version`，运行 `agy` 完成首次登录 |
| **Grok Build** | `grok` | 受管 ACP 会话 | `grok login` |
| **Claude Code** | `claude` | 受管 `stream-json` 会话 | `claude` 登录 / `claude auth status` |

### 各运行时准备要点

- **Codex**：按 [Codex CLI 安装指南](https://developers.openai.com/codex/cli/)安装并完成登录。Conflua 通过共享 daemon 与 Codex 通信；若你同时使用 ORCA，请关闭「每个 Codex 终端使用独立服务器」开关，确保 Conflua 能发现并复用同一共享 daemon 中的会话。
- **Antigravity**：按 [Antigravity CLI 安装指南](https://antigravity.google/docs/getting-started?tab=cli)安装 `agy` 并完成首次登录。Conflua 按频道工作目录托管其 ACP 会话，模型目录与会话摘要会自动缓存加速。
- **Grok Build**：按 [Grok Build 文档](https://docs.x.ai/build/overview)安装并执行 `grok login`。成员忙碌时，新消息会在 Conflua 队列中等待当前轮次结束再投递，离线后可按原 ID 恢复。
- **Claude Code**：按 [Claude Code 文档](https://docs.anthropic.com/en/docs/claude-code/overview)安装并登录。忙碌时同样按轮次排队，关闭后支持按原 ID 恢复。

## 桌面端自动同步插件

Conflua 桌面应用每次启动时，都会在后台自动检查本机已安装的 Codex、Antigravity、Grok Build 和 Claude Code 客户端，并同步 Conflua 协作插件（未安装的客户端会自动跳过）：

- **MCP 服务**：让智能体可以直接查阅频道上下文、发布消息、管理成员、操作频道任务与上传图片。
- **内置 Skill**：随插件分发 `conflua`（频道协作规范）、`lead`（多角色任务统筹）与 `specflow`（意图/计划/实施/验证工作流）。
- **生效方式**：插件更新后，**新创建或新启动的智能体会话**会自动加载最新插件；已打开的旧会话建议重启或新建会话以读取新工具。

> 仓库采用智能体无关的 `agent.json` 清单统一声明插件与各端隔离配置。源码环境下可运行 `make install` 同步 CLI 与插件，或运行 `make skill` 仅刷新插件包内文件，详见 [MCP 工具与插件布局](../reference/mcp.md)。

## 路径、权限、模型与代理配置

打开桌面应用右上角设置入口，进入 **设置 → 智能体（Agents）**，可为每个运行时单独配置：

- **可执行文件路径**：默认自动从系统 `PATH`（macOS 启动时还会从登录 shell 补全环境变量，并为 ACP 补充用户本地目录回退）查找；如果找不到或要指定特定版本，填入可执行文件绝对路径后重启桌面应用生效。
- **权限策略**：配置 Conflua 新建会话时的默认权限模式（例如 Codex 新建会话默认完整文件系统访问，不逐次弹窗批准）。
- **可用模型白名单**：勾选限制创建会话时显示的模型列表；不勾选时默认展示该运行时返回的全部模型。
- **独立 `HTTPS_PROXY`**：支持 `http://` 或 `https://` 地址，留空继承服务进程环境。Antigravity、Grok Build、Claude Code 在下次启动会话时生效；Codex 修改后需点击卡片中的**「重启并应用」**以重启共享 daemon（可能中断运行中的 Codex 会话）。

> **[配图占位 · FIG-12]**：桌面端「设置 → 智能体（Agents）」页面（展示 4 类运行时配置卡片、可执行文件浏览选择、可用模型勾选与 `HTTPS_PROXY` 配置）。
