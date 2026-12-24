# Conflua

简体中文 | [English](README.en.md)

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)
[![Android](https://github.com/leoninew/conflua/actions/workflows/build-android.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-android.yml)

Conflua 把跑在单台或多台电脑上的 **Codex、Antigravity、Grok Build 和 Claude Code** 拉进同一个工作台协作。每台电脑管好自己的代码和会话；你可以在 Windows / macOS 桌面端、Android App 或手机浏览器里随时切换多台开发机，分任务、看活动、接管进度。

<table>
  <tr>
    <td width="50%" align="center">
      <img src="portal/src/images/portal-hero-zh.png" alt="Conflua 多智能体频道与多端协同" />
      <br />
      <sub><b>多智能体频道</b>：频道协作、投递回执、多 PC 切换与 Android 同步</sub>
    </td>
    <td width="50%" align="center">
      <img src="portal/src/images/portal-dag-zh.png" alt="Conflua 任务列表与依赖图" />
      <br />
      <sub><b>任务依赖图</b>：任务列表、父任务分组 DAG 与任务详情联动</sub>
    </td>
  </tr>
</table>

## 架构与原理

Conflua 采用「本地主机托管 + 多端按需接入」架构：

- **数据与会话留在本机**：每台开发机独立管理自己的代码、Git Worktree 与智能体会话，消息通过统一队列按成员精确投递。
- **局域网直连或网关中继**：内网通过局域网（LAN）直连；跨网或移动访问由开发机主动连出至 **Conflua Gate** 转发（可自建），无需路由器开端口。
- **6 位码配对与本地授权**：新设备经主机 6 位码批准后即可通用局域网与网关，授权保存在主机本地且随时可撤销。

![Conflua 全景架构](help/content/illustrations/conflua-architecture.png)

## 快速开始

1. 从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载 Windows NSIS 安装包（`-tauri-setup.exe`）、macOS 应用包（`-tauri.zip`）或 Android APK。
2. 安装并登录你要用的智能体 CLI（桌面端启动时会自动同步 Conflua 插件和 MCP）。
3. 按 [5 分钟组建第一个 Agent Team](https://leoninew.github.io/conflua/guide/quickstart.html) 建项目、拉成员并跑通第一轮协作；需要连多台电脑或手机，看 [多 PC 互联](https://leoninew.github.io/conflua/multi-device/multi-pc.html) 与 [手机端指南](https://leoninew.github.io/conflua/multi-device/mobile.html)。

### 用 `/lead` 让一位成员统筹团队

在频道选中负责统筹的成员，输入 `/lead` 写明目标和分工即可，例如：

```text
请使用 /lead skill 统筹推进 docs/plan/your-task.md。配置以下成员：前端（codex）、后端（claude）、测试（grok）、审查（antigravity）。建好频道任务和前置依赖，启动后汇报各成员状态和分工。
```

详细用法见 [使用 `/lead` 与 `/flow` 统筹团队](https://leoninew.github.io/conflua/collaboration/skills-workflows.html)（插件另内置 `/check` 质量门禁与 `/commit` 规范提交）。

## 本地开发

需要 Python 3.12+（uv）、Node.js（见 `.node-version`，pnpm 由各目录固定）、Rust 1.90+（含 `rustfmt` / `clippy`，用于 `desktop/` Tauri 2 外壳及 `make check` / `make test`）以及 GNU Make / Bash。构建公网网关另需 Go 1.24+，构建 Android 另需 JDK 21 与 Android SDK 37（见 [`mobile/README.md`](mobile/README.md)）。

```bash
make deps               # 安装后端、Web 与帮助站依赖
make web                # 启动前端开发服务 (http://localhost:9080)
make webapi             # 启动后端服务 (http://127.0.0.1:9081，默认 SQLite)
make desktop-dev        # 构建前端并启动开发态桌面应用（Tauri 2）
make doc                # 预览中英帮助文档 (http://127.0.0.1:9083/conflua/)
make check              # Python / Web / Rust 类型、lint 与格式检查
make test               # 运行后端、Web 与 Rust 单元测试
```

打包与分发：`make desktop-build`（Windows `dist/conflua` 目录构建与冒烟；macOS `dist/Conflua.app` + `-tauri.zip` + `.sha256`）、`make desktop-bundle`（Windows 签名 NSIS 安装包 + `.sig` + `latest.json` + `.sha256`，本地无私钥可加 `unsigned=1`）、`make desktop-smoke`（打包 CLI / stdio MCP / sidecar 冒烟）、`make desktop-restart`（本地重建并重启桌面端）、`make gate-build`（Go Gate 网关）、`make android-build`（Android APK）、`make install`（安装全局可编辑 `conflua` CLI；自带插件在 `make desktop-dev` / `make webapi` 与桌面版启动时自动同步）、`make uninstall`（卸载 CLI、插件及市场注册）。macOS 固定自签证书配置见 [`docs/guide/macos-signing-release.md`](docs/guide/macos-signing-release.md)，提交规范见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 文档与许可证

- **使用手册**：[简体中文](https://leoninew.github.io/conflua/) · [English](https://leoninew.github.io/conflua/en/)
- **变更记录**：[RELEASE.md](RELEASE.md) · [RELEASE.en.md](RELEASE.en.md)
- **许可证**：[Apache License 2.0](LICENSE)。
