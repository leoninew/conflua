# Conflua

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)

Conflua 将频道消息投递给 Codex、Antigravity、Grok Build 和 Claude Code 会话。用户可通过桌面应用、Web 或 CLI 向成员分配任务、查看投递状态并接收结果。智能体可通过 MCP 或 CLI 参与协作。

## 快速开始

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载 Windows 或 macOS 桌面包。安装并登录要使用的智能体 CLI，然后按帮助站的指南创建聊天室、添加成员并完成一轮协作。[快速开始](https://leoninew.github.io/conflua/guide/quickstart.html)

### 使用 /lead skill 统筹协作

在频道中选中负责统筹的成员，使用 `/lead` Skill 并发送任务要求。例如：

```text
请使用 /lead skill 统筹推进任务文档 docs/plan/20261202-mobile-web-control.md。按中型开发任务配置并启动以下团队成员：前端开发A（codex，模型 group/gpt），前端开发B（claude，模型 group/ds[1m]），测试 （grok + magpie/group/ds），审查（antigravity，模型 gemini-4-hydrogen）。完成成员创建和启动，汇报各 Agent 状态及分工范围。
```

示例中的任务文档、运行时和模型需替换为实际可用的配置。更多步骤见[进阶操作](https://leoninew.github.io/conflua/guide/advanced.html#使用-lead-统筹协作)。

![Lead 统筹成员创建并汇报团队状态与分工](help/content/illustrations/lead-skill-usage.png)

## 开发

### 环境

- Python 3.12+、uv。
- Node.js（版本见 `.node-version`）、Corepack；pnpm 版本由 `web/package.json` 固定。
- GNU Make 和 Bash；Windows 可使用 Git Bash。
- Codex 会话功能需要已认证的 Codex CLI 及共享 daemon。Antigravity、Grok Build 和 Claude Code 分别使用已认证的 `agy`、`grok` 和 `claude`。

### 本地开发

```bash
make deps
```

在两个终端分别启动：

```bash
make web    # 前端
make webapi # 后端
```

前端地址为 `http://localhost:9080`，后端地址为 `http://127.0.0.1:9081`。开发配置默认启用代码重载，并在启动时自动迁移 SQLite。

### 桌面应用

从源码启动：

```bash
make desktop
```

在目标平台构建桌面应用与 ZIP：

```bash
make binary
```

- Windows x64 需要 Microsoft Edge WebView2 Runtime。
- macOS 使用系统 WKWebView，生成 `Conflua.app`。Intel 和 Apple Silicon 分别使用对应架构的 Python 构建。

### 分发 Agent 插件

```bash
make install
```

`make install` 安装 Conflua CLI，并为本机客户端分发包含 MCP 和 Skill 的插件。桌面应用启动时也会同步插件。同步后新建客户端会话以加载插件。[插件与 MCP](https://leoninew.github.io/conflua/reference/mcp.html)

## 配置与数据

`make web`、`make webapi` 和 `make migrate` 默认使用 `dev` profile，可通过 `profile=<名称>` 覆盖。配置位于 `config/conflua.yaml` 和 `.env.<profile>`，环境变量优先。默认后端为 SQLite，`database.path` 指定数据库文件，默认值为 `./data/conflua.db`。迁移方式见[迁移指南](migrations/README.md)。

两个后端均使用 `data.directory` 存放图片、worktree 和文件锁，默认目录为 `./data`，投递锁固定为该目录下的 `conflua.dispatch.lock`。部署时可通过 `CONFLUA_DATA__DIRECTORY` 指定可持久化的目录。

单实例服务端也支持 PostgreSQL。设置 `CONFLUA_DATABASE__BACKEND=postgresql`，通过 `CONFLUA_DATABASE__DSN` 指定专用数据库。首次启动前运行 `uv run --locked --extra postgres python -m conflua.migrate`，再用同一配置运行 `uv run --locked --extra postgres python -m conflua.server`。镜像内直接使用 `python -m conflua.migrate`。权限、连接池和备份恢复步骤见[PostgreSQL 部署指南](migrations/README.md#postgresql-服务端)。

## 开发与贡献

```bash
make check
make test
```

检查前后端类型、lint、格式和单元测试。提交要求见[贡献指南](CONTRIBUTING.md)。

## 文档

- [帮助站点](https://leoninew.github.io/conflua/)
- [变更记录](RELEASE.md) · [Changelog](RELEASE.en.md)

## 许可证

Conflua 采用 Apache License 2.0。[许可证全文](LICENSE)

随附的 SpecFlow Skill 采用 MIT 许可证。[SpecFlow 许可证](plugins/conflua/skills/specflow/LICENSE)
