# Intent / 意图：20261224-update-download-resilience

最后修改时间: 2026-12-24 12:46:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：PC 桌面端（PyWebView `v0.228.0`）通过系统内置升级功能下载远端 GitHub Release `v0.237.1`（`conflua-0.237.1-windows-x64.zip`，42,105,006 B）时，界面报错「安装包完整性校验失败，请重试或前往 GitHub Releases 下载。」。
- **现场与代码核验结论**：
  - 远端 `v0.237.1` 全部 14 项 Release 资产（7 份主包与 7 份 `.sha256`）的 GitHub API `digest`、`.sha256` 内容与 6 份桌面 ZIP 内部目录结构均完整无误，同机 4 次实测下载 `conflua-0.237.1-windows-x64.zip` 均通过校验。
  - 根因在当前 `develop` 代码依然存在的三处缺陷：① `transport.py` 对共享 `SSLContext` 开启 `ignore_unexpected_eof=True` 且 `response.read(DOWNLOAD_CHUNK_BYTES)` 遇到提前 EOF 时 Python `http.client.HTTPResponse.read(amt)` 不抛 `IncompleteRead`，同时流式读体无重试/续传；② 断流返回残缺字节数后，`operations.py` 将 `downloaded != candidate.asset_size` 抛为 `ArchiveVerificationError`，被误归类为 `verification_failed`（Android 端 `AppUpdateManager.java` 存在同类字节不足归类问题）；③ `manager.py` 的 `_run_download` 捕获异常后未写入日志，排障无依据。
- **目标**：
  1. 在不破坏现有 SHA-256 与归档结构强校验的前提下，识别下载流中途截断并在单次下载中自动执行有限次 `Range` 断点续传/完整重下重试；
  2. 将下载中断、网络异常与真实安装包完整性校验失败严格区分，前端提供准确中英文文案与「重试」下载入口；
  3. 补齐桌面端下载失败的策略边界告警日志，并同步对齐 Android 端与 Mobile Hub 的下载中断归类。
- **约束与生效边界**：
  - 应用内升级由**当前已安装的旧版客户端二进制**执行下载与校验，本次修复**无法追溯改变**存量已安装的 `v0.228.0` 客户端在当前这一跳（`v0.228.0 → 新版`）的行为；修复将在客户端升级至包含本次提交的发布版本之后，对后续所有应用内升级生效。
  - 不改动外部 HTTP/MCP 契约、不放宽 SHA-256 或 ZIP/NSIS 布局校验、不引入新第三方依赖。

## Scope / 范围

- **纳入范围**：
  - 桌面端更新下载传输、错误归类与边界日志（纯 Tauri macOS 原地更新链路）：`src/conflua/bootstrap/desktop/host/update/{transport,operations,state,manager,__init__}.py`；
  - Web 前端更新状态文案、重试按钮条件与 Tauri 更新器断流错误识别：`web/src/components/AboutInfoContent.vue`、`web/src/i18n/{zh-CN,en}.ts`、`web/src/services/shell/tauriUpdater.ts`；
  - Android 更新字节截断判定与 Mobile Hub 文案/构建产物：`mobile/android/app/src/main/java/cn/preflite/conflua/AppUpdateManager.java`、`mobile/hub/src/{actions,renderSettings,i18n}.ts`、`mobile/www/index.html`；
  - 配套单元测试：`tests/unit/bootstrap/desktop/host/test_update.py`、`web/tests/components/AboutInfoContent.test.ts`、`web/tests/services/shell/tauriUpdater.test.ts`、`mobile/android/app/src/test/java/cn/preflite/conflua/AppUpdateManagerTest.java`。
- **明确不纳入**：
  - 不重新打包或替换已发布的 GitHub Release `v0.237.1` 资产（已验证远端包完整）；
  - 不修改 Tauri Rust 原生外壳（`desktop/`）、数据库迁移（`migrations/`）与构建发版脚本（`scripts/`）；
  - 不修改 `src/conflua/infrastructure/tls.py` 对系统信任库与 `ignore_unexpected_eof` 参数的既有行为契约；
  - 不执行发版、打 tag 或 `git commit`（待用户另行授权）。

## Acceptance criteria / 验收标准

