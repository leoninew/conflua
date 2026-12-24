# Plan / 计划：20261224-update-download-resilience

最后修改时间: 2026-12-24 12:46:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261224-update-download-resilience.md`（状态：`Accepted`）
- 已确认范围：桌面端更新传输/状态/日志、Web 前端「关于」更新区文案与重试动作、Android 更新截断判定与 Mobile Hub 产物，以及三端配套单元测试；不触碰 `desktop/` Rust 外壳、`migrations/`、`scripts/` 与既有 `v0.237.1` Release 资产。
- 验收编号：`A01`、`A02`、`A03`、`A04`、`A05`。

## Technical decisions / 技术设计与决策

1. **流式下载短读检测与 `Range` 续传重试（`src/conflua/bootstrap/desktop/host/update/transport.py`）**：
   - 新增 `IncompleteDownloadError(OSError)`，携带 `downloaded` 与 `expected` 字段；新增 `DOWNLOAD_STREAM_MAX_ATTEMPTS = 4`、`DOWNLOAD_RETRY_DELAY_SECONDS = 0.25` 及 `_parse_content_length` / `_parse_content_range` / `_response_status_code` 辅助函数。
   - 扩展 `_is_transient_network_error`，纳入 `ConnectionAbortedError`、`http.client.IncompleteRead`、`http.client.RemoteDisconnected`、`IncompleteDownloadError`（保持 `TimeoutError` 不自动重试，延续现有超时语义）。
   - `download_archive_stream` 按最多 `max_attempts` 次循环：
     - 若已有已落盘字节（`downloaded > 0`、`downloaded < expected_size` 且 `dest_path.stat().st_size == downloaded`），附加 `Range: bytes=<offset>-` 请求头（Python `HTTPRedirectHandler` 跨 302 重定向保留 `Range` 头）。
     - 收到 `206 Partial Content` 且 `Content-Range` 起始偏移、总长度与 `Content-Length` 一致时以 `"ab"` 模式续写并沿用已有 `hasher`；收到 `200 OK` 时自动归零并 `"wb"` 完整重下；收到 `416` 或错位 `206` 时删除残片并从 0 重试。
     - 每次响应流结束后校验：`expected_attempt_bytes is not None and attempt_bytes < expected_attempt_bytes`，或 `expected_attempt_bytes is None and expected_size is not None and downloaded < expected_size`，命中即抛 `IncompleteDownloadError`；若未耗尽重试次数则记录 retry `WARNING` 并线性退避重试，否则向外传播。
     - 完整 `200 OK` 响应若 `Content-Length` 与 `expected_size` 不符但已读满响应体，不视作传输中断，留交 `operations.py` 触发 `ArchiveVerificationError`。
2. **错误码边界与单点日志（`state.py`、`operations.py`、`manager.py`、`__init__.py`）**：
   - `state.py` 的 `_classify_download_error` 按优先级映射：`HTTPError` → `rate_limited`/`http_error`；超时 → `timeout`；`IncompleteDownloadError`/`http.client.IncompleteRead` → `download_interrupted`；瞬态网络错误/`URLError` → `network_error`；`ArchiveVerificationError` → `verification_failed`；其余 → `download_failed`。
   - `operations.py` 在完整下载大小与 Release 元数据不符时输出 `Downloaded archive size ({downloaded} bytes) does not match release metadata ({candidate.asset_size} bytes)`。
   - `manager.py` 的 `_run_download` 在策略边界记录一次 `logger.warning("Desktop update download failed version=%s asset=%s error_code=%s reason=%s", ...)`，避免多层重复打堆栈且不输出敏感字段。
3. **前端与移动端契约对齐（`web/`、`mobile/`）**：
   - Web `AboutInfoContent.vue` 与 `web/src/i18n/{zh-CN,en}.ts` 新增 `download_interrupted` 映射，并将 `download_interrupted`、`network_error`、`timeout` 加入 `canRetryDownload`（仍以 `Boolean(snap?.latestVersion)` 为前提，保证检查更新失败未发现版本时仅展示「检查更新」）。
   - Windows 纯 Tauri 前端更新桥 `web/src/services/shell/tauriUpdater.ts` 新增 `DOWNLOAD_INTERRUPTED_ERROR_PATTERN`（匹配 `unexpected eof`、`early eof`、`incomplete message/body/read`、`truncat`），将 Tauri 插件下载体中断归类为 `download_interrupted`。
   - Android `AppUpdateManager.java` 提取纯 JVM 可测的静态方法 `verifyDownloadedByteCount(written, contentLength, expectedAssetSize)` 与 `IncompleteDownloadException`，提前截断映射为 `download_interrupted`，完整响应大小不符保留为 `verification_failed`。
   - Mobile Hub `mobile/hub/src/{actions,renderSettings,i18n}.ts` 同步 `download_interrupted` 文案与重试条件，并通过 `pnpm run build:hub` 重建 `mobile/www/index.html`。
4. **兼容性与回退策略**：
   - `download_archive_stream` 新增 `max_attempts` 与 `retry_delay` 均提供默认值，向后兼容现有调用方与测试替身；若需回退，直接还原本次涉及的 14 个修改文件并删除 2 个新增测试文件即可，无持久化 Schema 或配置迁移副作用。
   - 生效边界：存量 `v0.228.0` 二进制不受仓库提交追溯影响，需升级至包含本次修复的新发版本后，后续自升级即自动启用新机制。

## Implementation steps / 实施步骤

1. **桌面端更新器加固**：修改 `src/conflua/bootstrap/desktop/host/update/{transport,operations,state,manager,__init__}.py`，实现短读识别、`Range` 续传/回退、错误分流与边界日志。
2. **Web 前端错误反馈更新**：修改 `web/src/components/AboutInfoContent.vue` 与 `web/src/i18n/{zh-CN,en}.ts`，补齐 `download_interrupted` 文案并扩展 `canRetryDownload`。
3. **Android 与 Mobile Hub 对齐**：修改 `mobile/android/app/src/main/java/cn/preflite/conflua/AppUpdateManager.java` 与 `mobile/hub/src/{actions,renderSettings,i18n}.ts`，运行 `typecheck:hub` 与 `build:hub` 同步 `mobile/www/index.html`。
4. **补充轻量单元测试**：
   - `tests/unit/bootstrap/desktop/host/test_update.py` 覆盖 `Range` 206 续传、200 回退重下、重试耗尽、错误分流与告警日志；
   - `web/tests/components/AboutInfoContent.test.ts` 覆盖错误文案渲染与重试按钮条件；
   - `mobile/android/app/src/test/java/cn/preflite/conflua/AppUpdateManagerTest.java` 覆盖 Android 字节数分流。
5. **运行质量门禁与全量单元测试**：依次执行 Python（`ruff`/`mypy`/`pytest`）、Web（`typecheck`/`lint`/`format`/`vitest`）与 Android（`typecheck:hub`/`build:hub`/Gradle `testDebugUnitTest`）并复核 `git diff --check`。

## Tasks and dependencies / 任务拆解与依赖

小变更由单一主责直接实施与验收，不拆分独立子任务文档。

- 方案修订与授权依据：初版基于 `a49d3cf0`，后按频道 `0SMEDE60R0BNJ` `messageSeq: 10/14/21` 对齐并压缩至纯 Tauri 桌面收敛基线 `a2ba5412`（含非 macOS `ditto` 测试替身）；工作目录为仓库根目录，授权来源为 `messageSeq: 3 / 5 / 10 / 14 / 21`。

## Checks and review / 检查与审查记录

- **检查入口**：
  - Python：`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync pytest tests/unit/bootstrap/desktop/host/test_update.py -W error`、`uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
  - Web：`cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format`、`cd web && corepack.cmd pnpm exec vitest run tests/components/AboutInfoContent.test.ts --reporter=default --silent=false --no-color`、`cd web && corepack.cmd pnpm run test`
  - Mobile / Android：`cd mobile && corepack.cmd pnpm run typecheck:hub && corepack.cmd pnpm run build:hub`、`uv run --locked --no-sync python scripts/android_run.py test --profile dev`
- **实际偏差与审查结论**：实施与计划完全对齐，无范围蔓延；首轮 `ruff` 检出测试行超 100 列与 2 处格式换行，已在最终只读门禁前修复并通过全部受影响三端检查与全量单测（详见 `docs/verification/20261224-update-download-resilience.md`）。
