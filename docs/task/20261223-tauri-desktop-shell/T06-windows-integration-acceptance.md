# Task / 子任务 T06：windows-integration-acceptance

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2）；频道任务不适用。
- 交付目标与验收：
  - 在 Windows x64 上完成 Tauri 版本集成验收、并行发布与 Android 回归，补齐文档并编写验证记录（A01–A09）。
- 可写范围与前置依赖：
  - 可写：`help/`（桌面端用户文档）、`docs/guide/windows-desktop.md`、`desktop/README.md`、`docs/verification/20261223-tauri-desktop-shell.md`；验收中发现的缺陷按归属退回 T01–T05 修复，本任务不直接改实现代码。
  - 前置：T04、T05。
- 实施步骤与检查入口：
  1. **功能对等清单**（A01、A02）：逐项在 Tauri 制品上验证并截图或记录：窗口几何与最大化恢复（含拔掉外接屏后越界回退）、重复启动唤起（正常 / 最小化 / 隐藏到托盘三种状态）、三种关闭行为、有活跃会话的退出确认与“关闭会话后退出”、下线通知送达、托盘未读与语言切换、文件与目录选择、在资源管理器 / 终端打开、远程访问管理全流程、应用更新检查与下载、界面缩放、右键菜单、启动失败提示（端口占用、前端缺失）、无白屏。
  2. **并行发布**（A02）：同机先后运行 PyWebView 与 Tauri 制品，确认单实例锁互斥与跨版本唤起、共用窗口状态与偏好、切换后 localStorage 数据保留；PyWebView 制品冒烟无回归。
  3. **更新**（A03）：Tauri 制品经 `desktop_update` 升级到下一 Tauri 版本；PyWebView 制品不会看到 Tauri 资产。
  4. **进程生命周期**（A07）：正常退出、托盘退出、更新触发退出、任务管理器强制结束外壳四种场景下检查无 `conflua-cli.exe` 残留。
  5. **Android 回归矩阵**（A04）：当前 Release APK 连接 Tauri 桌面端，LAN 与 Gate 两种通道分别验证设备选路、配对 / 撤销、聊天室收发、返回键浮层、TTS、通知、更新提示。
  6. **安全**（A05）：从局域网另一台设备与本机非页面进程（无令牌）请求 `/local/desktop/*`，确认被拒绝。
  7. **文档**（A09）：`help/` 增加 Tauri 版本下载与差异说明；`docs/guide/windows-desktop.md` 补充 Tauri 架构、握手协议、令牌与排障；全量门禁结果记录到验证文档。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `945fe47c`（整合 Stage 1、Stage 2 `f478de86`、T05 及 P0 ACL 修复，未执行 `git commit`）。
- 实际变更与偏差：
  - 更新用户文档（中英双语同步）：
    - `help/content/getting-started/install.md`、`help/content/en/getting-started/install.md`：补充 Windows x64 Tauri 2 并行版下载文件（`conflua-<version>-windows-x64-tauri.zip`）、目录保留项、`conflua-cli.exe` 命令行入口、独立更新轨道与 `make desktop-tauri-dev`。
    - `help/content/reference/cli.md`、`help/content/en/reference/cli.md`：桌面版入口表拆分为 Windows x64（PyWebView）与 Windows x64（Tauri 2），明确 Tauri CLI 为 `conflua-cli.exe`。
    - `help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`：补充 Windows x64 双版本独立更新轨道与 `~/.conflua/` 数据共享说明。
  - 更新开发文档：
    - `docs/guide/windows-desktop.md`：补充 PyWebView vs Tauri 2 并行版本对比表、更新后的源码结构、Tauri 2 sidecar JSON Lines 握手与 Job Object（C06）生命周期、安全模型与 `X-Conflua-Desktop-Token` 机制、本地构建与排障指南。
    - `desktop/README.md`：同步更新 `capabilities/main.json` 权限说明，纳入 `build.rs` `AppManifest::commands` 自动生成的 5 条应用命令权限。
  - 新增最终验证文档：`docs/verification/20261223-tauri-desktop-shell.md`（逐条记录 A01–A09 结论、门禁证据、打包版实测证据与环境受限项）。
  - 偏差说明：本机无 Android 真机/模拟器（A04 真机矩阵）、不推送远端分支（CI 远端运行），且任务栏托盘视觉/右键菜单与 WebView2 瞬态右键菜单受 Windows UIA 限制，均已在验证文档中如实标注为待人工/CI 补验项。
- 检查结果：
  - 打包版实测捕获并推动主责闭环修复 1 处 P0 阻断缺陷（`desktop/build.rs` 与 `desktop/capabilities/main.json` 缺失远程 URL 应用级命令 ACL 授权），重编后 5 个 IPC 命令端到端全部通过。
  - 全量门禁通过：`ruff check/format`（1,284 files）、`mypy`（524 + 10 + 9 files）、`pytest tests/unit scripts/test_agent.py`（**1,659 passed**）、Web `lint/format/typecheck/test/build`（**181 files / 1,171 passed**）、Rust `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`（**29 passed**）。
  - 制品构建与冒烟通过：`scripts/desktop_build.py --edition tauri --build/--smoke`（产出 `dist/conflua-0.228.0-windows-x64-tauri.zip` 45,486,294 字节，SHA-256 `effba70b...`）与 PyWebView `scripts/desktop_build.py --smoke` 全绿。
  - 打包版隔离实测全部通过：A01 无白屏/几何记忆/最大化后最小化保持 `maximized: true`/越界 `(5000,5000)` 居中回退/三态单实例唤起/三种关闭行为/5 个 IPC 命令闭环/原生目录与文件对话框/资源管理器与终端打开/远程访问 200/更新检查/界面缩放/启动失败原生弹窗；A02 PyWebView↔Tauri 双向共存互斥唤起；A05 四类非法请求全 `403` 且零令牌泄露；A07 强杀外壳 **76ms** 回收 `conflua-cli.exe` 且终端进程存活（C06）。
- 风险与阻塞：无阻断项；待人工抽检 Android 真机 APK 回归（A04）、系统托盘/WebView2 右键菜单/物理拔屏/活跃会话退出弹窗，以及推送后观察 GitHub Actions CI。
