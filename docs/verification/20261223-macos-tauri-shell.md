# Verification / 验证：macos-tauri-shell

最后修改时间: 2026-12-23 18:18:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- 对照 [20261223-macos-tauri-shell.md](../intent/20261223-macos-tauri-shell.md)（`Accepted`，A01–A05）、[20261223-macos-tauri-shell.md](../plan/20261223-macos-tauri-shell.md)（`Accepted`，修订 1，D01–D05）及子任务文档 [T01-macos-bundle-and-parity.md](../task/20261223-macos-tauri-shell/T01-macos-bundle-and-parity.md)，在工作目录 `D:/SourceCodes/mywork/conflua-tauri`、分支 `conflua/tauri`（基线 `ee3f6c86`，版本 `0.228.0`）上分两阶段完成 T26 独立验收：
  - **实现提交**：
    - `7798ec8f` `feat(desktop): add macOS Tauri shell bundle, parity and CI`（涵盖 T24 Rust 外壳条件编译/资源路径解析/`RunEvent::Reopen`/`tray.rs`/非签名 `tauri.conf.json` 与 T25 `backend.spec`/`scripts/desktop_build.py`/`host/update/archive.py`/`build-desktop.yml` 双架构矩阵/`docs/guide/macos-desktop.md` 与 `desktop/icons/conflua-macos.png`；阶段 1 审计指出的 `docs/guide/macos-desktop.md` 托盘措辞偏差已于提交前同步修正）。
    - `4a093dc2` `test(desktop): pass explicit Windows system in Tauri build unit test`（首轮远端 CI Run `51292719067` 在 `Build macos-amd64` 检出既有单测 `test_build_tauri_package_runs_web_pyinstaller_cargo_and_copies_shell` 未显式传 `system="windows"`，补齐 1 行后双平台测试确定性通过）。
  - **阶段 1（本地代码审计与门禁回归）**：完成 T24/T25 全量代码与条件编译审计、YAML 校验、本地 Python / Rust 全量门禁、Windows Tauri 重打与 PyWebView 双版冒烟回归及 `web/`/`mobile/` 零改动核验，零阻断通过。
  - **阶段 2（远端 6 平台 GitHub Actions 实跑复核与验证落盘）**：经 `gh run view` / `gh api` 独立核实 commit `4a093dc2` 对应 `Build desktop` Run `51297235011` 全部 6 个构建任务（含 `Build macos-amd64-tauri` 与 `Build macos-arm64-tauri`）及 `Help Pages` Run `51297233651` 全部 `success`，并核验双架构未签名 artifact 命名、大小及与 `release` job 严格隔离。
