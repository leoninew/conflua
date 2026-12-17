# Plan / 计划：android-media-share-and-touch-ux

最后修改时间: 2026-12-17 17:22:00

## Review status / 审查状态

Accepted (`rev1`)

## Links / 关联文档

- Intent: [20261217-android-media-share-and-touch-ux.md](../intent/20261217-android-media-share-and-touch-ux.md)
- Tasks:
  - [T01-web-android-media-share-voice-bridge-and-i18n.md](../task/20261217-android-media-share-and-touch-ux/T01-web-android-media-share-voice-bridge-and-i18n.md)
  - [T02-android-media-store-share-target-and-voice-input.md](../task/20261217-android-media-share-and-touch-ux/T02-android-media-store-share-target-and-voice-input.md)
  - [T03-web-lightbox-pull-to-refresh-composer-voice-and-share.md](../task/20261217-android-media-share-and-touch-ux/T03-web-lightbox-pull-to-refresh-composer-voice-and-share.md)
  - [T04-mobile-media-share-touch-help-docs-sync.md](../task/20261217-android-media-share-and-touch-ux/T04-mobile-media-share-touch-help-docs-sync.md)
  - [T05-lead-review-and-final-cross-platform-verification.md](../task/20261217-android-media-share-and-touch-ux/T05-lead-review-and-final-cross-platform-verification.md)

## Architecture and frozen interfaces / 架构与冻结接口

### 1. 安全红线（D01 + 媒体边界 + 临时 URI 生命周期）

- **D01 接收分享绝不自动发送**：从其他 App 分享到 Conflua 的文字或图片只注入当前可写频道的输入框草稿（若当前在归档频道或未进入工作区则安全暂存/提示，绝不自动调用发送接口）。
- **图片保存/分享同源边界与防 SSRF**：前端仅允许对同源（`same-origin`）或 `blob:` / `data:image/*` 图片 URL 在 WebView 内拉取字节（上限 `20 MiB`）再传给 Android 原生桥接；Android 原生绝不直接访问外部任意 URL，仅校验 MIME 白名单（`image/png`、`image/jpeg`、`image/webp`、`image/gif`）、解码体积 `<= 20 MiB` 与安全文件名后通过 `MediaStore`（Android 10+ 分区存储免存储权限）保存相册或写入 `cacheDir/shared_media/` 经 `FileProvider` 调起 `ACTION_SEND` 分享。
- **Android 共享 `content://` 临时授权拷贝**：`MainActivity` 在 `onCreate` / `onNewIntent` 接收 `ACTION_SEND` / `ACTION_SEND_MULTIPLE` 当下立即将受限内容安全拷贝至 `cacheDir/incoming_share/`（限制文本 `<= 16000` 字符、单图 `<= 10 MiB`、最多 `6` 张、总计 `<= 20 MiB`、图片 MIME 白名单），并在消费后清理缓存文件与内存载荷。

### 2. JS ↔ Android 冻结桥接契约（`T01` ↔ `T02` ↔ `T03`）

在 `AndroidShellBridge.java` 与 `web/src/services/capacitorBridgeCore.ts` 冻结以下方法与事件名：

- **桥接方法（`window.__confluaAndroidShell`）**：
  1. `saveImageToGallery(base64Data: string, mimeType: string, fileName: string): string`
     - 返回 JSON：`{"ok":true}` 或 `{"ok":false,"error":"invalid_media"|"too_large"|"save_failed"}`
  2. `shareImage(base64Data: string, mimeType: string, fileName: string): string`
     - 返回 JSON：`{"ok":true}` 或 `{"ok":false,"error":"invalid_media"|"too_large"|"share_failed"}`
  3. `consumePendingShare(): string`
     - 无待消费分享返回 `""`；有则返回一次性 JSON 并清库/清临时文件：
       ```json
       {
         "id": "share-1",
         "text": "optional shared text",
         "images": [{ "name": "shared-1.png", "mimeType": "image/png", "base64": "..." }]
       }
       ```
  4. `isVoiceInputSupported(): boolean`
  5. `startVoiceInput(requestId: string, lang: string): string`
     - 返回 JSON：`{"ok":true,"pending":true}` 或 `{"ok":false,"error":"unsupported"|"busy"|"launch_failed"}`
