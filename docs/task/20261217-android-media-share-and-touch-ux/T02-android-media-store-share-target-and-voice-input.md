# Task / 任务：T02-android-media-store-share-target-and-voice-input

最后修改时间: 2026-12-17 17:22:00

## Task status / 任务状态

Done

## Links / 关联文档

- Plan: [20261217-android-media-share-and-touch-ux.md](../../plan/20261217-android-media-share-and-touch-ux.md)
- Intent: [20261217-android-media-share-and-touch-ux.md](../../intent/20261217-android-media-share-and-touch-ux.md)

## Goal / 目标

完成 Android 原生侧三大系统级能力：图片保存系统相册（`MediaStore`）与系统分享（`FileProvider` `ACTION_SEND`）、接收外部 App 分享（`ACTION_SEND` / `ACTION_SEND_MULTIPLE` 安全拷贝至应用缓存并供前端一次性消费）、以及原生语音转文字输入（`RecognizerIntent` + `AndroidSpeechBridge` 扩展）。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `mobile/android/app/src/main/AndroidManifest.xml`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidMediaHelper.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShareIntake.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidSpeechBridge.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`
  - `mobile/android/app/src/main/res/values/strings.xml`
  - `mobile/android/app/src/main/res/values-en/strings.xml`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidMediaHelperTest.java`（新增）
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidShareIntakeTest.java`（新增）
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidSpeechBridgeTest.java`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/AndroidShellBridgeTest.java`
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`src/`、`help/`、`mobile/hub/`；禁止 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`AndroidManifest.xml`**：
   - 在 `MainActivity` 下新增 `ACTION_SEND`（`text/plain`、`image/*`）与 `ACTION_SEND_MULTIPLE`（`image/*`）`<intent-filter>`；
   - 在 `<queries>` 下新增 `<intent><action android:name="android.speech.action.RECOGNIZE_SPEECH" /></intent>`。
2. **`AndroidMediaHelper.java`（新增）**：
   - 白名单校验 MIME（`image/png`、`image/jpeg`、`image/webp`、`image/gif`）、合法文件名清洗与扩展名补齐、Base64 严格解码且上限 `20 MiB`；
   - `saveImageToGallery(Context, base64, mimeType, fileName)`：Android 10+（API 29+）使用 `MediaStore.Images.Media` + `RELATIVE_PATH = Pictures/Conflua` + `IS_PENDING` 原子落盘（免存储权限）；低版本回退写入图片目录或优雅返回错误 JSON；
   - `shareImage(Activity, base64, mimeType, fileName)`：清理 `cacheDir/shared_media/` 中 >1h 旧文件，写入图片后经 `FileProvider.getUriForFile(..., packageName + ".fileprovider", file)` 构造 `ACTION_SEND` + `FLAG_GRANT_READ_URI_PERMISSION` + `Intent.createChooser`。
3. **`AndroidShareIntake.java`（新增）**：
   - 在 `Activity` 生命周期内立即从 `Intent`（`ACTION_SEND` / `ACTION_SEND_MULTIPLE`）读取文本（上限 `16000` 字，去除 `\0`）与 `content://` 图片流拷贝至 `cacheDir/incoming_share/`（单张 `<= 10 MiB`、最多 `6` 张、总计 `<= 20 MiB`、MIME 限白名单，同时清理 >1h 旧文件）；
   - 提供线程安全一次性 `consumePendingShareJson()`（返回 JSON 后立即清空内存并删除对应临时缓存文件，严守 D01 仅注入草稿、不自动发送）。
4. **`AndroidSpeechBridge.java`**：
   - 保留全部既有 TTS 能力，新增纯静态可测试工具：`isSpeechInputSupported(Context)`、`createSpeechInputIntent(String rawLang, String prompt)`、`extractFirstSpeechResult(Intent)` 与 `buildVoiceInputEventDetailJson(requestId, status, text, error)`。
5. **`AndroidShellBridge.java` & `MainActivity.java`**：
   - 严格按 Plan §2 暴露 5 个 `@JavascriptInterface` 方法：`saveImageToGallery`、`shareImage`、`consumePendingShare`、`isVoiceInputSupported`、`startVoiceInput`；
   - `MainActivity` 在 `onCreate` 与 `onNewIntent` 接入 `AndroidShareIntake`（热态且 WebView 已就绪时派发 `conflua-android-share-received`），并注册 `voiceInputLauncher`（`ActivityResultContracts.StartActivityForResult`）在系统语音识别返回后派发 `conflua-android-voice-input` 事件。
6. **单元测试**：覆盖 MIME/文件名/超限拦截、分享文本与图片流限额及一次性消费清理、语音识别意图与结果提取、以及 `AndroidShellBridge` 新增 5 个方法的完整契约测试。

## Acceptance criteria / 验收标准

- `uv run --locked --no-sync python scripts/android_run.py test --profile dev` 全部 JUnit 单测与 Debug Java 编译通过。
- `git diff --check` 通过。

## Delivery log / 交付记录

- **已完成实现（2026-12-17）**：
  - `mobile/android/app/src/main/AndroidManifest.xml`：在 `MainActivity` 下新增 `ACTION_SEND`（`text/plain`、`image/*`）与 `ACTION_SEND_MULTIPLE`（`image/*`）`<intent-filter>`；在 `<queries>` 下新增 `android.speech.action.RECOGNIZE_SPEECH`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidMediaHelper.java`：白名单校验 MIME（`image/png`、`image/jpeg`、`image/webp`、`image/gif`）、安全文件名清洗与扩展名补齐、Base64 严格解码上限 `20 MiB`；`saveImageToGallery` 在 API 29+ 通过 `MediaStore.Images.Media`（`Pictures/Conflua` + `IS_PENDING` 原子落盘，免存储权限），低版本安全回退应用图片目录；`shareImage` 清理 `cacheDir/shared_media/` 中 >1h 旧文件，经 `FileProvider`（`${packageName}.fileprovider`）+ `FLAG_GRANT_READ_URI_PERMISSION` 调起 `ACTION_SEND` chooser。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShareIntake.java`：从 `ACTION_SEND` / `ACTION_SEND_MULTIPLE` 提取文本（`<= 16000` 字去 `\0`）与 `content://` 图片流拷贝至 `cacheDir/incoming_share/`（单图 `<= 10 MiB`、最多 `6` 张、总计 `<= 20 MiB`、图片 MIME 白名单，同时清理 >1h 旧文件）；`consumePendingShareJson()` 线程安全一次性返回 JSON 后清空内存并删除缓存文件（严守 D01 仅注入草稿、不自动发送）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidSpeechBridge.java`：完整保留既有 TTS 能力，新增 `isSpeechInputSupported(Context)`、`createSpeechInputIntent(String, String)`、`extractFirstSpeechResult(Intent)`、`extractFirstNonEmpty(List<String>)` 与 `buildVoiceInputEventDetailJson(requestId, status, text, error)`。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/AndroidShellBridge.java`、`MainActivity.java`、`values/strings.xml`、`values-en/strings.xml`：按 Plan §2 暴露 5 个 `@JavascriptInterface` 方法（`saveImageToGallery`、`shareImage`、`consumePendingShare`、`isVoiceInputSupported`、`startVoiceInput`）；`MainActivity` 在 `load()` 与 `onNewIntent()` 接入 `AndroidShareIntake`（热态且 WebView 就绪时派发 `conflua-android-share-received`），并接入 `voiceInputLauncher` 派发 `conflua-android-voice-input` 事件。
  - 单测：`AndroidMediaHelperTest.java`（4 用例）、`AndroidShareIntakeTest.java`（3 用例）、`AndroidSpeechBridgeTest.java`（新增语音输入事件与结果提取测试，共 3 用例）、`AndroidShellBridgeTest.java`（30 个桥接方法契约与新方法测试，共 4 用例）。
- **验证结果**：
  - `uv run --locked --no-sync python scripts/android_run.py test --profile dev`：通过（`17` 个测试套件、`101` 个用例、`0` 失败、`0` 跳过）。
  - `git diff --check`：通过。
