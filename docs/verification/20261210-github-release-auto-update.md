# Verification / 验证：github-release-auto-update

最后修改时间: 2026-12-10 19:06:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261210-github-release-auto-update.md`（`Accepted`）
- 计划文档：`docs/plan/20261210-github-release-auto-update.md`（`Accepted`）
- 基线与改动：基于 `develop@5c87f28`，完成 CI 发布校验资产、PC 桌面端更新器（Windows/macOS）、Android 原生壳更新器、Web 统一更新服务与 UI 及全量单元测试与构建，无范围外改动。
- 频道任务 `T1`（`0SG2CA3FM0096`）：单人全栈交付与验收完成。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `.github/workflows/build-desktop.yml` 与 `.github/workflows/build-android.yml` 已在发布步骤为各平台桌面 ZIP 和签名 Release APK 生成并上传 `.sha256` 校验文件，未破坏原有构建与发布逻辑。 |
| A02 | 通过 | 新增 `src/conflua/bootstrap/desktop_update.py` 并接入 `src/conflua/bootstrap/desktop.py`；`tests/unit/bootstrap/test_desktop_update.py`（10 项测试）与 `test_desktop.py`（49 项测试）全部通过，覆盖 SemVer、资产选择与回退、白名单域名校验、SHA-256 与 ZIP 路径/结构校验、安装能力探测（含 macOS App Translocation）、回滚脚本生成及 `DesktopWindowBridge` 接线。 |
| A03 | 通过 | 扩展 `SimpleJson.java` 支持嵌套对象/数组与整型精确解析，新增 `GitHubReleaseUpdateChecker.java`、`AppUpdateManager.java`，更新 `AndroidManifest.xml`（`REQUEST_INSTALL_PACKAGES`）、`MainActivity.java` 与 `mobile/README.md`；`GitHubReleaseUpdateCheckerTest.java`（7 项测试）在内的全部 45 项 Android JUnit 单测及 `assembleDebug` 全绿，`aapt2 dump badging` 确认 `cn.preflite.conflua` 与 `REQUEST_INSTALL_PACKAGES` 权限已正确打入 APK。 |
| A04 | 通过 | 新增 `web/src/services/appUpdateTypes.ts`、`desktopUpdate.ts`、`appUpdate.ts`、`AppUpdateSection.vue`、`AppUpdateSettingsCard.vue`，扩展 `capacitorShell.ts`、`ClientSettingsPage.vue`、`AppMenu.vue`、`SettingsPage.vue`、`settingsNavigation.ts`、`App.vue` 及双语 i18n；`web/tests/services/appUpdate.test.ts` 与 `ClientSettingsPage.test.ts` 验证双端桥接、发现版本、进度事件、下载/取消/安装与无桥接环境降级。 |
| A05 | 通过 | 后端 `mypy` / `ruff` / `pytest`、前端 `typecheck` / `lint` / `format` / `test` / `build`、Android `testDebugUnitTest` / `assembleDebug` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（392 source files，0 errors） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 source files，0 errors） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（882 files already formatted） |
| `uv run --locked --no-sync pytest tests/unit` | 通过（971 passed） |
| `web`: `pnpm run typecheck` (`vue-tsc --build`) | 通过 |
| `web`: `pnpm run lint` (`eslint .`) | 通过（0 errors, 0 warnings） |
| `web`: `pnpm run format` (`prettier --check .`) | 通过（修复 6 个新/改文件格式后复验全绿） |
| `web`: `pnpm run test` (`vitest run`) | 通过（102 test files, 741 tests passed） |
| `web`: `pnpm run build` (`vue-tsc --build && vite build --mode prod`) | 通过（6.94s） |
| `mobile/android`: `.\gradlew.bat testDebugUnitTest assembleDebug` | 通过（45 tests passed，Debug APK 构建成功） |
| `aapt2 dump badging mobile/android/app/build/outputs/apk/debug/app-debug.apk` | 通过（`cn.preflite.conflua`、`versionCode=139000`、`versionName=0.139.0`、包含 `REQUEST_INSTALL_PACKAGES`） |

## Risks and conclusion / 风险与结论

- **真机与打包实测提示**：本轮已完成后端/前端/Android 全量单测与 Debug APK 编译构建，尚未在真实 GitHub Release 新版本 Tag 环境下执行端到端真机覆盖安装（Android 未知来源权限跳转 + Release 签名同密钥覆盖）与冻结态 PC（Windows/macOS）真实目录替换演练；建议在下一次正式发版（打 `vX.Y.Z` Tag 后）分别在 Windows/macOS 打包版和 Android Release 包上做一次回归实测。
- **GitHub API 限流**：未认证请求受 GitHub 单 IP 60 次/小时限制，已通过 6 小时静默检查冷却与限流错误提示 + 手动跳转 GitHub Releases 兜底缓解。
- **结论**：全部验收标准（`A01`–`A05`）均已达成，可按用户授权进入提交阶段。
