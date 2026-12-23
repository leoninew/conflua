# Plan / 计划：tauri-transition-and-macos-signing

最后修改时间: 2026-12-23 23:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261223-tauri-transition-and-macos-signing.md](../intent/20261223-tauri-transition-and-macos-signing.md)（`Accepted`，对应验收 `A01`–`A07`）。
- 关联基线：分支 `conflua/tauri`（提交 `2e7bdc0d`，工作目录为独立 worktree），整合替代早先 PyWebView 专属草案 `20261223-macos-persistent-codesigning`。

## Technical decisions / 技术设计与决策

### 1. PyWebView → Tauri 双平台跨壳升级（`T01`）

- **资产匹配顺序（`src/conflua/bootstrap/desktop/host/update/release.py`）**：
  - 在 `ReleaseAssetCandidate` 新增 `target_shell_edition: ShellEdition`（默认与匹配到的资产轨道一致）。
  - `shell_edition == "tauri"`：保持现有行为（Windows 优先 `-tauri-setup.exe`、回退 `-tauri.zip`；macOS 匹配 `-tauri.zip`），`target_shell_edition="tauri"`。
  - `shell_edition == "pywebview"`：先尝试匹配 `conflua-<ver>-<suffix>.zip`（`target_shell_edition="pywebview"`）；若该 Release **不含 PyWebView 资产**（即后续纯 Tauri Release），自动回退匹配 Tauri 资产：
    - Windows：`conflua-<ver>-windows-x64-tauri-setup.exe`（`asset_kind="nsis"`, `target_shell_edition="tauri"`）→ `conflua-<ver>-windows-x64-tauri.zip`（`asset_kind="zip"`, `target_shell_edition="tauri"`）；
    - macOS：`conflua-<ver>-macos-<arch>-tauri.zip`（`asset_kind="zip"`, `target_shell_edition="tauri"`）。
- **归档校验与解压（`archive.py`、`operations.py`、`manager.py`）**：
  - 下载、缓存探查与安装阶段一律按 `candidate.target_shell_edition` 调用 `validate_desktop_archive` 与 `extract_desktop_archive`，保留同轨道布局防混装校验的同时，允许 PyWebView 客户端合法校验并原地替换为 Tauri 包（Windows `conflua/{conflua.exe,conflua-cli.exe,_internal/}`；macOS `Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/{conflua-cli,_internal/}}`）。
- **Windows NSIS 桥接脚本收尾补强（`bridge.py`）**：
  - 在 `build_windows_nsis_bridge_script()` 中，`/S` 静默安装退出码为 `0` 后检测常见 per-user 安装位置（`$env:LOCALAPPDATA\Conflua\conflua.exe`）并在进程未自动拉起时显式启动新安装的 `conflua.exe` 并写入 `updater.log`。

### 2. macOS `.p12` 临时钥匙串与规范 `ad-hoc` 签名契约（`T02` + `T04`）

- **环境变量与 `.env.<profile>` 契约（对齐 Android `scripts/android_run.py`）**：

| 变量名 | 说明与默认值 |
| --- | --- |
| `CONFLUA_MACOS_SIGNING_P12_PATH` | `.p12` 路径；未显式设置或相对路径不在仓库内时，按 `data/conflua-macos-codesign.p12` → `~/.conflua/data/conflua-macos-codesign.p12` 顺序自动解析 |
| `CONFLUA_MACOS_SIGNING_P12_PASSWORD` | `.p12` 导入口令（与 `.p12` 路径配对使用；日志与异常信息中严禁回显） |
| `CONFLUA_MACOS_CODESIGN_IDENTITY` | 签名身份（推荐 40 位 SHA-1 指纹或唯一证书 CN）。提供 `.p12` 且包内仅有一张代码签名证书时可自动提取 SHA-1；未提供 `.p12` 时回退从本机钥匙串按该身份签名 |
| `CONFLUA_MACOS_REQUIRE_SIGNED` | `1`/`true`/`yes` 时启用严格门禁，缺证/导入失败/最终产物非证书锚定签名立即 Fail-Fast |
| `CONFLUA_MACOS_HARDENED_RUNTIME` | 未显式设置时：身份以 `Developer ID Application:` 开头自动开启，自签证书默认关闭 |
| `CONFLUA_MACOS_ENTITLEMENTS_FILE` | 开启 Hardened Runtime 时默认使用仓库内置 `packaging/macos/entitlements.plist` |