- **A01（流式断流检测与自动续传/回退）**：`download_archive_stream` 在遇到提前 EOF 或瞬态网络断开时能准确识别短读并自动携带 `Range: bytes=<offset>-` 续传（收到 `206` 且 `Content-Range` 合法时增量写入并保持 SHA-256 连续性）；服务端返回 `200` 忽略 `Range` 或返回 `416` 时自动清空并完整重下；超过最大重试次数后抛出 `IncompleteDownloadError`。
- **A02（错误归类与真实校验隔离）**：桌面端流式下载截断映射为 `download_interrupted`、瞬态网络异常映射为 `network_error`，不再误报 `verification_failed`；完整响应但内容大小与元数据不符、SHA-256 失配或 ZIP/NSIS 布局异常仍严格映射为 `verification_failed` 且清理 `.part` 文件。
- **A03（下载失败可观测性）**：`DesktopUpdateManager._run_download` 失败时在 `conflua.desktop.update` 记录单次 `WARNING` 日志（包含 `version`、`asset`、`error_code`、`reason`，不含敏感凭据），且完整响应大小失配消息包含实际与预期字节数。
- **A04（Web / Mobile Hub / Android 一致性）**：Web「关于」页与 Mobile Hub 正确展示 `download_interrupted` 中英文文案，且在已知目标版本（`latestVersion` 非空）时为 `download_interrupted`、`network_error`、`timeout` 提供「重试」下载动作；Android `AppUpdateManager` 将提前截断映射为 `download_interrupted`，完整响应大小不符仍映射为 `verification_failed`，并同步重建 `mobile/www/index.html`。
- **A05（质量门禁与零回归）**：Python（`ruff` / `mypy` / 单元全量）、Web（`typecheck` / `lint` / `format` / 单元全量）与 Android（`typecheck:hub` / `build:hub` / Gradle 单元测试）均通过，新增定向单测零警告。

## Workload and decomposition / 工作量与拆分

- 本次变更聚焦应用内升级的流式下载容错与错误归类，核心改动集中在更新器传输/状态层与三端少量 UI 文案，规模紧凑且共享统一 `download_interrupted` 错误码契约，采用单一计划由主责直接实施与验证，无需拆分多角色子任务文档。

## Questions and decisions / 未决问题与决定

- **是否需要重新发布 `v0.237.1`？** 决定：不需要。经核验 `v0.237.1` 全部 14 项资产哈希与结构完好，故障为下载端中途断流误报。
- **是否保持 `ignore_unexpected_eof=True`？** 决定：保留，避免兼容无 `close_notify` 的代理在完整传完末字节后误报 `SSLEOFError`；改为在 `download_archive_stream` 中基于 `Content-Length` / `expected_size` 做显式字节完整性判定与重试，从而同时兼顾代理兼容与截断识别。
- **是否支持 `Range` 断点续传？** 决定：支持并在不支持 `Range`（返回 `200`）或 `416` 时透明回退完整重下，降低代理高频断连场景下的重复下载失败率。
- **对已安装 `v0.228.0` 是否追溯有效？** 决定：明确向用户披露旧版二进制不具备追溯效力，当前机器从 `v0.228.0` 升级可通过「重试」或手动替换/本地重打解锁，本修复用于保障后续版本自升级稳定性。

## Risks and review / 风险与审查记录

- **剩余风险**：
  - 存量 `v0.228.0` 客户端在升级到包含本修复的版本前，若单次下载中途发生断流仍可能触发旧版误报，需用户点击「重试」或前往 GitHub Releases 手动下载。
  - 若代理/网络在 4 次尝试内均持续中断且不支持 `Range`，最终仍会以 `download_interrupted` 失败，需依赖前端「重试」或检查代理链路。
- **授权与审查来源**：Conflua 频道 `0SMEDE60R0BNJ`：`messageSeq: 1`（用户反馈升级报错）、`messageSeq: 3`（用户明确授权「直接在当前仓库启动修复」）、`messageSeq: 5`（用户要求补齐 `/conflua:flow` 文档）、`messageSeq: 6/8`（明确对存量 `v0.228.0` 与已发布 `v0.237.1` 的生效边界）、`messageSeq: 10/14/21`（同步纯 Tauri 变更并整理提交历史至基线 `a2ba5412`）。当前基线提交：`develop` 分支 `a2ba5412`（`feat(desktop): retire PyWebView for pure Tauri`）。