- **Android → WebView 自定义事件**：
  - `conflua-android-share-received`：热态 `onNewIntent` 收到新分享并安全拷贝完成后触发（无大载荷，前端收到后调用 `consumePendingShare()`）。
  - `conflua-android-voice-input`：`detail` 为 `{"requestId":"...","status":"result"|"cancelled"|"error","text":"...","error":"..."}`。

### 3. 前端基础层、UI 接入与移动端下拉刷新（`T01` + `T03`）

- **`T01` 基础层与 i18n 冻结**：
  - `web/src/components/AppIcon.vue`：补充 `mic`（`Mic`）与 `share`（`Share2`）。
  - `web/src/services/capacitorBridgeCore.ts`：新增上述 5 个桥接方法签名。
  - `web/src/services/capacitorShellMedia.ts`（新增，由 `capacitorShell.ts` 统一 re-export）：
    - 常量：`ANDROID_SHARE_RECEIVED_EVENT = "conflua-android-share-received"`、`ANDROID_VOICE_INPUT_EVENT = "conflua-android-voice-input"`、`MAX_MEDIA_BYTES = 20 * 1024 * 1024`。
    - 媒体工具：`canUseAndroidMediaActions()`、`fetchSameOriginImagePayload(src, fallbackName?)`（严格校验 `same-origin` 或 `blob:`/`data:image/*` + MIME 白名单 + `<= 20 MiB`）、`saveImageViaAndroid(src, fallbackName?)`、`shareImageViaAndroid(src, fallbackName?)`、`downloadImageInBrowser(src, fallbackName?)`。
    - 接收分享：`AndroidSharedPayload` / `AndroidSharedImage`、`canConsumeAndroidShare()`、`consumeAndroidPendingShare()`、`subscribeAndroidShareReceived(listener)`、`sharedImageToFile(image)`。
    - 语音输入：`canUseAndroidVoiceInput()`、`startAndroidVoiceInput(lang?)`（含 `requestId` 匹配与 30s 超时清理）。
  - `web/src/composables/usePullToRefresh.ts`（新增）：
    - 接收 `{ enabled, refreshing, canPull, onRefresh, threshold = 64, maxPull = 104 }`；仅触摸下拉（`dy > 0 && dy > Math.abs(dx) * 1.5`）、顶部（`canPull()`）、非刷新中且无打开弹窗（`[role="dialog"][data-state="open"], [aria-modal="true"]`）时响应，暴露 `pullDistance`、`phase`（`"idle" | "pulling" | "ready" | "refreshing"`）与事件处理器 `onTouchStart`/`onTouchMove`/`onTouchEnd`/`onTouchCancel`。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts` 一次性冻结全部 key：
    - `lightbox.download`、`lightbox.saveToGallery`、`lightbox.share`、`lightbox.savedToGallery`、`lightbox.saveFailed`、`lightbox.shareFailed`、`lightbox.downloadFailed`
    - `composer.voiceInput`、`composer.voiceInputListening`、`composer.voiceInputFailed`、`composer.voiceInputUnsupported`
    - `share.appliedToDraft`、`share.archivedChannelNotice`、`share.emptyNotice`
    - `pullRefresh.pull`、`pullRefresh.release`、`pullRefresh.refreshing`
- **`T03` UI 接入**：
  - `web/src/components/ImageLightbox.vue`：Android 壳下提供「保存到相册」（`download`）与「系统分享」（`share`）按钮；非 Android Web/PC 提供「下载图片」（`download`）按钮（保留原外链按钮）；操作带加载禁用防重入与 Toast 反馈。
  - `web/src/domains/room/SkillMessageEditor.vue`：新增 `insertText(text: string)` 并加入 `defineExpose`（光标处插入文本，遵守禁用/组合态/最大长度限制）。
  - `web/src/domains/room/RoomComposer.vue`：仅在 `isAndroidShell() && canUseAndroidVoiceInput()` 下在工具栏图片按钮旁渲染克制的麦克风语音输入按钮（PC 桌面端与纯浏览器绝不显示）；新增并暴露 `applySharedDraft(payload: { text?: string; files?: File[] })`（展开折叠输入栏、插入文本并调用 `editor.uploadImages(files)`，**绝不自动提交发送**）。
  - `web/src/domains/room/RoomPage.vue`：移动端 `chat`/`channels`/`tasks` 面板顶部接入 `usePullToRefresh`（桌面端 `enabled: false` 完全禁用），并在工作区就绪及收到 `subscribeAndroidShareReceived` 时消费 `consumeAndroidPendingShare()` 安全注入草稿（归档频道保留待注入并提示用户切换至活跃频道）。

### 4. Android 原生媒体、Share Target 与语音输入（`T02`）

- `AndroidManifest.xml`：在 `MainActivity` 增加 `ACTION_SEND`（`text/plain`、`image/*`）与 `ACTION_SEND_MULTIPLE`（`image/*`）intent-filter；在 `<queries>` 增加 `android.speech.action.RECOGNIZE_SPEECH`。
- 新增 `AndroidMediaHelper.java`：MIME/大小/文件名校验 + `MediaStore` 保存相册 + `cacheDir/shared_media/` + `FileProvider` 系统分享。
- 新增 `AndroidShareIntake.java`：`Intent` 提取与 `ContentResolver` 安全流拷贝（文本 `<= 16000`、单图 `<= 10 MiB`、最多 `6` 张、总计 `<= 20 MiB`）、内存暂存 + 一次性消费并清理临时缓存文件。
- 扩展 `AndroidSpeechBridge.java`：`isSpeechInputSupported`、`createSpeechInputIntent`、`extractFirstSpeechResult`、`buildVoiceInputEventDetailJson`。
- 接线 `AndroidShellBridge.java`、`MainActivity.java`、`strings.xml` / `values-en/strings.xml`，并补充完整 JUnit 单测。

### 5. 帮助文档同步（`T04`）

- 同步更新 `help/content/multi-device/mobile.md`、`help/content/en/multi-device/mobile.md`、`help/content/collaboration/messages-terminal.md`、`help/content/en/collaboration/messages-terminal.md`。

## Parallelism and dependency waves / 并行与依赖波次

- **Wave A（三路同时并行，零文件重叠）**：
  - `UX6-T01`（`前端开发-1`）：Web 桥接封装 + `usePullToRefresh` + `AppIcon` + 全量 i18n 冻结 + 单测
  - `UX6-T02`（`移动端开发`）：Android `AndroidMediaHelper` + `AndroidShareIntake` + `AndroidSpeechBridge` 语音识别 + `MainActivity`/`AndroidShellBridge`/`Manifest` + JUnit 单测
  - `UX6-T04`（`前端开发-3`）：4 篇中英文帮助文档同步
- **Wave B（`T01` 验收后立即启动，与 `T02` 零文件重叠并行）**：
  - `UX6-T03`（`前端开发-2`，依赖 `T01`）：`ImageLightbox`、`SkillMessageEditor`、`RoomComposer`、`RoomPage` 接入与单测
- **Wave C（Lead 最终全面验收）**：
  - `UX6-T05`（`产品`）：真实 diff 审查 + Web / Mobile Hub / Android (`--rerun-tasks`) / Python 跨全仓最终回归验证 + 验收报告 + 6 份 SpecFlow 总收口汇报
