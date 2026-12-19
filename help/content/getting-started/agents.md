# 准备智能体与插件同步

Conflua 调度的是你电脑上已经装好并登录的智能体 CLI。装好其中任意 1 个或几个就能开始用；即使本机没有安装 Node.js / npm，也可以在桌面端 **设置 → 智能体** 中查看各智能体的官方原生安装命令，并在确认授权后一键安装。

## 安装并登录智能体

| 智能体 | 命令 | 怎么检查是否就绪 |
| --- | --- | --- |
| **Codex** | `codex` | 运行 `codex login` 登录，用 `codex login status` 核对（[安装指南](https://developers.openai.com/codex/cli/)） |
| **Antigravity** | `agy` | 运行 `agy --version` 确认可用，再运行 `agy` 完成登录（[安装指南](https://antigravity.google/docs/getting-started?tab=cli)） |
| **Grok Build** | `grok` | 运行 `grok login` 登录（[安装指南](https://docs.x.ai/build/overview)） |
| **Claude Code** | `claude` | 运行 `claude` 登录，用 `claude auth status` 核对（[安装指南](https://docs.anthropic.com/en/docs/claude-code/overview)） |

- **如果同时用 ORCA 跑 Codex**：请在 ORCA 里关掉「每个 Codex 终端使用独立服务器」，否则 Conflua 看不到你在共享 daemon 里打开的会话。
- **忙碌与离线恢复**：成员正在跑上一轮任务时，新发的消息会在 Conflua 里排队等当前轮次结束再送进去；成员离线后可以点「恢复」接回原会话。

## 插件会自动同步

每次启动 Conflua（包括桌面安装包以及从源码运行的 `make desktop` / `make webapi`），都会在后台把自带 Conflua 插件（包含 MCP 工具和 `conflua` / `/lead` / `/specflow` 三个 Skill）自动同步到电脑上已安装的客户端，没装的客户端会自动跳过。

- 同步完成后，**新启动的智能体会话**就会自动带上这些工具。
- 从源码开发时，如需在终端直接使用 `conflua` 命令可运行 `make install` 安装可编辑 CLI；只想覆盖刷新已安装插件包中的 Skill 文件可运行 `make skill`。

## 在设置里调整路径、模型和代理

打开桌面端 **设置 → 智能体（Agents）**，可以按运行时单独配置：

- **安装状态检测与一键安装**：每张智能体卡片都会自动检测当前 CLI 是否可用并展示版本号与解析路径。未安装时会自动展开适配当前系统的官方免 Node 原生安装命令（可复制，也可在确认授权弹窗后由 Conflua 在本机一键安装或重装，并自动沿用该智能体已保存的 `HTTPS_PROXY`）；装完会自动刷新检测并同步 Conflua 插件，点击「打开终端登录」完成账号认证即可使用。
- **可执行文件路径**：默认自动从系统 `PATH` 和各智能体官方默认目录查找；如果自定义路径失效但默认位置已有可执行文件，可一键采纳检测路径，也可点浏览手动选择。
- **权限策略**：设置 Conflua 新建会话时的默认权限（例如 Codex 新建会话默认允许直接读写工作目录，不用每步确认）。
- **可用模型白名单**：只勾选你想在添加成员时看到的模型；全不选则显示该运行时返回的全部模型。
- **独立代理（`HTTPS_PROXY`）**：填写 `http://` 或 `https://` 代理地址，留空则沿用系统环境。Antigravity、Grok Build、Claude Code 下次启动会话生效；Codex 改完后要点卡片上的**「重启并应用」**（会重启共享 daemon，可能中断正在运行的 Codex 会话）。

![桌面端「设置 → 智能体」界面：配置 CLI 路径、权限策略、代理与可用模型白名单](../illustrations/desktop-settings-agents-zh.png)
