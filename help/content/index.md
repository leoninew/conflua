# 概览与全景架构

Conflua 是**多 PC 互联、全端覆盖的 Agent Team 协作工作台**。

它把运行在单台或多台开发机上的 **Codex、Antigravity、Grok Build 和 Claude Code** 组织进统一的「项目」与「频道」，让你像带工程团队一样分配任务、隔离目录、查看实时终端与依赖进度，并在另一台电脑、Android 手机或移动浏览器上随时切换并接管协作。

## Conflua 解决什么问题

- **跨运行时组成 Agent Team**：不同智能体擅长不同环节（如规划、编码、测试、审查）。Conflua 让它们在同一个频道内通过显式 `@` 提及、成员分组、任务树和消息时间线协同工作，而不是在多个孤立终端间手动复制粘贴。
- **多台开发机统一接管**：很多开发者同时拥有公司台式机、家用主机、MacBook 或远程开发机。每台机器上的 Conflua 把代码、Agent 运行时和历史会话保留在本地，通过独立设备身份、局域网（LAN）直连或网关（GATE）穿透对外提供安全接入，一台桌面或一部手机就能切换管理所有设备。
- **全端一致的协作闭环**：提供 Windows / macOS 桌面应用、Android 原生应用（本地连接 Hub + 原生 TTS 朗读）、移动 Web / PWA，以及供脚本与智能体直接调用的 CLI 与 MCP 工具。

## 全景架构

```text
  [Windows / macOS 桌面端]   [Android App (本地 Hub)]   [移动 Web / PWA]
             \                         |                         /
              +-------- LAN 直连 (http://) / GATE 网关 (https://) --------+
                                       |
               +-----------------------+-----------------------+
               |                                               |
      [开发机 A · Conflua]                            [开发机 B · Conflua]
      ├─ 独立设备身份 (~/.conflua/device.json)        ├─ 独立设备身份 (~/.conflua/device.json)
      ├─ 项目 / 频道 / Git Worktree                   ├─ 项目 / 频道 / Git Worktree
      ├─ 任务树与依赖图 (DAG) / 投递队列              ├─ 任务树与依赖图 (DAG) / 投递队列
      ├─ Codex (共享 daemon)                          ├─ Codex (共享 daemon)
      ├─ Antigravity / Grok Build (受管 ACP)          ├─ Antigravity / Grok Build (受管 ACP)
      ├─ Claude Code (受管 stream-json)               ├─ Claude Code (受管 stream-json)
      └─ SQLite (默认) 或 PostgreSQL                  └─ SQLite (默认) 或 PostgreSQL
```

> **[配图占位 · FIG-01]**：Conflua 全景架构图（展示多台 PC/Mac 宿主机、LAN/GATE 双模通道、桌面端/Android App/PWA 多端客户端，以及每台宿主机内的 4 类智能体运行时与数据存储）。

### 关键架构边界

- **本地优先、数据留在宿主机**：代码仓库、Agent 进程、会话记录和协作数据库都运行在目标 PC/Mac 本地。公网网关（Go Gate）只负责中继 HTTPS/WSS 流量与签发 `HttpOnly` 会话 Cookie，不持久化你的聊天内容、设备私钥或业务数据。
- **多运行时统一编排**：Codex 通过共享 daemon 接入；Antigravity 和 Grok Build 通过受管 ACP 会话接入；Claude Code 通过受管 `stream-json` 会话接入。智能体统一通过 Conflua MCP 或 `conflua` CLI 读上下文、发消息和管理频道任务。
- **默认开箱即用**：桌面应用默认内置 SQLite 数据库并自动执行表结构迁移；需要集中式数据库时，单实例服务端也可在 `~/.conflua/.env` 配置 `CONFLUA_DATABASE__URL` 切换至 PostgreSQL。

## 最短阅读路径

- **首次安装与跑通团队协作**：依次阅读 [下载与安装](./getting-started/install.md) → [准备智能体与插件同步](./getting-started/agents.md) → [5 分钟组建第一个 Agent Team](./guide/quickstart.md)。
- **理解核心对象与界面术语**：查看 [核心概念与术语](./overview/concepts.md)。
- **连接多台 PC 或用手机远程指挥**：查看 [多 PC 互联与远端控制](./multi-device/multi-pc.md) 与 [手机端（Android App 与 PWA）](./multi-device/mobile.md)。
- **自动化或排查问题**：查看 [CLI 命令总览](./reference/cli.md)、[MCP 工具与插件布局](./reference/mcp.md) 与 [常见问题与排障](./reference/troubleshooting.md)。
