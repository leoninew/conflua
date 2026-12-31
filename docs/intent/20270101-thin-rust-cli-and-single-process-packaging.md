# Intent / 意图：thin-rust-cli-and-single-process-packaging

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段二 / Flow 2.3**（前置依赖：Flow 2.2）。
- **目标定位（对等实现与体量收敛）**：在完成单进程 Tauri 桌面融合后，彻底剥离 `crates/conflua-cli` 中不再需要的 `desktop-host` 与服务端依赖（`conflua-http`/`conflua-desktop-host`/`conflua-desktop-runtime`/`axum`），产出极薄的 `conflua-cli` 二进制（目标 ~5–7 MiB，保持全部 CLI/57 MCP/离线工具与 Claude Hook 100% 对等）；同步适配桌面打包、签名、冒烟与升级链，在**保持存量客户端 100% 无感原地升级**的前提下兑现单进程体量、冷启与内存二次收益。
- **现状问题**：当前 `conflua-cli` 仍打包完整 `axum` + `conflua-http` + `conflua-runtimes` + `conflua-remote`（~21.5 MiB），导致桌面包内 `conflua`（单进程含服务端）与 `conflua-cli` 存在双份重复代码与依赖体积；同时 `scripts/desktop_build.py` 的冒烟仍验证旧 D02 sidecar 握手。

## Scope / 范围

