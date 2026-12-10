# Intent / 意图：auto-read-aloud

最后修改时间: 2026-12-10 18:27:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：用户在 PC 端与移动端查看智能体协作输出时，希望在不依赖外部付费云端 TTS 的前提下，先以轻量级方式支持「自动朗读」能力。当前设置页缺少朗读开关，聊天气泡右上角存在使用频次较低的信息图标（`info`），且 Android WebView 不支持 `window.speechSynthesis`。
- **目标**：
  1. 在 PC 端设置页（常规分组）与移动端独立客户端设置页（`/client-settings`）统一提供客户端本地「自动朗读」勾选选项，默认不启用；
  2. 启用后，当智能体（大模型，即 `member.kind === "agent"`）在当前活跃聊天室窗口输出新消息时自动朗读内容（经 Markdown/代码清洗与分句串行排队）；
  3. 移除聊天气泡右上角的信息图标（`info`）；当「自动朗读」启用时，在该位置展示喇叭图标（`volume`），支持点击播放或停止对应消息，正在朗读时保持图标高亮可见。

## Scope / 范围

- **本轮交付（`web/`、`mobile/` 与 SpecFlow 文档）**：
  - `web/src/services/cacheKeys.ts`：新增客户端本地 Key `clientCacheKey("auto-read-aloud")`，统一管理自动朗读开关持久化（各端隔离，绝不写回被控 PC）。
  - `web/src/services/speechText.ts`：纯函数 Markdown/代码块/URL 清洗与按标点分句切分器，避免朗读符号噪音与 Chromium 长文本截断。
  - `web/src/services/speechPlayback.ts`：跨端朗读控制器与串行播放队列，维护 `autoReadEnabled`、`speakingMessageId`，按运行环境自动分流至 Android 原生 `TextToSpeech`（经 `window.__confluaAndroidShell`）或 Web `window.speechSynthesis`，并在关闭开关/切换频道/离开聊天室时自动停止播放。
  - `web/src/domains/settings/AutoReadSettingsCard.vue`：基于 `SettingsCard` + `AppCheckbox` 的轻量设置卡，接入 PC `SettingsPage.vue`（常规分组 + `settingsNavigation.ts`）与移动端 `ClientSettingsPage.vue`。
  - `web/src/domains/room/MessageTimeline.vue`、`RoomPage.vue`、`AppIcon.vue`、`room.css`：移除气泡右上角 `info` 按钮及废弃接线；启用自动朗读时展示喇叭按钮并支持点击朗读/停止；在 `RoomPage.vue` 实时消息到达且处于当前可见聊天室窗口时自动入队朗读智能体新消息。
  - `mobile/android/`：新增轻量 `AndroidSpeechBridge.java`（懒加载 `android.speech.tts.TextToSpeech`），在 `MainActivity.java` 暴露 `speakText(utteranceId, text, lang)` / `stopSpeaking()` 并在 `onDestroy` 释放，补充 `AndroidManifest.xml` `<queries>` `TTS_SERVICE` 声明，同步更新 `web/src/services/capacitorShell.ts` 与 `mobile/README.md`。
  - 单元测试与全量验证（Web + Android）。
- **非本轮范围**：
  - 不接入外部云端 TTS API 或本地大模型音频流（留作二期演进）；
  - 不实现 Android 锁屏后台媒体前台服务（ForegroundService）；
  - 不改动 Python 后端（`src/`）或 Go Gate（`gate/`）。

## Acceptance criteria / 验收标准

- A01：PC 设置页「常规」分组与移动端独立客户端设置页（`/client-settings`）均展示「自动朗读」勾选项，默认未勾选；勾选状态仅保存在当前客户端本地（`conflua:client:auto-read-aloud`），不影响远端被控 PC 设置，取消勾选时立即停止正在进行的朗读。
- A02：聊天气泡右上角的信息图标（`info`）已完全移除；当「自动朗读」未启用时不展示喇叭图标；当「自动朗读」启用时在聊天气泡右上角展示喇叭图标，点击可播放或再次点击停止该消息，朗读中的气泡保持喇叭图标高亮可见。
- A03：当「自动朗读」已启用、页面处于当前聊天室聊天页签且窗口可见时，智能体（`kind === "agent"`）新发布的消息会自动清洗 Markdown/代码并按顺序朗读；人类用户消息、历史加载消息、非聊天页签、已离开聊天室（如在设置页/连接管理页）或页面隐藏时不触发自动朗读；切换项目/频道/设备或离开聊天室时立即停止当前朗读。
- A04：Android 原生壳支持 `speakText` / `stopSpeaking` 桥接与 `conflua-tts-state` 状态回调，并在 `AndroidManifest.xml` 声明 `TTS_SERVICE` `<queries>`；PC / Web 走 `window.speechSynthesis` 分句播报，环境不支持时安全降级不报错。
- A05：`web/` 下 `typecheck`、`eslint --max-warnings=0`、`prettier --check`、`vitest`、`pnpm build`，以及 `mobile/` 下 `gradlew testDebugUnitTest assembleDebug` 全部通过。

## Workload and decomposition / 工作量与拆分

- 其他频道成员已离线（`seq: 104`），由当前主责会话统一承接 Web 与 Android 两侧改动与集成验证。采用单一总计划（`docs/plan/20261210-auto-read-aloud.md`）+ 1 个 Conflua 频道任务推进实施与验证。

## Questions and decisions / 未决问题与决定

- D01（存储作用域）：自动朗读开关属于客户端本地音频行为偏好，写入 `conflua:client:auto-read-aloud`，不走服务端 `PATCH /api/preferences`。
- D02（移动端引擎）：因 Android `WebView` 不支持 `window.speechSynthesis`，一期直接复用现有 `window.__confluaAndroidShell` 桥接系统原生 `TextToSpeech`（零外部依赖、按需懒初始化），桌面与移动 Web 走 `window.speechSynthesis`。
- D03（气泡详情入口清理）：移除聊天气泡右上角 `info` 按钮后，点击消息气泡本身仍可选中消息并在桌面右侧详情区查看，`MessageQueue` 与 `MemberPanel` 的详情入口保持不变。

## Risks and review / 风险与审查记录

- **风险**：部分国产 Android 手机默认未启用系统中文 TTS 引擎时，`TextToSpeech` 初始化或朗读可能返回错误，需通过 `conflua-tts-state` 优雅回收播放态而不卡死前端状态；浏览器自动播放策略下若用户尚未与页面交互，`speechSynthesis.speak` 可能被忽略，但用户主动勾选设置或点击喇叭按钮均属于有效手势。
- **用户授权**：Conflua 频道 `0SF9YG9JR021D`（`12010`）消息 `seq: 127`（明确提出轻量自动朗读设置与气泡图标需求）与 `seq: 128`（明确指令「Specflow，记录任务，然后再实现」）。
