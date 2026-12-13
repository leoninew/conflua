# Conflua

简体中文 | [English](README.en.md)

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)
[![Android](https://github.com/leoninew/conflua/actions/workflows/build-android.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-android.yml)

**多 PC 互联、全端覆盖的 Agent Team 协作工作台。**

Conflua 把运行在单台或多台开发机上的 **Codex、Antigravity、Grok Build 和 Claude Code** 组织成可分工、可追踪、可随时随地接管的智能体团队。每台 PC/Mac 保留本地代码、运行环境与会话上下文；你可以通过桌面应用、Android 原生应用、移动 Web / PWA、CLI 或 MCP 在任意终端切换多台设备并指挥协作。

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
      ├─ Codex / Antigravity / Grok / Claude          ├─ Codex / Antigravity / Grok / Claude
      └─ SQLite / PostgreSQL                          └─ SQLite / PostgreSQL
```

> **[配图占位 · FIG-01]**：Conflua 全景架构图（展示多台 PC/Mac 设备互联、局域网 LAN 直连与 Go Gate 网关双模穿透、桌面/Android/PWA 多端接入，以及每台开发机本地的 4 类 Agent 运行时与数据持久化）。

## 核心能力

- **异构 Agent Team 协作**：在同一项目与频道内同时编排 Codex、Antigravity、Grok Build、Claude Code 成员；支持 Git Worktree 目录隔离（同级目录 `<repo>-<slug>`）、嵌套成员分组、同目录跨频道原子迁移成员、实时终端查看与轮次打断、消息图片预览灯箱，以及频道任务树与只读依赖图（DAG）。
- **多 PC 设备互联与安全授权**：每台 PC/Mac 持有独立持久化设备身份（`~/.conflua/device.json`，ECDSA P-256），代码与会话始终留在宿主机；一台桌面即可切换并控制多台远端电脑（支持远程浏览宿主机目录、保留本机外观与语言）；支持局域网（LAN）直连与网关（GATE）穿透自动选路，PC 与 Android 端经任一通道完成一次 6 位码配对后，切至另一通道自动无感换证，支持按设备聚合撤销授权。
- **全端覆盖与移动体验**：提供 Windows / macOS 桌面应用、Android 原生应用（零延迟本地连接 Hub、Android Keystore 身份、系统 TTS 自动朗读与平滑切换）和可安装移动 Web / PWA；桌面与 Android 均支持基于 GitHub Releases 的 SHA-256 校验应用内更新。
- **CLI、MCP 与内置协作 Skill**：智能体通过标准 MCP 工具或 `conflua` CLI 参与协作，内置 `conflua`、`/lead`（任务统筹）与 `/specflow`（意图/计划/验证）三个 Skill；桌面启动时自动同步本机客户端插件，仓库通过智能体无关的 `agent.json` 统一管理插件清单。

## 下载与快速开始

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载对应平台安装包（附 `.sha256` 校验文件）：

| 端 | 安装包 | 说明 |
| --- | --- | --- |
| Windows x64 | `conflua-<version>-windows-x64.zip` | 解压后运行 `conflua.exe`（需 WebView2 Runtime） |
| macOS (Apple Silicon / Intel) | `conflua-<version>-macos-arm64.zip` / `macos-amd64.zip` | 解压后打开 `Conflua.app` |
| Android | `conflua-<version>-android.apk` | 安装原生外壳，通过 LAN 或 GATE 连接多台 PC |
| 移动 Web / PWA | 由目标 PC 或 Gate 托管 | 手机浏览器打开后可「添加到主屏幕」独立运行 |

按最短路径上手：

1. **跑通第一个 Agent Team**：安装并登录要使用的智能体 CLI（Codex / Antigravity / Grok Build / Claude Code），打开桌面应用（自动同步协作插件），按[5 分钟组建第一个 Agent Team](https://leoninew.github.io/conflua/guide/quickstart.html)创建项目、添加成员并完成一轮协作。
2. **连接多台 PC 与手机**：在目标 PC 的「设置 → 连接」复制局域网（LAN）或网关（GATE）地址，在另一台 PC 的设备切换器或 Android App 中粘贴并完成 6 位码配对，详见[多 PC 互联与远端控制](https://leoninew.github.io/conflua/multi-device/multi-pc.html)与[手机端指南](https://leoninew.github.io/conflua/multi-device/mobile.html)。

### 使用 `/lead` Skill 统筹团队

在频道中选中主责成员，输入 `/lead` 并描述目标与分工，例如：

```text
请使用 /lead skill 统筹推进任务文档 docs/plan/your-task.md。按中型开发任务配置并启动以下团队成员：前端开发A（codex，模型 <model>），后端开发（claude，模型 <model>），测试（grok，模型 <model>），审查（antigravity，模型 <model>）。在频道中创建任务与前置依赖，完成成员创建和启动后汇报各成员状态与分工范围。
```

更多用法见[使用 `/lead` 与 `/specflow` 统筹团队](https://leoninew.github.io/conflua/collaboration/skills-workflows.html)。

> **[配图占位 · FIG-02]**：桌面端工作台实景截图（展示顶栏设备与项目切换器、频道树与成员分组、`/lead` 统筹协作时间线，以及右侧详情/任务视图）。

## 本地开发与构建

### 环境要求

- Python 3.12+、[uv](https://docs.astral.sh/uv/)
- Node.js（版本见 `.node-version`）、Corepack（pnpm 版本由各子目录 `package.json` 固定）
- GNU Make 与 Bash（Windows 可用 Git Bash）
- Go 1.24+（可选，仅构建或测试 `gate/` 公网网关时需要）
- JDK 21 与 Android SDK 37（可选，仅构建 `mobile/` Android APK 时需要，详见 [`mobile/README.md`](mobile/README.md)）
- 已登录的目标智能体 CLI（`codex`、`agy`、`grok`、`claude`）

### 常用开发命令

```bash
make deps         # 安装锁定版本的后端、Web 与帮助站依赖
make web          # 启动 Web 前端开发服务器 (http://localhost:9080)
make webapi       # 启动 FastAPI 后端服务 (http://127.0.0.1:9081)
make desktop      # 构建前端并启动本地桌面壳
make doc          # 预览双语帮助文档 (http://127.0.0.1:9083/conflua/)
make migrate      # 手动执行数据库迁移（默认 SQLite；PostgreSQL 见 .env.example）
```

> 后端默认使用 SQLite 并自动迁移；默认不开启热重载（需要时设置 `CONFLUA_SERVER__RELOAD=true` 或传 `--reload`）。纯 Web 服务模式（`conflua serve`）下如需显示远程接入配置，请在 `.env` 设置 `CONFLUA_REMOTE_ACCESS__VISIBLE=true`。

### 打包、网关、Android 与插件分发

```bash
make binary           # 构建当前平台桌面应用与 ZIP (Windows x64 / macOS amd64 & arm64)
make gate-build       # 构建独立 Go Gate 网关二进制至 build/
make android-build    # 构建 Android APK（支持 variant=debug|release）
make install          # 安装 CLI 并按 agent.json 分发插件至本机已安装客户端
make skill            # 仅刷新已安装插件包内的 Skill 与文件
```

### 检查与测试

```bash
make check            # 前后端类型、lint 与格式检查（加 fix=1 自动修复）
make test             # 后端、agent 同步脚本与 Web 单元测试
make gate-test        # Go Gate 竞态测试与 go vet
make android-test     # Android 单元测试
```

提交规范与协作约定见[贡献指南](CONTRIBUTING.md)。

## 文档与发布

- **帮助站点**：[简体中文](https://leoninew.github.io/conflua/) · [English](https://leoninew.github.io/conflua/en/)
- **变更记录**：[RELEASE.md](RELEASE.md) · [RELEASE.en.md](RELEASE.en.md)
- **运维与开发文档**：[发布指南](docs/guide/releases.md) · [Android 外壳文档](mobile/README.md) · [数据库迁移指南](migrations/README.md)

## 许可证

- Conflua 采用 Apache License 2.0，见 [LICENSE](LICENSE)。
- 随附的 SpecFlow Skill 采用 MIT 许可证，见 [plugins/conflua/skills/specflow/LICENSE](plugins/conflua/skills/specflow/LICENSE)。
