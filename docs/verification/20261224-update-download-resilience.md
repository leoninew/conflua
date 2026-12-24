# Verification / 验证：20261224-update-download-resilience

最后修改时间: 2026-12-24 12:46:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：通过。已在纯 Tauri 桌面收敛基线 `develop` `a2ba5412`（含非 macOS `ditto` 测试替身）之上完成无冲突重基与代码对齐；改动严格限定于授权边界内，未改动 `desktop/`（Rust）、`migrations/`、`scripts/` 与 `src/conflua/infrastructure/tls.py`。
- **实际差异范围（当前基线 `develop` `a2ba5412`）**：
  - 修改 16 个文件：
    - 桌面端更新器（纯 Tauri macOS 原地更新链路）：`src/conflua/bootstrap/desktop/host/update/{__init__,manager,operations,state,transport}.py`
    - Web 前端与 Tauri 更新桥：`web/src/components/AboutInfoContent.vue`、`web/src/i18n/{zh-CN,en}.ts`、`web/src/services/shell/tauriUpdater.ts`
    - Android 与 Mobile Hub：`mobile/android/app/src/main/java/cn/preflite/conflua/AppUpdateManager.java`、`mobile/hub/src/{actions,i18n,renderSettings}.ts`、`mobile/www/index.html`
    - 既有测试补充：`tests/unit/bootstrap/desktop/host/test_update.py`（沿用基线 `a2ba5412` 的 `_stub_macos_ditto_if_needed`，新增 4 项断流续传/分类单测）、`web/tests/services/shell/tauriUpdater.test.ts`
  - 新增 2 个测试文件：`web/tests/components/AboutInfoContent.test.ts`、`mobile/android/app/src/test/java/cn/preflite/conflua/AppUpdateManagerTest.java`。
  - 新增 3 份 Flow 文档：`docs/{intent,plan,verification}/20261224-update-download-resilience.md`。
- **测试合规复核**：新增单测全部使用内存/临时目录替身与 `retry_delay=0.0`，无真实外部网络、无真实数据库、无 `sleep` 竞态断言，定向单测均在显式零警告选项下通过。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/bootstrap/desktop/host/test_update.py` 新增 3 项流式测试通过：`test_download_archive_stream_resumes_after_premature_eof_with_range` 验证 macOS Tauri ZIP 的 `206` + `Content-Range` 续传与最终 SHA-256 一致；`test_download_archive_stream_falls_back_to_full_download_when_range_ignored` 验证中段 `SSLEOFError` 后收到 `200` 自动归零完整重下；`test_download_archive_stream_raises_incomplete_download_error_after_exhausting_retries` 验证重试 3 次耗尽后抛出 `IncompleteDownloadError(downloaded, expected)`。 |
| A02 | 通过 | `test_desktop_update_truncated_download_classifies_as_download_interrupted_and_logs` 实测确认：提前 EOF 截断映射为 `errorCode == "download_interrupted"` 且 `.part` 清理；完整 `200` 响应但声明 `Content-Length` 与 Release 元数据不符仍严格映射为 `errorCode == "verification_failed"`；既有 SHA-256 失配与归档结构缺失用例继续全部通过（18 passed）。 |
| A03 | 通过 | `manager.py` `_run_download` 在策略边界记录单次 `logger.warning`，`test_desktop_update_truncated_download_classifies_as_download_interrupted_and_logs` 通过 `caplog` 断言日志同时覆盖 `error_code=download_interrupted` 与 `error_code=verification_failed`；`operations.py` 大小不符异常附带实际与预期字节数。 |
| A04 | 通过 | `web/tests/components/AboutInfoContent.test.ts`（3 passed，零警告）验证 `download_interrupted` 中英文文案、`network_error` / `timeout` 在 `latestVersion` 非空时展示「重试」与「检查更新」、`latestVersion` 为空时仅展示「检查更新」以及 `verification_failed` 文案保留；`web/tests/services/shell/tauriUpdater.test.ts`（6 passed，零警告）验证 Windows Tauri 插件的 `unexpected EOF` 响应体截断映射为 `download_interrupted`；`mobile/hub` 通过 `typecheck:hub` 并重建 `mobile/www/index.html`；`AppUpdateManagerTest.java`（4 项 JUnit）随 Gradle `:app:testDebugUnitTest` 全部通过。 |
| A05 | 通过 | 在 `a2ba5412` 基线上复验：Python（`ruff`/`mypy`/定向 `test_update.py` 18 passed 零警告）、Web（`vue-tsc`/`eslint`/`prettier`/定向 9 passed 零警告）与 Android（Gradle `BUILD SUCCESSFUL`）全部通过；此前在同代码树基线已跑通全量 Python 1610 passed 与 Web 1184 passed；`git diff --check` 无空白或冲突问题。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync ruff check .`（仓库根） | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .`（仓库根） | 通过（`1321 files already formatted`） |
| `uv run --locked --no-sync mypy src tests`（仓库根） | 通过（`Success: no issues found in 522 source files`） |
| `uv run --locked --no-sync pytest tests/unit/bootstrap/desktop/host/test_update.py -W error`（仓库根） | 通过（`18 passed`，零警告，基于 `a2ba5412`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`（仓库根） | 通过（`1610 passed in 70.42s`；注：并行跑三端时曾触发无关用例 `test_resolver_returns_stale_cached_key_when_stat_blocks` 0.05s CPU 抖动，单独复跑 1610 全绿） |
| `corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format`（`web/`） | 通过（`vue-tsc --build`、`eslint .`、`prettier --check .` 全绿） |
| `corepack.cmd pnpm exec vitest run tests/components/AboutInfoContent.test.ts tests/services/shell/tauriUpdater.test.ts --reporter=default --silent=false --no-color`（`web/`） | 通过（`2 files / 9 passed`，零警告） |
| `corepack.cmd pnpm run test`（`web/`） | 通过（`184 passed (184)` / `1184 passed (1184)`） |
| `corepack.cmd pnpm run typecheck:hub && corepack.cmd pnpm run build:hub`（`mobile/`） | 通过（`tsc --noEmit` 通过，`mobile/www/index.html` 128,739 bytes） |
| `uv run --locked --no-sync python scripts/android_run.py test --profile dev`（仓库根） | 通过（Gradle `:app:testDebugUnitTest` `BUILD SUCCESSFUL`） |
| `git diff --check`（仓库根） | 通过（退出码 0） |
| Rust `cargo fmt`/`clippy`/`test`（`desktop/`）与 `mypy migrations` / `mypy scripts` | 未运行（本次未改动 `desktop/`、`migrations/` 与 `scripts/`） |

## Risks and conclusion / 风险与结论

- **验证结论**：本轮修复在 `a2ba5412`（纯 Tauri 桌面收敛）基线上满足 `A01`–`A05` 全部验收标准，可进入提交流程并随新一版正式发布。
- **生效边界与待决策项**：
  1. **存量旧版 `v0.228.0` 与已发布 `v0.237.1` 不追溯生效**：升级下载逻辑运行在已安装客户端进程内；随 `v0.238.1` 及后续新版本发布后，客户端升级至该版本起的后续 macOS Tauri、Windows Tauri 及 Android 应用内升级均生效。
  2. **提交与发布**：整理提交历史并提交本修复后，统一刷新版本号与 `RELEASE.md` / `RELEASE.en.md` 进入发版流程。