- **运行期配置兼容（`src/conflua/bootstrap/config.py`）**：
  - 将上述 6 个 `CONFLUA_MACOS_*` 键加入 `_CLIENT_ENVIRONMENT_VARIABLES`，与 `CONFLUA_ANDROID_*` 一致，防止写入 `.env.prod` 后触发 Pydantic `extra="forbid"` 启动失败。
  - 在 `.gitignore` 追加 `*.p12` 与 `*.pfx`，在 `.env.example` 追加 macOS 签名注释示例。
- **一次性临时钥匙串与由内而外签名（`scripts/desktop_build.py`）**：
  - 当解析到 `.p12` 文件时：在 `tempfile.TemporaryDirectory` 内创建随机口令临时钥匙串 `conflua-signing.keychain-db` → 解锁并 `security import <p12> -P <pw> -T /usr/bin/codesign -T /usr/bin/security` → 执行 `security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k <tmp_pw> <tmp_keychain>` → 使用 `security find-identity -p codesigning <tmp_keychain>`（**不带 `-v`**，避免自签证书触发 `CSSMERR_TP_NOT_TRUSTED`）核实/解析唯一身份 → 所有 `codesign` 调用显式传 `--keychain <tmp_keychain>` → `finally` 卸载并删除临时钥匙串。
  - **由内而外签名顺序**（不依赖已废弃的 `codesign --deep` 执行签名）：
    1. 扫描并签名 bundle 内所有嵌套 Mach-O 动态库/扩展/可执行文件（Tauri：`Contents/Resources/backend/_internal/` + `Contents/Resources/backend/conflua-cli`；PyWebView：`Contents/Frameworks/`）；
    2. 签名主程序 `Contents/MacOS/conflua`；
    3. 签名外层 `Conflua.app`（显式 `--identifier io.github.leoninew.conflua`）。
  - 自签证书使用 `--force --timestamp=none`；`Developer ID Application:` 或显式开启 Hardened Runtime 时使用 `--force --options runtime --timestamp --entitlements <plist>`；无证书且非严格模式时统一执行 `--force --sign - --identifier io.github.leoninew.conflua` 规范 `ad-hoc` 签名。
  - **后置校验（`validate_package`）**：始终执行 `codesign --verify --deep --strict --verbose=2 <Conflua.app>`；若为固定证书模式，额外解析 `codesign -dv --requirements - <Conflua.app>`，断言非 `Signature=adhoc`、包含 `identifier "io.github.leoninew.conflua"` 与 `certificate` 锚定，拒绝纯 `cdhash`。

### 3. 版本同步、发布门禁与工程统一（`T02` + `T04`）

- **`scripts/version_calc.py`**：新增 `desktop/tauri.conf.json`、`desktop/Cargo.toml`（仅 `[package]` 段 `version = "..."`）与 `desktop/Cargo.lock`（仅 `name = "conflua-desktop"` 包段 `version = "..."`）原子更新与失败回滚。
- **`scripts/desktop_build.py`**：`project_version()` 增加校验 `desktop/tauri.conf.json` 与 `desktop/Cargo.toml` 版本同 `__version__` 一致。
- **`scripts/release.py`**：`VERSION_BUMP_FILES` 加入 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`；`expected_release_asset_names()` 纳入 `conflua-<ver>-windows-x64-tauri.zip`、`conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 及各自 `.sha256`（并保留 PyWebView 过渡期 3 平台与 Android APK）。
- **`Makefile` & `scripts/desktop_restart.py`**：
  - `make check` 新增 `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings`；`make test` 新增 `cd desktop && cargo test --locked`；更新 `make help` 中 `desktop-tauri-build` 描述覆盖 Windows 与 macOS。
  - `scripts/desktop_restart.py` 增加 `--edition {pywebview,tauri}`（与 `Makefile` `desktop-restart` / `desktop-tauri-restart` 或 `edition=` 参数），支持 `dist/tauri/{conflua,Conflua.app}` 进程识别（含 `conflua-cli`）与重建重启，透传 `.env.prod`/终端的 `CONFLUA_MACOS_*` 并打印当前签名模式。
