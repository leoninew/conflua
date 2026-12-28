# Intent / 意图：rust-parity-cutover

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I 终局与 M1 分界线验收门（Stage 5：100% Python 对等总验收与平稳切流）**。前置依赖：[20261228-rust-cli-and-mcp.md](20261228-rust-cli-and-mcp.md)、[20261228-rust-core-server.md](20261228-rust-core-server.md)、[20261228-rust-remote-access.md](20261228-rust-remote-access.md)、[20261228-rust-agent-runtimes.md](20261228-rust-agent-runtimes.md) 全部合入。
- **角色定位（M1 分界线守门员）**：本意图是**分界线之前的最后一步**。唯一目标是证明纯 Rust 后端与当前 Python 正式版达到 **100% 业务能力对等**，并将桌面默认 sidecar、打包脚本、无头服务端镜像与三平台 CI 平稳切至 Rust；同时保留 Python 后端源码作紧急回退逃生舱。**穿过本分界线并稳定运行后，才允许进入 Phase II（彻底 Tauri/Rust 原生化与清债）**。

## Scope / 范围

- **纳入本轮范围**：
  1. **100% Python 能力对等总验收**：在 Windows x64 与 macOS（`amd64`/`arm64`）上对 Rust 后端执行全量黑盒与端到端对等验收（数据直开、114 HTTP/SSE、55 MCP、CLI、`workspace_files`、消息高级检索、LAN/Gate/配对、四大 Agent、桌面控制面与更新器）；
  2. **桌面打包与三平台 CI 切流（仍沿用 D02 边界）**：更新 `scripts/desktop_build.py`、`scripts/desktop_restart.py`、`Makefile`、`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`，将桌面默认 sidecar 从 PyInstaller Python 切换为纯 Rust 二进制（保留一键切回 Python sidecar 的应急开关），并同步验证无头 `conflua-server` 容器镜像构建；
  3. **跨版本无感升级与资产契约**：严格兼容当前主线最新桌面发布资产命名（已去 `-tauri` 后缀的 Windows NSIS/ZIP、macOS `amd64`/`arm64` ZIP、Android APK 及 `.sha256`/`.sig`/`latest.json`），实测从存量 Python sidecar 版无缝升级至 Rust sidecar 版，并验证回退安全性；
  4. **实测基准对比报告**：按统一口径产出 macOS arm64 与 Windows x64 的包体、冷启、RSS 与 GUI 总内存对照数据。
- **明确不纳入范围（严格推迟到分界线后 Phase II）**：
  - 拆除 D02 sidecar 边界或把后端进程内并入 Tauri 2 单进程（Stage 6）；
  - 删减任何既有功能、重构业务架构、修改 API/Schema、退役 `src/conflua/` 或迁移 `gate/`（Stage 7）。

## Acceptance criteria / 验收标准

- **A01（100% 能力与契约对等——M1 分界线硬门禁）**：相对当前 Python 正式版，在 Windows x64 与 macOS 上实现零功能缺失、零协议漂移、零数据损坏：
  - 数据直开：`conflua.db`、`remote_access.db`、`device.json`、`preferences.json`、`.env.{debug,release}` / `~/.conflua/.env` 与 PostgreSQL 租户 Schema；
  - 全部接口：114 条 HTTP/WS/SSE、CLI 全命令树、55 个 stdio MCP 工具、离线 `migrate`/`worktree`、`workspace_files` 与高级消息检索；
  - 桌面与多端：D02 握手、`/local/desktop/*` 四重守卫、单实例、退出确认、托盘中英同步、LAN/Gate/配对、四大 Agent 真实回合。
- **A02（跨版本无感升级与回退验证）**：存量 Python sidecar 桌面版可通过标准应用内更新（Windows ZIP 原子替换 / NSIS `latest.json` minisign 验签、macOS `.app` 原地替换）无缝升级至 Rust 版，升级后数据、配对与 macOS TCC 授权（同 `.p12` 证书）完整延续；异常回退旧版不损库。
- **A03（三平台签名打包与冒烟全绿）**：Windows x64 与 macOS `amd64`/`arm64` CI 签名构建、`codesign --verify --deep --strict`、`lipo -archs`、`validate_updater_manifest` 及 `make desktop-smoke` 全部通过。
- **A04（量化收益达标与文档同步）**：包体、CLI/MCP 冷启、sidecar 就绪时间与内存收益达到预期并落盘；更新指南与帮助文档，无断链与泄露。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 3 条子任务：`T01` 桌面打包/无头镜像/CI 切流与升级布局兼容、`T02` 双平台 100% Python 对等与跨版本升级总验收、`T03` 基准对比报告与文档同步。

## Questions and decisions / 未决问题与决定

- **D01（M1 分界线纪律）**：本阶段不融合 Tauri 单进程、不删 Python 源码、不做架构减法，确保切流变量单一、随时可回退。
- **Q01（存量 macOS/Windows 更新器目录布局兼容）**：切流前必须核验存量客户端 `validate_desktop_archive()` 对 `_internal/` 等目录结构的校验逻辑，必要时保留兼容过渡布局或先发一版放宽校验，杜绝自动更新断链。
- **Q02（静态资源打包形态）**：`web/dist`、`plugins/conflua`、`migrations/`、`config/conflua.yaml` 在 Phase I 采用内嵌（`rust-embed`）还是随应用资源目录平铺，需结合现有插件读取与更新校验拍板。

## Risks and review / 风险与审查记录

- **风险**：
  - 存量客户端更新器对旧 PyInstaller 目录结构（如 `_internal/`）的强断言若未提前兼容，会导致老版本自动升级失败；
  - Windows ZIP/NSIS 覆盖安装后残留旧 `_internal/` 文件可能造成磁盘冗余，需验证覆盖清理策略。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
