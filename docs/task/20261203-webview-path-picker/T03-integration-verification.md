# Task / 子任务 T03：integration-verification

最后修改时间: 2026-12-04 07:32:30

## Review status / 审查状态

Accepted。`架构` 已核对验证报告并独立复跑全量门禁与测试（`pytest` 782 passed、`vitest` 58 文件 435 passed、`git diff --check` 全通过）。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-webview-path-picker.md)、[总计划](../../plan/20261203-webview-path-picker.md)（T03，频道任务 `T4` / `0SDVYW63G03HA`）。
- 交付与验收：在 T01 与 T02 合流后执行全量代码检查、单元测试、Web 构建及桌面端 PyWebView / 纯 Web 浏览器双模式功能核验，形成 `docs/verification/20261203-webview-path-picker.md`，对应意图 A01–A05。
- 工作范围与直接依赖：
  - 可写文件：`docs/verification/20261203-webview-path-picker.md`（如发现跨端偏差则交回主责协调修复后再复验）。
  - 直接依赖：T01 与 T02 已验收交付。
- 技术方案与检查：
  1. 执行 `make check`（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`web typecheck/lint/format`）。
  2. 执行 `make test`（全量 `pytest` 与 `vitest run`）及 Web 生产构建（`pnpm build`）。
  3. 桌面端（PyWebView）实测验证：
     - 新建项目工作目录点选、编辑已有项目工作目录时原生窗口定位与展开、手动输入半截路径回溯定位、取消不覆盖。
     - 设置页 4 个 Agent 路径点选可执行文件并自动保存、保留命令名手输/粘贴、编辑现有命令名或文件时定位到父目录、取消不覆盖。
  4. 纯 Web 浏览器模式核验：访问服务页面确认项目与设置页不显示「浏览」按钮、无控制台报错、原有输入保存链路不受影响。

## Handoff and reception / 交接与接收

- 分配与授权：因原 Codex 测试成员会话离线，依据用户消息 `seq:12` 改派给当前空闲的 `antigravity`（agy）成员 `高级开发`（`0SDVYZZV800GJ`），分配编号 `A03-20261203-T03`，对应频道任务 `T4`（`0SDVYW63G03HA`）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，`develop@1338840` + T01/T02 已验收交付。
- 回报位置与渠道：生成 `docs/verification/20261203-webview-path-picker.md` 并写入本文件「Progress and submission」章节后，调用 `message_publish` 在频道 `0SDV56DAW02FP` 定向 @ 架构（`0SDVVXQ6W00TQ`）回报。

## Progress and submission / 进展与交付

- 交付状态：已完成全量门禁、生产构建、双模式隔离实测并输出验证报告，提交 `架构` 验收（分配编号 `A03-20261203-T03`，频道任务 `T4` / `0SDVYW63G03HA`）。
- 交付物：[20261203-webview-path-picker.md](../../verification/20261203-webview-path-picker.md)
- 验证摘要：
  - 后端检查与测试：`mypy src tests`（337 files）、`mypy migrations`（8 files）、`ruff check .`、`ruff format --check .`（748 files）、`pytest`（782 passed）全部通过。
  - 前端检查与构建：`pnpm typecheck`、`pnpm lint`、`pnpm format`、`pnpm test`（58 files / 435 passed）、`pnpm build`（3024 modules）及 `git diff --check` 全部通过。
  - 纯 Web 隔离实测（`LocalApiServer` + `web/dist` + 无头 Chrome `pomelo-pw`，32/32 passed）：确认 `window.pywebview` 不存在，新建/编辑聊天室与设置页 4 个 Agent 均不渲染「浏览」按钮且无控制台报错，手输校验与保存持久化正常。
  - 桌面 WebView 隔离实测（独立 `user_root` + `port=0` + 真实 EdgeChromium WebView2）：确认 `DesktopWindowBridge` 暴露 `pick_directory`/`pick_file`，弹窗与设置页 4 个 Agent 均渲染「Browse/浏览」按钮，并核对 `resolve_initial_directory` 与桥接返回契约；同时在验证报告如实注明原生 Win32/WinForms 模态文件弹窗点击需用户现场点选确认的边界。