- **`.github/workflows/build-desktop.yml`**：
  - `build`（macOS 矩阵）与 `build-macos-tauri` 增加统一可选签名步骤：检测 `MACOS_SIGNING_CERT_P12_BASE64` 与 `MACOS_SIGNING_CERT_PASSWORD`（及可选 `MACOS_CODESIGN_IDENTITY`），齐全时解码到 `$RUNNER_TEMP/conflua-macos-codesign.p12` 并设置 `CONFLUA_MACOS_SIGNING_P12_PATH` / `CONFLUA_MACOS_SIGNING_P12_PASSWORD` / `CONFLUA_MACOS_CODESIGN_IDENTITY` / `CONFLUA_MACOS_REQUIRE_SIGNED=1`，复用 `scripts/desktop_build.py` 临时钥匙串签名逻辑，并配 `if: always()` 清理 `$RUNNER_TEMP` 文件；缺失时打印摘要并平滑回退 `ad-hoc`。
  - `build-macos-tauri` 在 `env.RELEASE_TAG != ''` 时额外上传供 `release` job 消费的 `conflua-<ver>-macos-<arch>-tauri` artifact；`release` job 改为 `needs: [build, build-windows-tauri, build-macos-tauri]`，将 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256` 一并上传至 Draft Release。

### 4. Tauri 外壳与前端小修小补（`T03`）

- **`desktop/src/native_dialog.rs`**：非 Windows（macOS）平台不再空桩：使用 `rfd`（已在 `Cargo.lock` 存在，或经 `osascript`/AppKit 原生 `NSAlert`；需核对主线程要求并在无 GUI 单元测试中保持可测性）实现真实错误框与确认框，确保 Finder 启动失败有明确提示且 `CloseDecision::AskNative` 可正常确认退出。
- **`desktop/src/main.rs`、`messages.rs`、`tray.rs`**：
  - `ready` 前错误弹窗自动检测系统语言（`LANG`/`LC_ALL`/macOS AppleLocale 优先，不再硬编码 `Locale::ZhCn`）；
  - macOS 顶部应用菜单（`File`/`Edit`/`View`/`Window`/`Help` 及对应菜单项）支持中英本地化并与 `shell_sync_language` 同步；
  - `WebviewWindowBuilder` 增加 `.on_new_window(...)`，复用 `NavigationPolicy::evaluate`：同源拒绝新窗或在主窗处理，外部 `http/https` 交由 `opener().open_url(...)` 拉起系统默认浏览器，其余协议（`javascript:`、`file:` 等）一律拦截返回 `NewWindowResponse::Deny`。
- **`web/src/services/shell/tauriUpdater.ts`**：`openTauriUpdateDownload()` 在 `currentSnapshot.releaseUrl` 为空时，按 `currentSnapshot.releaseTag` 回退构造 `https://github.com/leoninew/conflua/releases/tag/<tag>`（无 tag 时回退 `/releases`），与 `appUpdate.ts` 保持一致。

### 5. 回退策略

- 跨壳升级仅在“新 Release 缺失 PyWebView 资产且存在 Tauri 资产”时触发，过渡版发布同时保留 PyWebView 与 Tauri 资产，异常时可撤下纯 Tauri Release 或重新补传 PyWebView 资产即刻止血。
- macOS 签名由环境变量 / `data/*.p12` 显式激活，未配置时保持 `ad-hoc` 零侵入；CI Secrets 缺失自动降级不阻塞主干构建。

## Implementation steps / 实施步骤

