# Plan / 计划：auto-read-aloud

最后修改时间: 2026-12-10 18:33:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261210-auto-read-aloud.md`（`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`

## Technical decisions / 技术设计与决策

1. **客户端本地偏好注册（`A01`）**
   - 在 `web/src/services/cacheKeys.ts` 扩展 `ClientResource` 新增 `"auto-read-aloud"`（对应 `conflua:client:auto-read-aloud`）。
   - 在 `web/src/services/speechPlayback.ts` 维护响应式 `autoReadEnabled`（默认 `false`）、`speakingMessageId` 与播放队列；调用 `setAutoReadEnabled(false)` 时立刻调用 `stopSpeech()`。
2. **朗读文本清洗与分句（`A03`）**
   - 新增纯模块 `web/src/services/speechText.ts`：
     - `prepareSpeechText(markdown)`：移除 fenced code block、inline code 反引号、图片语法、Markdown 标题/引用/列表/强调/表格分隔符、原始 URL（保留链接文字）与多余空白；
     - `splitSpeechChunks(text, maxLength = 160)`：按中英文句末标点与换行切分，超长句按逗号/空格二次切分，规避 Chromium `speechSynthesis` 长文本静默中断；
     - `detectSpeechLang(text, fallbackLocale)`：包含 CJK 汉字返回 `"zh-CN"`，否则回退当前界面语言（`"zh-CN"` 或 `"en-US"`）。
3. **跨端播放适配层（`A03`、`A04`）**
   - **Android 原生壳（`mobile/android/`）**：
     - 新增 `AndroidSpeechBridge.java`：按需懒初始化 `android.speech.tts.TextToSpeech`，支持 `speak(utteranceId, text, lang)` 与 `stop()` / `shutdown()`，通过 `UtteranceProgressListener` 回调 `onStart` / `onDone` / `onError` 并向 WebView 派发 `CustomEvent("conflua-tts-state", { detail: { utteranceId, state } })`。
     - 在 `MainActivity.java` 的 `ShellActions` 新增 `@JavascriptInterface public boolean speakText(String utteranceId, String text, String lang)` 与 `@JavascriptInterface public void stopSpeaking()`，并在 `onDestroy()` 中释放 `speechBridge.shutdown()`。
     - 在 `AndroidManifest.xml` 添加 `<queries><intent><action android:name="android.intent.action.TTS_SERVICE" /></intent></queries>` 以兼容 Android 11+ 包可见性。
   - **Web 前端桥接（`web/src/services/capacitorShell.ts`）**：
     - 新增 `canAndroidSpeak()`、`speakAndroidText(utteranceId, text, lang)`、`stopAndroidSpeaking()` 与 `subscribeAndroidSpeechState(listener)`。
   - **播放队列（`web/src/services/speechPlayback.ts`）**：
     - 优先使用 Android 原生 TTS（当 `canAndroidSpeak()` 为真），否则使用 `window.speechSynthesis`；均不可用时安全无操作。
     - `enqueueMessageSpeech` 支持多条智能体消息串行播报（按 `messageId` 去重）；`toggleMessageSpeech` 支持点击同一条消息停止、点击另一条立即切换朗读。
4. **设置页与聊天气泡交互（`A01`、`A02`、`A03`）**
   - 新增 `web/src/domains/settings/AutoReadSettingsCard.vue`（使用 `SettingsCard` + `AppCheckbox`），接入：
     - PC `SettingsPage.vue`（常规分组 `settings-auto-read`）与 `settingsNavigation.ts`；
     - 移动端 `ClientSettingsPage.vue`（`client-settings-auto-read`）。
   - `AppIcon.vue` 新增 `@lucide/vue` 的 `Volume2`（`volume`）。
   - `MessageTimeline.vue` + `room.css`：
     - 移除右上角 `.message-details`（`<AppIcon name="info" />`）按钮及相关废弃 `detailsOpen`/`viewDetails` 接线；
     - 当 `autoReadEnabled` 为 `true` 时，在 `.message-actions` 展示 `.message-speak` 喇叭按钮，点击触发 `toggleMessageSpeech(message.id, message.content)`；当前正在朗读的消息附带 `.is-speaking` 类以保持右上角喇叭高亮可见。
   - `RoomPage.vue`：
     - 用 `isRoomViewActive` 追踪 `KeepAlive` 激活/失活与挂载/卸载状态；
     - 在 `startEvents` 收到 `seq > previousSeq` 的新消息时，若满足 `autoReadEnabled && isRoomViewActive && activeMainTab === "chat" && !isArchivedChannel && document.visibilityState === "visible"`，筛选 `sender.kind === "agent"` 的新消息按 `seq` 升序入队自动朗读；
     - 在切换项目、切换频道、离开页面（`onDeactivated` / `onBeforeUnmount`）时调用 `stopSpeech()`。

## Implementation steps / 实施步骤

1. **Android 原生 TTS 桥接（`mobile/android/`、`mobile/README.md`）**
   - 修改 `AndroidManifest.xml` 添加 `TTS_SERVICE` `<queries>`；
   - 新增 `AndroidSpeechBridge.java` 与 `AndroidSpeechBridgeTest.java`（覆盖语言解析与基础状态流转）；
   - 在 `MainActivity.java` 接入 `AndroidSpeechBridge`、`ShellActions.speakText/stopSpeaking` 与 `onDestroy` 释放；
   - 更新 `mobile/README.md` 同步桥接方法说明。
2. **Web 语音清洗、播放队列与存储 Key（`web/src/services/`）**
   - 更新 `cacheKeys.ts` 与 `capacitorShell.ts`；
   - 新增 `speechText.ts` 与 `speechPlayback.ts` 及对应单元测试。
3. **设置卡与聊天气泡、自动触发集成（`web/src/components/`、`web/src/domains/`、`web/src/i18n/`）**
   - 更新 `AppIcon.vue`、`zh-CN.ts`、`en.ts`；
   - 新增 `AutoReadSettingsCard.vue`，接入 `SettingsPage.vue`、`settingsNavigation.ts`、`ClientSettingsPage.vue`；
   - 更新 `MessageTimeline.vue`、`RoomPage.vue`、`room.css`；
   - 补齐/更新单测（`speechText.test.ts`、`speechPlayback.test.ts`、`cacheKeys.test.ts`、`capacitorShell.test.ts`、`ClientSettingsPage.test.ts`、`MessageTimeline.test.ts`、`settingsNavigation.test.ts`）。
4. **整体验证与文档收口**
   - 运行 Web `typecheck`、`eslint --max-warnings=0`、`prettier --check`、`vitest`、`pnpm build`；
   - 运行 Android `gradlew testDebugUnitTest assembleDebug` 与 `aapt2` 核验；
   - 生成并填写 `docs/verification/20261210-auto-read-aloud.md`，更新 Conflua 频道任务状态并汇报用户。

## Tasks and coordination / 子任务与协调

单人全栈实施，在 Conflua 频道创建 1 条主任务跟踪进度，不拆分子任务文档。

- 方案修订、权威协调根与主责：`rev-1` / `D:\SourceCodes\mywork\conflua` / `@产品`
- 阶段授权：`seq: 127` + `seq: 128`（用户要求 SpecFlow 记录任务并推进实现）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T18 | `docs/plan/20261210-auto-read-aloud.md` | 无（基于 `develop@ec4cce8`） | Web + Android 轻量自动朗读能力、设置卡、气泡图标调整与全量测试（`A01`–`A05`） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T18 | done | 产品（0SFZV8QNC00HS） | A1 | `develop@ec4cce8`（工作区已验） | 已通过 `A01`–`A05` 全量验证 |

## Checks and review / 检查与审查记录

- 全量验证已通过，详见 `docs/verification/20261210-auto-read-aloud.md`（Web 101 文件 / 736 测试 + `pnpm build`、Android `testDebugUnitTest` + `assembleDebug` 全绿）。
