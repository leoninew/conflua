# Intent / 意图：android-media-share-and-touch-ux

最后修改时间: 2026-12-17 15:54:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Android 端目前在 `ImageLightbox.vue` 中隐藏了图片外链按钮，查看 Agent 生成的图表或截图后无法保存到相册或转发给其他应用；
  - `AndroidManifest.xml` 仅有启动入口，无法从系统相册、截图工具或浏览器经「系统分享」直接把图片/文字发往 Conflua 频道；
  - 移动端时间线/频道/任务列表缺少熟悉的下拉刷新手势，且移动端已具备 TTS 自动朗读（`AndroidSpeechBridge.java`），但缺少输入框语音转文字快捷输入。
- **目标**：
  - 补齐 Android 系统级媒体与分享互操作（保存相册、系统分享、接收分享）以及移动端下拉刷新与语音转文字输入，打通完整移动端交互手感与语音闭环。

## Scope / 范围

- **本轮交付范围（Android 原生壳 `mobile/` + Web 前端 `web/` + 帮助文档 `help/`）**：
  1. **图片灯箱「保存到相册 / 系统分享」**：扩展 `AndroidShellBridge.java` 与 `ImageLightbox.vue`（Web 端也支持快捷下载），Android 通过 `MediaStore` 保存图片至系统相册（兼容 Android 10+ 分区存储免存储权限）并通过 `FileProvider` 拉起系统 `ACTION_SEND` 分享，带同源安全下载与大小上限保护。
  2. **接收系统分享（Share Target）**：`AndroidManifest.xml` 注册 `ACTION_SEND`（`text/plain`、`image/*`）与 `ACTION_SEND_MULTIPLE`（`image/*`），`MainActivity.java` 接收共享内容后安全暂存并桥接至前端草稿注入器（允许用户选定/确认目标频道后填入输入框或上传图片，不未经确认直接发送）。
  3. **移动端下拉刷新**：在移动端主时间线、频道与任务视图顶部引入克制的下拉刷新交互（仅滚动位置位于顶部且非拖拽/弹窗态触发，防止误触与滑动冲突），触发既有 `refreshRoom` / 任务刷新逻辑。
  4. **移动端语音转文字快捷输入**：扩展 `AndroidSpeechBridge.java` 封装 Android 原生语音识别（兼容系统 `RecognizerIntent` / `SpeechRecognizer`，动态校验麦克风权限与设备支持度），在移动端 `RoomComposer.vue` 提供语音输入按钮将识别文本插入当前光标位置。
- **不在本轮范围**：
  - 不在桌面 PC 端强行暴露移动端下拉刷新与 Android 语音桥接按钮。

## Acceptance criteria / 验收标准

- A01：Android 端 `ImageLightbox` 支持一键保存图片到系统相册与调起系统分享；PC/Web 端支持一键下载图片；图片拉取严格遵循同源/鉴权边界。
- A02：从手机相册或浏览器分享文字/截图至 Conflua 后，打开页面安全注入当前或所选频道输入框草稿供用户确认发送，不静默自动发送。
- A03：移动端顶部下拉刷新流畅触发刷新并具备明确加载反馈，非顶部滚动或弹窗打开时不误触。
- A04：Android 移动端输入框支持语音转文字插入；不支持语音识别或无权限时优雅隐藏或提示，不崩溃。
- A05：Android 单元测试/编译、Web 全量门禁与生产构建及中英文帮助文档通过。

## Workload and decomposition / 工作量与拆分

- 排在第三波次，待细化 `Plan` 时拆分为图片保存与分享（Android + Web）、Share Target 接收与前端草稿注入、移动端下拉刷新、Android 语音输入桥接与前端接入、整体验收。

## Questions and decisions / 未决问题与决定

- **D01（接收分享安全确认）**：外部 App 分享内容只填充草稿不自动发送，防止误发给错误项目或未选定 Agent。

## Risks and review / 风险与审查记录

- **风险**：Android 共享的 `content://` URI 具有临时授权生命周期，需在 `Activity` 接收当下安全拷贝至应用缓存（限制单张/总大小并定期清理）再通过受控通道交给前端。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#23` → `#25` → `#26` 已接受拆分，排在第三波次推进。
