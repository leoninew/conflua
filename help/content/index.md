# 概览与全景架构

Conflua 把跑在单台或多台电脑上的 **Codex、Antigravity、Grok Build 和 Claude Code** 拉进同一个工作台协作。

每台电脑管好自己的代码、工具链和智能体会话；你可以像带研发团队一样建项目、分频道、拆任务、看实时终端，也能在另一台电脑、Android 手机或手机浏览器里随时切过去接管进度。

## 为什么用 Conflua

- **让不同智能体在一个频道里配合**：规划、写代码、跑测试、做审查可以交给各自擅长的模型。在频道里直接 `@` 成员或分组派活，不用在好几个终端之间来回复制粘贴。
- **一台设备管多台开发机**：公司台式机、家用电脑、MacBook 各自跑本地 Conflua，代码和会话都不离开原机器；通过局域网直连或公网网关，一台桌面或一部手机就能随时切换控制。
- **桌面、手机、脚本都能用**：提供 Windows / macOS 桌面应用、Android 原生应用（内置本地连接 Hub 与语音朗读）、可安装到主屏的移动 Web / PWA，以及给脚本和智能体用的 CLI 与 MCP 工具。

## 全景架构

![Conflua 全景架构](./illustrations/conflua-architecture.png)

### 三个关键边界

- **代码和数据留在原电脑**：仓库文件、Agent 进程、会话历史和数据库都在目标 PC/Mac 本地。公网网关（Go Gate）只负责转发 HTTPS/WSS 流量并签发 `HttpOnly` 会话 Cookie，不存聊天记录、业务数据或设备私钥。
- **统一接入 4 类运行时**：Codex 走共享 daemon；Antigravity 和 Grok Build 走受管 ACP 会话；Claude Code 走受管 `stream-json` 会话。智能体都通过 Conflua MCP 或 `conflua` CLI 读上下文、发消息和改任务。
- **默认 SQLite，按需切 PostgreSQL**：桌面版开箱内置 SQLite 并自动升级表结构；需要独立数据库时，在 `~/.conflua/.env` 配置 `CONFLUA_DATABASE__URL` 即可连 PostgreSQL。

## 最短阅读路径

- **首次安装与跑通团队协作**：依次阅读 [下载与安装](./getting-started/install.md) → [准备智能体与插件同步](./getting-started/agents.md) → [5 分钟组建第一个 Agent Team](./guide/quickstart.md)。
- **理解核心对象与界面术语**：查看 [核心概念与术语](./overview/concepts.md)。
- **连接多台 PC 或用手机远程指挥**：查看 [多 PC 互联与远端控制](./multi-device/multi-pc.md) 与 [手机端（Android App 与 PWA）](./multi-device/mobile.md)。
- **自动化或排查问题**：查看 [CLI 命令总览](./reference/cli.md)、[MCP 工具与插件布局](./reference/mcp.md) 与 [常见问题与排障](./reference/troubleshooting.md)。