- **纳入本轮范围**：
  1. **极薄 `conflua-cli` 拆离**：
     - 删除 `crates/conflua-cli/src/desktop_host.rs` 及 `Commands::DesktopHost` 子命令；
     - 从 `crates/conflua-cli/Cargo.toml` 移除 `conflua-http`、`conflua-desktop-host`、`axum` 等服务端依赖，仅保留 `conflua-domain`、`conflua-storage`（专供离线 `migrate`）、`reqwest`/`tokio-tungstenite`（HTTP/WS 客户端）、`clap`、57 工具 stdio MCP、离线 `worktree`/`codex`/`agy` 诊断与 `hook claude-session-start`；
     - 核对 `crates/conflua-domain/src/sidecar.rs` 若全仓无引用则标记或清理（保持 `conflua-server` 独立无头服务端 100% 不受影响）。
  2. **桌面打包、签名、冒烟与升级链适配**：
     - 更新 `scripts/desktop_build.py` 与 `scripts/desktop_restart.py`：
       - 保留升级兼容文件布局：Windows `dist/conflua/{conflua.exe,conflua-cli.exe,_internal/resources/...}`；macOS `dist/Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/{conflua-cli,_internal/resources/...}}`；
       - 单进程 `conflua` 在运行时从 `<exe_dir>/_internal/resources/`（Windows）与 `<exe_dir>/../Resources/backend/_internal/resources/`（macOS）解析打包静态前端、托盘图标与内置插件（兼顾源码开发态回退）；
       - 更新 `make desktop-smoke`：移除旧 `conflua-cli desktop-host --shell tauri` D02 握手冒烟，改为验证 ① 打包态薄 `conflua-cli --version`/`--help`/stdio MCP 全量工具握手、② 打包态 `conflua-cli` 零意外外部动态库（macOS `otool -L` 零 OpenSSL）、③ 单进程 `Conflua` 架构/签名/资源完整性与隔离运行态启动校验（受控非交互或无头探活验证）；
     - 同步适配 `tests/unit/packaging/test_desktop_{build,restart}.py`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml` 与 `tests/contract/`（移除废弃的 `test_desktop_host_d02.py`）。
  3. **量化收益基线与文档同步**：
     - 实测并记录 Phase II 单进程版 vs Phase I Rust sidecar 版的 `conflua-cli` 体积、`Conflua.app`/ZIP 体积、冷启耗时与空载 RSS；
     - 用现网 Phase I 的 `validate_desktop_archive()` 逻辑实测校验真实产出的 Phase II ZIP 归档；
     - 更新 `desktop/README.md`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`README.md`、`README.en.md`。
- **明确不纳入范围**：
  - 不改变 13 项正式 Release 资产命名契约（Windows NSIS/ZIP、macOS `amd64`/`arm64` ZIP、Android APK）；
  - 不开展 `gate/` Rust 化（留待阶段三）。

## Acceptance criteria / 验收标准

- **A01（极薄 `conflua-cli` 依赖洁净且能力 100% 对等）**：`cargo tree -p conflua-cli` 不再包含 `axum`、`conflua-http`、`conflua-runtimes`、`conflua-remote`、`conflua-desktop-host`；`conflua-cli` release 体积较 Phase I（21.53 MiB）大幅缩减（目标 ≤ 10 MiB，理想 5–7 MiB）；全部 CLI 命令、57 工具 stdio MCP、离线 `migrate`/`worktree`/`codex`/`agy` 与 Claude Hook 契约测试 100% 通过。
- **A02（老版本无感原地升级 100% 通过）**：本机真实打包产出的 `dist/Conflua.app` 与 `dist/conflua-<ver>-macos-arm64.zip` 通过 `conflua_desktop_host::update::archive::validate_desktop_archive()` 校验、SHA-256 校验、`codesign --verify --deep --strict`、`lipo -archs` 与 `otool -L` 零 OpenSSL 检查；Windows 布局单测同步验证 `conflua/{conflua.exe,conflua-cli.exe,_internal/*}` 完整。
- **A03（单进程打包冒烟与量化收益实测）**：隔离 `HOME` 下 `make desktop-build` 与 `make desktop-smoke` 一次通过；输出单进程 vs Phase I 终版体量/冷启/RSS 对照数据且较 Phase I 进一步收敛。
- **A04（全仓门禁与文档全绿）**：`make check`、`make test`、全量 Rust 契约测试与 CI YAML 校验全绿，文档零断链。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时按 3 个顺序步骤推进（单一计划）：① 剥离 `crates/conflua-cli` 服务端依赖并核实 `desktop/` 打包态资源解析路径；② 适配 `scripts/desktop_build.py`/`desktop_restart.py`/CI/打包单测与清理 `test_desktop_host_d02.py`；③ 本机真实打包、隔离冒烟、升级校验、基准实测与文档同步。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（双平台统一保留薄 `conflua-cli` 与 `_internal/resources/` 布局）**：Windows 遵循 PE GUI/Console 隔离保留 `conflua/conflua-cli.exe`，macOS 同样保留 `Conflua.app/Contents/Resources/backend/conflua-cli` 与 `_internal/resources/`，一举满足跨平台布局统一、Agent CLI/MCP 无 AppKit 跳动调用，以及存量 Phase I / 历史客户端 `validate_desktop_archive()` 100% 无感原地升级。
- **D02（打包态资源解析双路径）**：`conflua-desktop-runtime` 与 `conflua-runtimes::plugin_sync` 同时识别 Windows 布局（`<exe_dir>/_internal/resources`）与 macOS 单进程主二进制布局（`<exe_dir>/../Resources/backend/_internal/resources`），兼容开发态源码目录回退。
- **D03（`conflua-cli` 保留离线 `migrate`）**：`conflua-cli` 继续保留 `conflua-storage` 以支持离线 `conflua migrate`（与既有 CLI 契约及无头分权部署手册保持 100% 对等）。

## Risks and review / 风险与审查记录

- **风险**：
  1. `conflua-cli` 保留 `conflua-storage`（含 `sqlx` SQLite + Postgres）后最终 release 体积可能落在 ~7–10 MiB 区间（仍较 21.5 MiB 缩减 >50%），以实测数据为准并确保彻底去除 `axum`/`conflua-http`/`conflua-runtimes`/`conflua-remote`；
  2. macOS 单进程主二进制位于 `Contents/MacOS/conflua`（原 sidecar 位于 `Contents/Resources/backend/conflua-cli`），资源与插件相对路径变化须在单测与真实 `Conflua.app` 冒烟中双重实证。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段二 Flow 2.3，前置 Flow 2.2，无待定项。
