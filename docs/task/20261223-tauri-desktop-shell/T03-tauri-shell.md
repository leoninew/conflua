# Task / 子任务 T03：tauri-shell

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 1，D01 / D02 / D05–D07）；频道任务不适用。
- 交付目标与验收：
  - 在 `desktop/` 建立 Tauri 2 外壳，Windows x64 上实现窗口、单实例、关闭行为、托盘、对话框与 sidecar 生命周期（A01、A02、A06、A07）。
- 可写范围与前置依赖：
  - 可写：`desktop/**`（`Cargo.toml`、`Cargo.lock`、`build.rs`、`tauri.conf.json`、`capabilities/`、`icons/`、`src/`、`README.md`）、根 `.gitignore`（`desktop/target/`、`desktop/gen/`）。
  - 不可写：`src/`、`web/`、`packaging/`、`scripts/`、`.github/`。
  - 前置：T02（`desktop-host` 子命令与握手协议）。
- 实施步骤与检查入口：
  1. **工程骨架**：`productName` 为 `Conflua`、可执行文件名 `conflua`、`identifier` 与现有 macOS `bundle_identifier`（`io.github.leoninew.conflua`）保持一致；Windows 子系统为 GUI；图标复用 `assets/conflua.ico`。依赖 `tauri`（启用 `tray-icon`）、`tauri-plugin-single-instance`、`tauri-plugin-dialog`、`tauri-plugin-opener`、`serde`、`serde_json`、`ureq`（调用本机接口）、`windows-sys`（Job Object，仅 Windows）。
  2. **sidecar 模块**：定位同目录 `conflua-cli.exe`（开发模式支持环境变量 `CONFLUA_DESKTOP_HOST_CMD` 覆盖为 `uv run conflua desktop-host`）；`CREATE_NO_WINDOW` 启动并加入 Job Object；后台线程解析 stdout JSON Lines；`ready` 超时（可配置，默认与现有启动超时一致）或 `error` / 提前退出时弹出原生错误框（含日志路径）后退出；退出码 `3` 静默退出。
  3. **主窗口**：收到 `ready` 后创建隐藏窗口：URL、标题、最小尺寸、几何与最大化、背景色、WebView2 数据目录（`webviewDataDir`）、初始化脚本注入 `window.__confluaDesktopShell`；页面加载完成或超时（`WINDOW_REVEAL_TIMEOUT_SECONDS` 同值）后显示；恢复最大化状态；确认 WebView2 默认右键菜单可用（必要时经 `with_webview` 打开 `AreDefaultContextMenusEnabled`）。
  4. **导航与 capability**：`on_navigation` 仅放行 `ready.url` 同源，其余链接经 opener 交给系统浏览器；`capabilities/main.json` 的 `remote.urls` 仅 `http://127.0.0.1:*/**` 与 `http://localhost:*/**`，权限只包含本任务定义的命令与 `dialog` 打开 / 消息 / 确认权限。
  5. **几何持久化**：`Moved` / `Resized` / 最大化变化事件去抖 300ms 后 `PUT /local/desktop/window/geometry`；最小化时不写入；退出前刷新一次。
  6. **单实例与激活**：`tauri-plugin-single-instance` 回调与 sidecar `activate` 事件统一走“显示 + 取消最小化 + 置前”。
  7. **关闭流程**：实现计划 D07；`exit_app` 命令供页面在确认后调用；退出顺序为 `POST /local/desktop/shutdown` → 等待 sidecar `stopped` 或进程退出（超时后终止）→ `app.exit(0)`。
  8. **托盘**：启动时拉取正常 / 未读两套 PNG 图标与本地化文案；菜单“打开 / 退出”，左键单击与双击显示窗口；`shell_set_unread(hasUnread, count)` 与 `shell_sync_language(locale)` 命令更新图标、提示与菜单文案；托盘创建失败时标记不可用，关闭行为回落为“询问 / 直接退出”。
  9. **命令清单**：`exit_app`、`shell_set_unread`、`shell_sync_language`、`shell_info`（返回外壳版本、平台、托盘可用性）；文件与目录选择由前端直接调用 `dialog` 插件。
  10. **测试与检查**：Rust 单元测试覆盖握手解析、关闭决策表、导航白名单、几何去抖；`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`；`CONFLUA_DESKTOP_HOST_CMD` 指向源码宿主的手动冒烟。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
