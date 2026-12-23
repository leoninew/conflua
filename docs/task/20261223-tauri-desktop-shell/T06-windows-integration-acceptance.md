# Task / 子任务 T06：windows-integration-acceptance

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 1）；频道任务不适用。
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

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