1. **并行实施第一波（`T01`、`T02`、`T03`）**：三组文件边界完全隔离，分别交付跨壳升级引擎、macOS `.p12`/ad-hoc 签名与版本/发布脚本、Tauri 外壳弹窗与外链修复，各自跑通对应单测与门禁。
2. **实施第二波（`T04`，依赖 `T02`）**：基于 `T02` 锁定的环境变量契约，接入 `build-desktop.yml` macOS Tauri Release 与可选 CI 签名，编写 `docs/guide/macos-signing-release.md` 并同步更新相关桌面指南、帮助文档与 README。
3. **独立验收收口（`T05`，依赖 `T01`–`T04`）**：运行全仓三端质量门禁，在隔离环境实测双平台两跳升级与 macOS `.p12`/ad-hoc 签名校验，完成 `docs/verification/20261223-tauri-transition-and-macos-signing.md`。
4. **提交、CI 全平台核验、打版与 Release 转正（`T06`，依赖 `T05`）**：按 `/commit` 规范提交并推送 GitHub，持续跟踪 `Build desktop` 6 平台 CI 直至全绿（遇错修复重推）；随后按 `scripts/version_calc.py` 与 `scripts/release.py` 刷新版本、补充 `RELEASE.md`/`RELEASE.en.md`、打 `vX.Y.Z` tag 并推送，待桌面与 Android 流水线全绿且资产齐备后将 GitHub Draft Release 转正。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：`rev-2`，工作目录 `conflua-tauri` worktree（基线 `2e7bdc0d`），授权依据为频道 `0SM9J77GR0F3T` 消息 `seq: 9`、`seq: 11`、`seq: 22`（父频道任务 `T1` / `0SM9WY8980DKM`）。当前状态为 `Accepted`，`rev-2` 追加 `T06`（`T7`）承接规范提交、远端 CI 全平台构建核验、打版与 GitHub Release 转正。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SM9WZFT40C2S`） | [T01-cross-edition-updater.md](../task/20261223-tauri-transition-and-macos-signing/T01-cross-edition-updater.md) | 无 | PyWebView→Tauri 跨壳升级（release/archive/operations/manager/bridge）与单测；验收 `A01` |
| T02 | `T3`（`0SM9WZJQM0EB9`） | [T02-macos-signing-and-release-scripts.md](../task/20261223-tauri-transition-and-macos-signing/T02-macos-signing-and-release-scripts.md) | 无 | macOS `.p12`/ad-hoc 签名链、版本同步、Release 资产门禁、`config.py` 白名单、`Makefile` 与 `desktop_restart.py`；验收 `A02`、`A03`、`A05` |
| T03 | `T4`（`0SM9WZNJM0FT7`） | [T03-tauri-shell-polish.md](../task/20261223-tauri-transition-and-macos-signing/T03-tauri-shell-polish.md) | 无 | macOS 原生弹窗与菜单本地化、`on_new_window` 外链、`tauriUpdater.ts` 下载页兜底与单测；验收 `A04` |
| T04 | `T5`（`0SM9X0QTW0EXT`） | [T04-ci-release-and-signing-guides.md](../task/20261223-tauri-transition-and-macos-signing/T04-ci-release-and-signing-guides.md) | `T02` | `build-desktop.yml` macOS Tauri Release + CI 签名、`docs/guide/macos-signing-release.md` 及指南/帮助/README 更新；验收 `A02`、`A03`、`A06` |
| T05 | `T6`（`0SM9X1Q8M0EJD`） | [T05-transition-acceptance.md](../task/20261223-tauri-transition-and-macos-signing/T05-transition-acceptance.md) | `T01`、`T02`、`T03`、`T04` | 全仓三端门禁、两跳升级模拟与 macOS 签名实测、`docs/verification/20261223-tauri-transition-and-macos-signing.md`；验收 `A01`–`A06` |
| T06 | `T7`（`0SMA1ZR1G0EDW`） | [T06-ci-release-publish.md](../task/20261223-tauri-transition-and-macos-signing/T06-ci-release-publish.md) | `T05` | `/commit` 规范提交推送、远端 6 平台 CI 修复至全绿、`version_calc.py` 刷新版本与 tag 发布、Draft Release 转正；验收 `A07` |

- 集成顺序与责任：`T01`（`host/update/*`）、`T02`（`config.py`、`packaging/`、`scripts/`、`Makefile`、`.gitignore`、`.env.example`）、`T03`（`desktop/src/*`、`web/src/services/shell/tauriUpdater.ts`）可写文件边界零交集，第一波并行开发；`T02` 锁定环境变量与脚本接口后立即启动 `T04`（`.github/workflows/`、`docs/guide/`、`help/`、`README*.md`）；全部合流后由 `T05` 只验不改业务代码，检出缺陷退回对应责任任务修复复验。

## Checks and review / 检查与审查记录

- **全量门禁入口**：
  - `make check`（含 Python `mypy`/`ruff`、Web `typecheck`/`lint`/`format`、Rust `cargo fmt --check` / `cargo clippy --all-targets -- -D warnings`）
  - `make test`（含 `pytest tests/unit scripts/test_agent.py`、Web `vitest`、Rust `cargo test --locked`）
  - `git diff --check` 与静态泄露扫描（确认零个人路径、零 `.p12`/口令入库）
- **专项实测入口**：
  - macOS 原生构建与签名：`make desktop-tauri-build`、`make desktop-tauri-smoke`、`make desktop-build`、`make desktop-smoke`，并执行 `codesign --verify --deep --strict --verbose=2` 与 `codesign -dv --requirements -` 核对；
  - 隔离模拟两跳升级：构造 `v0.228.0` → 过渡版 PyWebView → 模拟纯 Tauri Release（Windows 与 macOS 归档与脚本路径），核对切换后目录/bundle 完整且数据保留；
  - GitHub Actions 远端 `Build desktop` 工作流 6 平台构建与 YAML 语法校验。
- **审查结论**：`rev-1` 已于 2026-12-23 22:46 获用户在频道 `0SM9J77GR0F3T` 消息 `seq: 11` 授权转为 `Accepted` 并派发实施。
