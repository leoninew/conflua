# Conflua

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)

Conflua 将频道消息投递给 Codex、Antigravity、Grok Build 和 Claude Code 会话。用户可通过桌面应用、Web 或 CLI 向成员分配任务、查看投递状态并接收结果。智能体可通过 MCP 或 CLI 参与协作。

![Conflua 架构图](help/content/illustrations/conflua-architecture.png)

## 快速开始

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载 Windows 或 macOS 桌面包。安装并登录要使用的智能体 CLI，然后按[快速开始](https://leoninew.github.io/conflua/guide/quickstart.html)创建聊天室、添加成员并完成一轮协作。

### 使用 /lead skill 统筹协作

在频道中选中负责统筹的成员，使用 `/lead` Skill 并发送任务要求。例如：

> 请使用 /lead skill 统筹推进任务文档 docs/plan/20261202-mobile-web-control.md。按中型开发任务配置并启动以下团队成员：前端开发A（codex，模型 group/gpt），前端开发B（claude，模型 group/ds[1m]），测试 （grok + magpie/group/ds），审查（antigravity，模型 gemini-4-hydrogen）。完成成员创建和启动，汇报各 Agent 状态及分工范围。

然后就可以向主责成员分配具体任务了。示例中的任务文档、运行时和模型需替换为实际可用的配置，更多步骤见[进阶操作](https://leoninew.github.io/conflua/guide/advanced.html#使用-lead-skill-统筹协作)。

![Lead 统筹成员创建并汇报团队状态与分工](help/content/illustrations/lead-skill-usage-2.png)

## 开发

### 环境

- Python 3.12+、uv。
- Node.js（版本见 `.node-version`）、Corepack；pnpm 版本由 `web/package.json` 固定。
- GNU Make 和 Bash；Windows 可使用 Git Bash。
- Go 1.24+（可选，仅构建或测试 `gate/` 远程网关时需要）。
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

前端地址为 `http://localhost:9080`，后端地址为 `http://127.0.0.1:9081`。后端默认使用 SQLite 并在启动时自动迁移，默认不开启代码重载（需要时可通过 `CONFLUA_SERVER__RELOAD=true` 或 `--reload` 启用）；PostgreSQL 等配置项见 [`.env.example`](.env.example)。

其他常用本地入口：`make desktop`（构建前端并启动桌面壳）、`make doc`（预览帮助文档 `http://127.0.0.1:9083/conflua/`）、`make migrate`（手动升级数据库结构）、`make gate-build`（构建 `gate/` 网关二进制）。

### 桌面应用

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

`make install` 安装 Conflua CLI，并为本机客户端分发包含 MCP 和 Skill 的插件；若只想更新已安装插件中的 Skill 与文件，运行 `make skill`。桌面应用启动时也会同步插件。同步后添加客户端会话以加载插件，详见[MCP 工具总览](https://leoninew.github.io/conflua/reference/mcp.html)。

## 检查与贡献

```bash
make check
make test
make gate-test   # 可选，测试 gate/ 远程网关
```

检查前后端类型、lint、格式和单元测试。提交要求见[贡献指南](CONTRIBUTING.md)。

## 文档

- [帮助站点](https://leoninew.github.io/conflua/)
- [变更记录](RELEASE.md) · [Changelog](RELEASE.en.md)

## 许可证

Conflua 采用 Apache License 2.0。[许可证全文](LICENSE)

随附的 SpecFlow Skill 采用 MIT 许可证。[SpecFlow 许可证](plugins/conflua/skills/specflow/LICENSE)
