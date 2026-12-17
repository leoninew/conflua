# Task / 任务：T01-web-android-media-share-voice-bridge-and-i18n

最后修改时间: 2026-12-17 17:24:30

## Task status / 任务状态

Done

## Links / 关联文档

- Plan: [20261217-android-media-share-and-touch-ux.md](../../plan/20261217-android-media-share-and-touch-ux.md)
- Intent: [20261217-android-media-share-and-touch-ux.md](../../intent/20261217-android-media-share-and-touch-ux.md)

## Goal / 目标

完成 SpecFlow #6（`UX6`）Web 侧基础层与全量 i18n 冻结：Android 媒体保存/分享/接收分享/语音输入桥接封装（`capacitorShellMedia.ts`）、移动端下拉刷新 composable（`usePullToRefresh.ts`）、图标补充（`mic`/`share`）与全量中英文文案冻结，供 `T03` 立即接入。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/components/AppIcon.vue`（仅补充 `mic`、`share`）
  - `web/src/services/capacitorBridgeCore.ts`
  - `web/src/services/capacitorShellMedia.ts`（新增）
  - `web/src/services/capacitorShell.ts`
  - `web/src/composables/usePullToRefresh.ts`（新增）
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/services/capacitorShellMedia.test.ts`（新增）
  - `web/tests/composables/usePullToRefresh.test.ts`（新增）
  - 本任务单（回填交付证据）
- **禁止修改**：`mobile/`、`src/`、`help/`、`web/src/components/ImageLightbox.vue`、`web/src/domains/`、`web/src/App.vue`；禁止新增 npm 依赖；禁止全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/components/AppIcon.vue`**：引入 `@lucide/vue` 的 `Mic`（`"mic"`）与 `Share2`（`"share"`）。
2. **`web/src/services/capacitorBridgeCore.ts`**：`AndroidShellBridge` 新增 Plan §2 冻结的 5 个可选方法签名。
3. **`web/src/services/capacitorShellMedia.ts`**（新增，并在 `capacitorShell.ts` re-export）：
   - 严格按 Plan §2–§3 冻结事件名与导出函数：
     - `ANDROID_SHARE_RECEIVED_EVENT = "conflua-android-share-received"`、`ANDROID_VOICE_INPUT_EVENT = "conflua-android-voice-input"`、`MAX_MEDIA_BYTES = 20 * 1024 * 1024`；
     - `fetchSameOriginImagePayload(src, fallbackName?)`：仅放行同源 `http(s):`（与 `window.location.origin` 一致）、`blob:` 与 `data:image/*`，校验 MIME 白名单（`image/png`、`image/jpeg`、`image/webp`、`image/gif`）及字节大小 `<= 20 MiB`，返回 `{ base64, mimeType, fileName, blob }`；
     - `canUseAndroidMediaActions()`、`saveImageViaAndroid(src, fallbackName?)`、`shareImageViaAndroid(src, fallbackName?)`、`downloadImageInBrowser(src, fallbackName?)`；
     - `canConsumeAndroidShare()`、`consumeAndroidPendingShare()`、`subscribeAndroidShareReceived(listener)`、`sharedImageToFile(image)`；
     - `canUseAndroidVoiceInput()`、`startAndroidVoiceInput(lang?)`（唯一 `requestId`、监听 `ANDROID_VOICE_INPUT_EVENT`、30s 超时清理）。
4. **`web/src/composables/usePullToRefresh.ts`**（新增）：
   - 实现移动端顶部下拉刷新手势逻辑：`enabled()`、`refreshing()`、`canPull()`、`onRefresh()`；拒绝弹窗打开态（`[role="dialog"][data-state="open"], [aria-modal="true"]`）、非顶部滚动与横向滑动；`threshold = 64`、`maxPull = 104`、阻尼系数 `0.45`；暴露 `pullDistance`、`phase` 与 `onTouchStart`/`onTouchMove`/`onTouchEnd`/`onTouchCancel`。
5. **`web/src/i18n/zh-CN.ts` & `en.ts`**：一次性补齐 Plan §3 列出的全部 `lightbox.*`、`composer.voice*`、`share.*`、`pullRefresh.*` 中英文文案。

