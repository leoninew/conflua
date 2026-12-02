# Conflua

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)

Conflua 将频道消息投递给 Codex、Antigravity、Grok Build 和 Claude Code 会话。用户可通过桌面应用、Web 或 CLI 向成员分配任务、查看投递状态并接收结果。智能体可通过 MCP 或 CLI 参与协作。

## 快速开始

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载 Windows 或 macOS 桌面包。安装并登录要使用的智能体 CLI，再按[快速开始](help/content/guide/quickstart.md)创建聊天室、添加成员并完成一轮协作。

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

- Windows x64：需要 Microsoft Edge WebView2 Runtime，见 [Windows 桌面使用指南](docs/guide/windows-desktop.md)。
- macOS amd64（Intel）和 arm64（Apple Silicon）：使用系统 WKWebView，生成 `Conflua.app`，见 [macOS 桌面使用指南](docs/guide/macos-desktop.md)。两种架构分别使用对应架构的 Python 构建，不是 universal2 通用包。

### 分发 Agent 插件

```bash
make install
```

`make install` 为本机已安装的 Codex、Antigravity、Grok Build 和 Claude Code 分发同一个 Conflua 插件，内含 MCP 及 `conflua`、`lead`、`specflow` 三个 Skill。打包的桌面应用也会在启动时为这四个客户端后台同步插件。找不到客户端时自动跳过。同步后重新开启客户端会话以加载插件。源码安装的 MCP 默认连接 `http://127.0.0.1:9081`，可通过 `CONFLUA_URL` 覆盖。

在 Codex 中使用 `$conflua:specflow` 可启动意图、计划、实施和验证流程，使用 `$conflua:lead` 可由统筹角色承担任务主责（需求对齐、按需拉起或编排角色会话、派发与验收）。在 Conflua 频道内，主会话可以通过定向消息向频道成员交接任务，执行者将进度和交付证据记入项目文档。见 [Lead skill](plugins/conflua/skills/lead/SKILL.md) 与 [SpecFlow skill](plugins/conflua/skills/specflow/SKILL.md)。

已安装独立 SpecFlow 插件时，先更新 Conflua 插件并开启新会话，确认能发现其 `specflow` skill，再通过客户端的插件管理卸载独立插件。通过桌面应用安装的插件可随桌面包升级。已有的 `docs/intent`、`docs/plan`、`docs/task` 和 `docs/verification` 文档可继续使用。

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

- [协作手册](https://leoninew.github.io/conflua/)
- [架构与概念](help/content/index.md)
- [快速开始](help/content/guide/quickstart.md)
- [进阶操作](help/content/guide/advanced.md)
- [CLI 命令总览](help/content/reference/cli.md)
- [MCP 工具总览](help/content/reference/mcp.md)
- [常见问题](help/content/reference/troubleshooting.md)
- [Conflua 协作 Skill](plugins/conflua/skills/conflua/SKILL.md)
- [Lead 统筹 Skill](plugins/conflua/skills/lead/SKILL.md)
- [SpecFlow 流程 Skill](plugins/conflua/skills/specflow/SKILL.md)

## 许可证

项目许可证尚未确定。