- **合理偏差记录**：原计划 D03 与 T01 拟对 macOS 托盘采用单色模板图标（`icon_as_template(true)`）；实际实施时核实后端 `host/tray.py` 渲染彩色 `conflua.png` 与橙色（`#f97316`）未读红点，开启模板模式会导致 AppKit 将图标抹平为单色轮廓并掩盖未读红点，因此 `desktop/src/tray.rs:88,158` 显式采用 `icon_as_template(false)`，并已在 `desktop/README.md` 与 `docs/guide/macos-desktop.md` 同步说明。
- **可写范围与纪律**：T26 阶段 2 仅撰写本验证文档并补全 `T01-macos-bundle-and-parity.md`「交付与验证证据」；未修改任何实现或测试代码，未执行 `git commit`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 1. **GitHub Actions 双架构实跑全绿**：Run [`51297235011`](https://github.com/leoninew/conflua/actions/runs/51297235011)（commit `4a093dc2`）中，`Build macos-amd64-tauri`（`macos-15-intel`，Job `158483208425`）与 `Build macos-arm64-tauri`（`macos-15`，Job `158483129220`）均 **`success`**，分别产出 workflow artifact `macos-tauri-conflua-0.228.0-macos-amd64-tauri`（ID `17648741074`，`47,147,737` 字节）与 `macos-tauri-conflua-0.228.0-macos-arm64-tauri`（ID `17651636969`，`45,935,625` 字节），且 `macos-amd64-tauri` 通过静态 OpenSSL `otool -L` 校验。<br>2. **`.app` 布局与洁净度校验**：`scripts/desktop_build.py` 的 `assemble_macos_tauri_app` 将后端 onedir（`conflua-cli` + `_internal/`）装入 `Conflua.app/Contents/Resources/backend/` 并写入 `conflua-macos.icns` 与 `Info.plist`（含 `NSAppTransportSecurity.NSAllowsLocalNetworking: True`）；`validate_package` 对 `Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 双二进制执行 `lipo -archs` + `os.X_OK` + 元数据校验；`packaging/tauri/backend.spec` 排除 16 个 PyObjC/Cocoa/WebKit 模块，且 `validate_pyz_hygiene` 实跑确认零 `webview`/`pyobjc`/`objc`/`appkit`/`webkit` 及开发依赖泄漏。 |
| A02 | 通过 | Run `51297235011` 中 `Build macos-amd64-tauri` 与 `Build macos-arm64-tauri` 均执行 `make desktop-tauri-smoke` 并通过，覆盖打包版 `Conflua.app/Contents/Resources/backend/conflua-cli` 的 CLI 帮助/非法参数校验（`smoke_cli`）、stdio MCP `initialize`/`tools/list` 校验（`smoke_mcp`），以及隔离 `HOME` 下的 `desktop-host --shell tauri` 完整握手冒烟（`smoke_tauri_sidecar`：`ready` → `GET /static/` `200` → 无令牌 `GET /local/desktop/shell` `403` → 带令牌 `200` → `POST /local/desktop/shutdown` → `{"event":"stopped"}` 退出码 `0` 且 `conflua.log` 零令牌泄露）。 |
| A03 | 部分通过 / 待补验（Rust 条件编译、三端门禁及 macOS 双架构 CI 编译/单测全通过；macOS 真机 GUI 视觉、菜单栏托盘、Dock 点击与 `Cmd` 快捷键交互待人工抽检） | 1. **Rust 条件编译与平台适配审计通过**：`desktop/src/sidecar.rs` 的 `resolve_packaged_sidecar_path` 优先定位 `.app/Contents/Resources/backend/conflua-cli`、非 `.app` 回退同目录 `conflua-cli` 且 `CONFLUA_DESKTOP_HOST_CMD` 最高优先；`desktop/src/main.rs:611-619` 监听 `#[cfg(target_os = "macos")] RunEvent::Reopen` 唤起置前主窗口；`desktop/src/tray.rs:88,158` 采用 `icon_as_template(false)` 保留彩色图标与橙色未读红点（见上方合理偏差说明）；`desktop/tauri.conf.json` 仅声明非签名 `bundle.macOS.minimumSystemVersion: "11.0"`；`lifecycle.py:73-74` 共享保留 `hydrate_macos_shell_environment`。<br>2. **全量门禁全绿**：Windows 本地 Rust（`cargo fmt --check` / `cargo clippy --all-targets -- -D warnings` / `cargo test --locked` **38 passed**）与 Python（`ruff` / `mypy` / `pytest` **1,671 passed**）全通过，`web/` 零改动；远端 `macos-15-intel` 与 `macos-15` 两台 macOS runner 上 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --locked` 均零警告零失败通过。<br>3. **待补验（本机为 Windows x64，无 macOS 真机）**：从 Run `51297235011` 下载未签名 artifact 到 macOS 真机（首次右键打开或系统设置放行 Gatekeeper）抽检主窗口无白屏渲染、菜单栏彩色图标/未读红点/右键菜单、Dock 点击 `Reopen` 唤起、`Cmd+Q` 退出确认流程、`Cmd` 缩放与默认右键菜单，以及 Finder 启动时登录 shell 环境加载（`hydrate_macos_shell_environment`）。 |
| A04 | 通过 | 1. **资产命名与归档双向互斥**：`src/conflua/bootstrap/desktop/host/update/release.py` 与 `archive.py` 精确隔离 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 与 PyWebView 资产；`validate_desktop_archive` / `extract_desktop_archive` 要求 macOS Tauri 归档必须包含 `Conflua.app/Contents/Resources/backend/conflua-cli` 与 `_internal/`，同时拒绝 PyWebView 接受 Tauri 归档或反向混装。<br>2. **外层 `.app` 定位与 App Translocation 检测**：`installer.py` 的 `detect_install_capability` 从 `Contents/Resources/backend/conflua-cli` 向上定位外层 `Conflua.app` 并保留 `/AppTranslocation/` 与父目录可写性检测；`tests/unit/bootstrap/desktop/host/test_update.py::test_macos_tauri_update_asset_isolation_archive_validation_and_app_detection` 全分支覆盖通过。 |
| A05 | 通过 | 1. **现有四平台构建与测试零回归**：本地 Windows 重建 `dist/conflua-0.228.0-windows-x64-tauri.zip`（`47,081,779` 字节，SHA-256 `15b07798...`）及 Windows Tauri / PyWebView 双冒烟全通过；远端 Run `51297235011` 中 `Build windows-x64-tauri`（`158483229928`）、`Build windows-x64`（`158483241943`）、`Build macos-amd64`（`158483132429`）、`Build macos-arm64`（`158483225835`）全部 **`success`**，同次 `Help Pages` Run `51297233651` 亦 **`success`**；`git diff ee3f6c86 --stat -- web/ mobile/` 为空。<br>2. **未签名制品严格不入 Release（D05）**：`.github/workflows/build-desktop.yml` 中 `build-macos-tauri` 上传 artifact 使用前缀 `macos-tauri-`，而 `release` job 仅依赖 `needs: [build, build-windows-tauri]` 且按 `pattern: conflua-*` 下载（PR 上 `skipped`，Job `158483132633`），不会将未签名 macOS Tauri 制品上传至 GitHub Release。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync ruff check .` & `ruff format --check .` | 通过（`All checks passed!`，1,296 files already formatted） |
| `uv run --locked --no-sync mypy src tests` / `migrations` / `scripts/*.py` | 通过（530 + 10 + 9 source files，全 0 错） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（**1,671 passed** in 171.20s，含新增 macOS Tauri 更新与打包单测） |
| `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked` | 通过（本地 Windows 0 warnings，**38 passed; 0 failed**；远端 `macos-15-intel` 与 `macos-15` 同命令均 0 warnings 全通过） |
| `git diff ee3f6c86 --stat -- web/ mobile/` | 通过（空输出，`web/` 与 `mobile/` 零改动） |
| `uv run --locked --no-sync python scripts/desktop_build.py --edition tauri --build --skip-web-build` & 双版 `--smoke` | 通过（产出 Windows Tauri ZIP `47,081,779` 字节，SHA-256 `15b07798...`；Windows Tauri 与 PyWebView 双冒烟全通过） |
| GitHub Actions `Build desktop` Run [`51297235011`](https://github.com/leoninew/conflua/actions/runs/51297235011)（commit `4a093dc2`，PR `#2`） | **通过（6/6 构建全绿）**：`Build macos-arm64-tauri`（Job `158483129220`，artifact `17651636969` `45,935,625` B；首跑因 runner 排队超时经 `rerun --failed` 实跑通过）、`Build macos-amd64-tauri`（Job `158483208425`，artifact `17648741074` `47,147,737` B）、`Build windows-x64-tauri`（`158483229928`）、`Build windows-x64`（`158483241943`）、`Build macos-amd64`（`158483132429`）、`Build macos-arm64`（`158483225835`）全 `success`；`Upload desktop ZIPs to Draft Release`（`158483132633`）按预期 `skipped` |
| GitHub Actions `Help Pages` Run [`51297233651`](https://github.com/leoninew/conflua/actions/runs/51297233651)（commit `4a093dc2`） | **通过**（`success`） |
| macOS 真机 GUI 交互抽检（窗口渲染、菜单栏托盘/未读红点、Dock `Reopen`、`Cmd+Q` / `Cmd` 缩放、Finder shell 环境） | 未运行（本机为 Windows x64，无 macOS 真机；已于远端 `macos-15-intel` / `macos-15` 完成完整构建、双二进制 `lipo`、PYZ 洁净度与无头 sidecar 冒烟，真机抽检列为待补验） |

## Risks and conclusion / 风险与结论

- **验收结论**：**A01、A02、A04、A05 全部通过；A03 标记为「部分通过 / 待补验」**。`macos-tauri-shell` 纯工程闭环已达成：macOS `amd64` / `arm64` 未签名 Tauri 2 `.app` 打包、双二进制架构与 PYZ 洁净度校验、无头 sidecar 握手冒烟、`desktop_update` 资产隔离与外层 `.app` 定位、以及 GitHub Actions 6 平台全量 CI 与未签名 Release 隔离均实测通过，本地与远端均零阻断缺陷。
- **合理偏差归档**：`desktop/src/tray.rs:88,158` 采用 `icon_as_template(false)` 保留彩色图标与橙色未读红点（替代原计划 D03 单色模板设想），已同步至 `desktop/README.md` 与 `docs/guide/macos-desktop.md`。
- **剩余待人工补验项（macOS 真机抽检，完成后可将本文档转为正式 `Accepted`）**：
  1. 从 GitHub Actions Run `51297235011` 下载对应架构的 `macos-tauri-conflua-0.228.0-macos-{amd64,arm64}-tauri` artifact，在 macOS 真机（隔离 `HOME`）放行 Gatekeeper 后启动 `Conflua.app`；
  2. 抽检：主窗口无白屏渲染、菜单栏彩色图标与未读红点及右键菜单、关闭/最小化后点击 Dock 图标（`RunEvent::Reopen`）置前主窗口、`Cmd+Q` 退出确认流程、`Cmd` 缩放与默认右键菜单、从 Finder 启动可发现用户 PATH 中的智能体 CLI（`hydrate_macos_shell_environment`），以及退出后无残留 `conflua-cli` 进程。
- **下游衔接**：Apple Developer ID 签名、Hardened Runtime entitlements、`notarytool` 公证与正式 Release/updater 分发由独立流程 [macos-tauri-signing](../intent/20261223-macos-tauri-signing.md) 在 Apple 开发者账号就绪后承接。