## Acceptance criteria / 验收标准

- 单测覆盖：同源/跨源图片守卫与大小上限拦截、Android 保存/分享桥接、一次性分享载荷解析与 `File` 转换、语音识别事件匹配与取消/错误/超时处理、下拉刷新顶部触发与非顶部/横滑/弹窗态防误触、`tests/i18n.test.ts` 通过。
- `pnpm --dir web typecheck`、文件范围 `eslint`/`prettier --check`、`vitest`、`git diff --check` 全通过。

## Delivery log / 交付记录

- `2026-12-17 17:21:49` `前端开发-1`（`0SJ8TW59003CJ`）接收并行任务 `UX6-T01`（`0SJ9SSBBW011Q`，分配编号 `UX6-D01`），将频道任务置为 `in_progress` 并完成开发与验证。
- 交付清单（严格限于 `UX6-T01` 可写边界，未改动 `mobile/`、`src/`、`help/`、`ImageLightbox.vue`、`web/src/domains/`、`App.vue`、`package.json`，未新增 npm 依赖）：
  - `web/src/components/AppIcon.vue`：从 `@lucide/vue` 补充 `Mic`（`"mic"`）与 `Share2`（`"share"`）。
  - `web/src/services/capacitorBridgeCore.ts`：`AndroidShellBridge` 新增 `saveImageToGallery`、`shareImage`、`consumePendingShare`、`isVoiceInputSupported`、`startVoiceInput` 5 个可选方法签名。
  - `web/src/services/capacitorShellMedia.ts`（新增）& `web/src/services/capacitorShell.ts`（统一 re-export）：
    - 冻结常量 `ANDROID_SHARE_RECEIVED_EVENT = "conflua-android-share-received"`、`ANDROID_VOICE_INPUT_EVENT = "conflua-android-voice-input"`、`MAX_MEDIA_BYTES = 20 * 1024 * 1024`；
    - 实现 `fetchSameOriginImagePayload`（严格放行同源 `http(s):`、`blob:`、`data:image/*` + `image/png|jpeg|webp|gif` 白名单 + `<= 20 MiB`）、`canUseAndroidMediaActions`、`saveImageViaAndroid`、`shareImageViaAndroid`、`downloadImageInBrowser`；
    - 实现 `canConsumeAndroidShare`、`consumeAndroidPendingShare`、`subscribeAndroidShareReceived`、`sharedImageToFile`；
    - 实现 `canUseAndroidVoiceInput` 与 `startAndroidVoiceInput`（匹配 `requestId`、30s 超时清理）。
  - `web/src/composables/usePullToRefresh.ts`（新增）：顶部下拉刷新手势 composable（`threshold = 64`、`maxPull = 104`、`damping = 0.45`，避让打开弹窗 `[role="dialog"][data-state="open"], [aria-modal="true"]`、非顶部滚动与横向滑动），暴露 `pullDistance`、`phase`、`onTouchStart`/`onTouchMove`/`onTouchEnd`/`onTouchCancel`。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`：一次性冻结补齐全部 `lightbox.*`、`composer.voice*`、`share.*`、`pullRefresh.*` 中英文文案。
  - 单测：`web/tests/services/capacitorShellMedia.test.ts`（新增，4 条）与 `web/tests/composables/usePullToRefresh.test.ts`（新增，2 条）。
- 验证结果：
  - `pnpm --dir web exec vitest run tests/services/capacitorShellMedia.test.ts tests/composables/usePullToRefresh.test.ts tests/services/capacitorShell.test.ts tests/i18n.test.ts`：**4 个测试文件、20 条用例全部通过**
  - `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 错误）**
  - `pnpm --dir web exec eslint src/components/AppIcon.vue src/services/capacitorBridgeCore.ts src/services/capacitorShellMedia.ts src/services/capacitorShell.ts src/composables/usePullToRefresh.ts src/i18n/zh-CN.ts src/i18n/en.ts tests/services/capacitorShellMedia.test.ts tests/composables/usePullToRefresh.test.ts`：**通过（0 警告/错误）**
  - `pnpm --dir web exec prettier --check`（上述 9 个 T01 文件）：**通过**
  - `git diff --check`：**通过**
