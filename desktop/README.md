# Conflua Desktop (Tauri 2)

本目录存放 **Tauri 2 桌面外壳**（支持 Windows x64 与 macOS amd64/arm64），与 `mobile/`、`web/`、`gate/` 并列。

- 归属意图：`docs/intent/20261223-tauri-desktop-shell.md`、`docs/intent/20261223-macos-tauri-shell.md`
- 计划与任务：`docs/plan/20261223-tauri-desktop-shell.md`、`docs/plan/20261223-macos-tauri-shell.md`

## 目录结构

```text
desktop/
  Cargo.toml
  Cargo.lock
  build.rs
  tauri.conf.json
  capabilities/main.json
  icons/                    # 从仓库根目录 assets/ 复制，不修改 assets/
  scripts/mock_sidecar.py   # D02 + T01 模拟 sidecar（供并行开发与冒烟测试）
  src/
    main.rs                 # 启动、Tauri 窗口、事件连线、退出编排
    backend.rs              # /local/desktop/* HTTP 客户端（携带 X-Conflua-Desktop-Token）
    capabilities.rs         # 运行时按 ready.url 精确端口构造动态 Capability（无通配端口与 core:default）
    close_flow.rs           # 关闭与退出决策状态机
    commands.rs             # Tauri IPC 命令（exit_app / cancel_exit / shell_set_unread / shell_sync_language / shell_info）
    geometry/               # 窗口几何子模块（mod.rs / bounds.rs / debouncer.rs）
    job_object.rs           # Windows Job Object（KILL_ON_JOB_CLOSE | SILENT_BREAKAWAY_OK，C06）
    messages.rs             # 本地化文案与 63 字符托盘提示截断
    native_dialog.rs        # 原生错误框 / 退出确认兜底（Windows MessageBoxW）
    navigation.rs           # ready.url 同源导航白名单
    protocol.rs             # D02 JSON Lines 解析与初始化/退出脚本构造
    sidecar.rs              # sidecar 命令解析、CREATE_NO_WINDOW 启动、stdout/stderr 线程、优雅停止
    tray.rs                 # 系统托盘、未读图标/提示与语言切换
    updater.rs              # updaterMode 判定（tauri/bridge）与 prepare_update_install 安装前收尾编排
    window_ops.rs           # 背景色解析、隐藏启动显现、Win32 置前激活
```

## 前端契约

- 初始化脚本仅在 `ready.url` 同源下注入 `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 1, token, updaterMode }`（冻结且不可覆写；`updaterMode` 为 `"tauri"` 或 `"bridge"`）。
- IPC 命令清单：`exit_app`、`cancel_exit`、`shell_set_unread(hasUnread, count)`、`shell_sync_language(locale)`、`shell_info`、`prepare_update_install`。
- 有活跃会话或处于询问模式关闭时调用 `window.__confluaRequestDesktopExit({ activeSessionCount })`；页面未就绪或返回非 `true` 时退回原生确认框。
- 权限最小化：静态 `capabilities/main.json` 不再声明通配端口或 `core:default`（`local: false`、`permissions: []`）；外壳在 `ready` 握手并校验 `ready.url` 后，经 `Manager::add_capability` + `CapabilityBuilder` 仅向本次实际绑定的精确 loopback origin（`http://127.0.0.1:<port>/**`）授予 `dialog:allow-{open,message,confirm}`、`updater:allow-{check,download,install,download-and-install}`、`process:allow-restart`、`core:resources:allow-close` 及 `build.rs` 通过 `AppManifest::commands` 自动生成的 6 条应用命令权限（`allow-exit-app`、`allow-cancel-exit`、`allow-shell-set-unread`、`allow-shell-sync-language`、`allow-shell-info`、`allow-prepare-update-install`）。

## 开发与验证

依赖以本机 Rust 1.90.0（MSVC）兼容的 Tauri 2 稳定版锁定（`Cargo.lock` 已提交）：`tauri ~2.12.7`、`tauri-build ~2.7.6`、`tauri-plugin-dialog ~2.8.4`、`tauri-plugin-opener ~2.7.3`、`tauri-plugin-process ~2.4.0`、`tauri-plugin-single-instance ~2.5.5`、`tauri-plugin-updater ~2.14.1`。

```powershell
# 质量检查与构建（无需 tauri-cli）
cd desktop
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build

# 模拟 sidecar Python 检查
cd ..
uv run --locked --no-sync ruff check desktop/scripts
uv run --locked --no-sync ruff format --check desktop/scripts

# 使用真实源码宿主启动（建议在隔离 USERPROFILE 下测试）
$env:CONFLUA_DESKTOP_HOST_CMD = "uv run --locked --no-sync conflua desktop-host"
./desktop/target/debug/conflua.exe

# 使用模拟 sidecar 启动冒烟
$env:CONFLUA_DESKTOP_HOST_CMD = "python desktop/scripts/mock_sidecar.py --mode ready"
./desktop/target/debug/conflua.exe
```

可选环境变量（外壳拉起 sidecar 时会自动从子进程环境剥离，避免触发后端 Dynaconf `extra="forbid"` 校验失败）：

- `CONFLUA_DESKTOP_HOST_CMD`：开发 / 联调模式覆盖 sidecar 启动命令（Windows 默认同目录 `conflua-cli.exe`；macOS `.app` 优先 `Conflua.app/Contents/Resources/backend/conflua-cli`，非 `.app` 扁平目录回退同目录 `conflua-cli`；均附加 `desktop-host --shell tauri --parent-pid <pid> --updater-mode <tauri|bridge>`）。
- `CONFLUA_DESKTOP_STARTUP_TIMEOUT_SECONDS`：等待 sidecar `ready` 事件超时秒数（默认 `15.0`）。
- `CONFLUA_TAURI_UPDATER_MODE`：覆盖 `updaterMode`（`tauri` / `bridge`，用于开发和测试；默认需配置非空 `plugins.updater.pubkey` 且存在 NSIS `uninstall.exe` 时为 `tauri`，否则为 `bridge`）。

## macOS 布局与平台行为

- **sidecar 目录**：macOS `.app` 将后端 onedir（`conflua-cli` + `_internal/`）放入 `Conflua.app/Contents/Resources/backend/`，由 `sidecar::resolve_packaged_sidecar_path` 优先解析 `current_exe/../../Resources/backend/conflua-cli`，非 `.app` 目录回退同目录 `conflua-cli`。
- **Dock 唤起**：`main.rs` 监听 `#[cfg(target_os = "macos")] RunEvent::Reopen`，点击 Dock 图标时还原并置前主窗口。
- **菜单栏托盘图标**：后端 `host/tray.py` 渲染彩色 `conflua.png` 与橙色未读红点，因此 `tray.rs` 显式设置 `icon_as_template(false)`，避免 macOS AppKit 将图标抹平为单色轮廓导致未读红点不可见。
- **进程回收**：macOS 无 Windows Job Object（`job_object.rs` 在非 Windows 下为无副作用空实现），正常退出通过 `POST /local/desktop/shutdown` + 关闭 stdin + 等待/终止子进程完成，外壳异常退出时由 sidecar 的 1s `--parent-pid` 看门狗回收。
- **非签名基础配置**：`tauri.conf.json` 仅声明 `bundle.macOS.minimumSystemVersion: "11.0"`，不写入签名 / 公证字段（归属 `macos-tauri-signing`）；`desktop/icons/conflua-macos.png` 自 `assets/` 复制供 macOS 打包复用；静态配置不写 `bundle.resources` 以保持本地 `cargo build` 与双端打包脚本无冲突。
