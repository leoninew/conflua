# Task / 任务：T03-web-lightbox-pull-to-refresh-composer-voice-and-share

最后修改时间: 2026-12-17 17:39:00

## Task status / 任务状态

Done

## Links / 关联文档

- Plan: [20261217-android-media-share-and-touch-ux.md](../../plan/20261217-android-media-share-and-touch-ux.md)
- Depends on: [T01-web-android-media-share-voice-bridge-and-i18n.md](./T01-web-android-media-share-voice-bridge-and-i18n.md)

## Goal / 目标

完成 `UX6` 前端 UI 接线：图片灯箱保存相册/系统分享/浏览器下载、输入框 Android 语音转文字插入与接收分享草稿注入（严守 D01 绝不自动发送）、以及移动端工作区下拉刷新交互，并补充完整单元测试。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/components/ImageLightbox.vue`
  - `web/src/domains/room/SkillMessageEditor.vue`
  - `web/src/domains/room/RoomComposer.vue`
  - `web/src/domains/room/RoomPage.vue`
  - `web/tests/components/ImageLightbox.test.ts`（新增）
  - `web/tests/domains/room/RoomComposerVoiceAndShare.test.ts`（新增）
  - 本任务单（回填交付证据）
- **禁止修改**：`mobile/`、`src/`、`help/`、`web/src/i18n/*`、`web/src/services/*`、`web/src/composables/*`；禁止全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/components/ImageLightbox.vue`**：
   - Android 壳（`isAndroidShell() && canUseAndroidMediaActions()`）：展示「保存到相册」（`download`）与「系统分享」（`share`）按钮，分别调用 `saveImageViaAndroid` / `shareImageViaAndroid` 并展示对应 Toast（`lightbox.savedToGallery` / `lightbox.saveFailed` / `lightbox.shareFailed`），操作中防重入；
   - 非 Android Web/PC：展示「下载图片」（`download`）按钮调用 `downloadImageInBrowser`（失败弹 `lightbox.downloadFailed`），并保留原外链按钮。
2. **`web/src/domains/room/SkillMessageEditor.vue`**：
   - 新增 `insertText(text: string): boolean`（在当前光标处安全插入文本，遵守 `disabled`/`composing`/`messageMaxLength` 限制并聚焦）并加入 `defineExpose`。
3. **`web/src/domains/room/RoomComposer.vue`**：
   - 仅当 `isAndroidShell() && canUseAndroidVoiceInput()` 时在 `.composer-actions` 上传图片按钮旁渲染克制麦克风按钮（`AppIcon name="mic"`，监听中给出视觉态/禁用重入），调用 `startAndroidVoiceInput(locale)` 并将识别结果插入光标；不支持或非 Android 绝不渲染；
   - 新增并暴露 `applySharedDraft(payload: { text?: string; files?: File[] }): boolean`：展开折叠输入栏、插入分享文本（若有）并调用 `editor.uploadImages(files)`（若有），**绝不自动调用 `submit()`**。
4. **`web/src/domains/room/RoomPage.vue`**：
   - 移动端（`mobile === true`）为 `chat`、`channels`、`tasks` 视图顶部挂载 `usePullToRefresh` 轻提示条（桌面端 `enabled: () => false` 完全禁控），拉动触发既有 `dataSync.loadRoom()` / `tasks.loadTasks()`；
   - 挂载及 `subscribeAndroidShareReceived` 时检查 `consumeAndroidPendingShare()`：若当前处于可写频道（非归档且 `composer` 就绪），通过 `applySharedDraft` 注入草稿并弹 `share.appliedToDraft` Toast；若当前为归档频道，暂存并弹 `share.archivedChannelNotice` 提示用户切换至活跃频道后自动注入。

## Acceptance criteria / 验收标准

- 单测覆盖：灯箱在 Android/Web 双模式下的按钮显隐与保存/分享/下载行为、语音按钮仅在 Android 支持态渲染及文本插入、接收分享内容仅填入草稿且绝不自动触发 `send` 事件。
- `pnpm --dir web typecheck`、文件范围 `eslint`/`prettier --check`、`vitest`、`git diff --check` 全通过。

## Delivery log / 交付记录

- 2026-12-17 17:25（`前端开发-2` / `UX6-D03`）：已接收任务 `UX6-T03`，并将频道任务 `0SJ9SX78R00TD` 更新为 `in_progress`。
- 2026-12-17 17:34（`前端开发-2` / `UX6-D03`）：完成全部实现与自测验证（保持任务状态 `in_progress` 待验收）：
  - `web/src/components/ImageLightbox.vue`：Android 壳（`isAndroidShell() && canUseAndroidMediaActions()`）展示「保存到相册」（`download`）与「系统分享」（`share`）按钮，分别调用 `saveImageViaAndroid` / `shareImageViaAndroid` 并反馈 `lightbox.savedToGallery` / `lightbox.saveFailed` / `lightbox.shareFailed` Toast，操作期间防重入；非 Android 端展示「下载图片」（`download`，调用 `downloadImageInBrowser` 并在异常时弹 `lightbox.downloadFailed`）同时保留「打开原图」外链。
  - `web/src/domains/room/SkillMessageEditor.vue`：新增并暴露 `insertText(text: string): boolean`，在当前光标选区安全插入文本并遵守 `disabled` / `composing` / `messageMaxLength`（超长触发 `tooLong` 并拒绝）限制后聚焦，保留既有 `uploadImages` 等暴露方法。
  - `web/src/domains/room/RoomComposer.vue`：仅在 `isAndroidShell() && canUseAndroidVoiceInput()` 下在 `.composer-actions` 图片按钮旁渲染麦克风语音按钮（`mic`），监听中禁用防重入，调用 `startAndroidVoiceInput(locale)` 将文本插入光标；新增并暴露 `applySharedDraft(payload)` 展开折叠栏、注入文本与图片附件并**严守 D01 绝不调用 `submit()` 或触发 `send`**。
  - `web/src/domains/room/RoomPage.vue`：仅在移动端（`mobile === true`，桌面端 `enabled` 恒 `false`）为 `channels`、`chat`、`tasks` 视图顶部接入 `usePullToRefresh` 轻指示条，松手分别触发 `dataSync.loadRoom()` 与 `tasks.refreshTasks()`；挂载、`onActivatedResume` 及 `subscribeAndroidShareReceived` 时消费 `consumeAndroidPendingShare()`，活跃可写频道通过 `applySharedDraft` 注入草稿并弹 `share.appliedToDraft`，归档频道或未就绪时暂存并弹 `share.archivedChannelNotice` 待切换活跃频道后自动注入（绝不自动发送）。
  - 验证结果：
    - `pnpm --dir web exec vitest run tests/components/ImageLightbox.test.ts tests/domains/room/RoomComposerVoiceAndShare.test.ts tests/domains/room/RoomComposerPolish.test.ts tests/domains/room/roomWorkbenchShortcuts.test.ts`：4 个测试文件 / 16 条用例全部通过（含新增 `ImageLightbox.test.ts` 3 条、`RoomComposerVoiceAndShare.test.ts` 5 条）。
    - `pnpm --dir web typecheck`（`vue-tsc --build`）：通过。
    - 本任务 6 个代码/测试文件 `eslint`：0 error / 0 warning；`prettier --check`：通过。
    - `git diff --check`：通过。
- 2026-12-17 17:39（`前端开发-2` / `UX6-D03`）：按 `@产品` diff 审查意见补齐 2 处移动端下拉刷新手势冲突防误触细节与回归测试并复检通过：
  - `web/src/domains/room/RoomPage.vue`：`pullRefreshListeners(ptr, ignoreSelector?)` 新增 `touchstart` 守卫，分别对 `chatPull` 忽略 `.room-composer`、对 `tasksPull` 忽略 `.task-dag-container`；`tasksPull.canPull()` 在 `tabEl` 存在时检测到 `.task-dag-container` 即返回 `false`，仅在 `.task-list` 顶部（`scrollTop <= 1`）或未挂载 DOM 时允许下拉。
  - `web/tests/domains/room/RoomComposerVoiceAndShare.test.ts`：补充 `.room-composer` 触摸忽略、任务 DAG 视图禁拉与列表视图顶部允许拉取的回归断言。
  - 复跑 `vitest`（4 个测试文件 / 16 条用例全通过）、`pnpm --dir web typecheck`、本任务 6 文件 `eslint`/`prettier --check` 与 `git diff --check` 全通过。
