# Verification / 验证：tauri-transition-and-macos-signing

最后修改时间: 2026-12-24 01:33:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **验收基线与范围**：`conflua-tauri` worktree，分支 `conflua/tauri`，起始基线 `2e7bdc0dbca5de197552f879ef3c23de56f7ec22`（未提交工作区，共 36 个修改文件 + 10 个新增文件，全部处于 `T01`–`T05` 及 `/flow` 文档授权边界内）。
- **最终验收结论**：**通过（首轮检出的 1 项 P0、1 项 P1 与 2 项 P2 缺陷已全部修复并通过第二轮定向复验，`A01`–`A06` 全量达标；保留环境受限待补验项）**。
- **子任务集成审查摘要**：
  - `T01`（`T2`，跨壳升级引擎）：修改限定于 `src/conflua/bootstrap/desktop/host/update/{release,archive,operations,manager,bridge}.py` 与 `tests/unit/bootstrap/desktop/host/test_update.py`；双平台两跳升级闭环、单向跨壳回退（Tauri 绝不回退 PyWebView）、`target_shell_edition` 校验与 NSIS 装后拉起兜底全部通过。
  - `T02`（`T3`，macOS 签名链与发布脚本）：修改限定于授权边界；`config.py` 白名单、`entitlements.plist`、`.gitignore`、`.env.example`、`version_calc.py`、`release.py`、`Makefile`、`desktop_restart.py`、无证书规范 `ad-hoc` 签名及首轮修复后的 `.p12` 临时钥匙串（`parse_macos_keychain_list` + `security list-keychains -d user -s` 注册与 `finally` 优先恢复）全部通过真实签发复验。
  - `T03`（`T4`，Tauri 外壳与前端补强）：修改限定于 `desktop/src/{main,messages,native_dialog,navigation,tray}.rs` 与 `web/src/services/shell/tauriUpdater.ts` 及单测；未修改 `Cargo.toml`/`Cargo.lock` 与 `desktop/capabilities/`；Rust 45 项与 Web `tauriUpdater.test.ts` 6 项测试全绿。
  - `T04`（`T5`，CI 与指南文档）：修改限定于 `.github/workflows/build-desktop.yml`、`docs/guide/`、`help/content/` 与 `README*.md`；YAML 解析通过、macOS Tauri 已入 Draft Release、Secrets 仅经 step `env:` 注入且带 `if: always()` 清理、首轮检出的 `build-desktop.yml:371` 动态导入缺陷与 `windows-desktop.md:17` 旧口径均已修复复验通过；文档相对链接零断链。
  - `mobile/` 隔离核对：`git diff --stat 2e7bdc0d -- mobile/` 与未跟踪文件检查均为空。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | ① `v0.228.0`（`2e7bdc0d`）归档规则对真实构建的 `dist/conflua-0.228.0-macos-arm64.zip` 校验通过，且在 `/releases/latest` 仅含纯 Tauri 资产时跳过并经 `/releases?per_page=10` 命中过渡版 PyWebView；② 过渡版 PyWebView 更新器消费真实构建的 `dist/conflua-0.228.0-macos-arm64-tauri.zip` + `.sha256`，完整跑通 check（`target_shell_edition="tauri"`）→ download + SHA-256 + Tauri 布局校验 → `ditto` 暂存 → 隔离假 `Conflua.app` 执行生成的 `.sh` 原地替换脚本（已验证备份、替换、清理、`~/.conflua` 数据保留、替换后 `codesign --verify --deep --strict` 与 `conflua-cli --version`）；③ Windows ZIP 跨壳解压、`.ps1` 替换脚本与 NSIS 桥接脚本（`/S` 退出码校验 + `$env:LOCALAPPDATA\Conflua\conflua.exe` 拉起兜底）通过隔离模拟与 28 项单测（实机 Windows 执行见受限项）。 |
| A02 | 通过（复验关闭 P0） | ① 无证书隔离 `HOME` 下 `make desktop-tauri-build` + `make desktop-tauri-smoke` 与 `make desktop-build` + `make desktop-smoke` 均通过，两版 `Conflua.app` 均通过 `codesign --verify --deep --strict --verbose=2` 且含 `Identifier=io.github.leoninew.conflua`（`Signature=adhoc`）；② 修复 `temporary_macos_keychain()` 后，使用隔离临时 OpenSSL 自签 `.p12` + `CONFLUA_MACOS_REQUIRE_SIGNED=1` 对完整 Tauri 与 PyWebView `Conflua.app` 执行未改动 `sign_macos_app_bundle` + `validate_package` 连续各 2 次，4 次均通过 `codesign --verify --deep --strict --verbose=2` 且 `codesign -dv --requirements -` 无 `Signature=adhoc`，4 次 DR 完全一致（`identifier "io.github.leoninew.conflua" and certificate leaf = H"34e6b901a1fd54ae16ce2a6e0db1d8272de011d8"`）；正常与异常路径下用户钥匙串搜索列表均精准恢复、临时钥匙串与目录零残留，stdout/stderr 零密码泄露；③ 隔离 `.env.prod` 含全部 6 个 `CONFLUA_MACOS_*` 键时 `load_settings()` 正常加载；缺证开启 `CONFLUA_MACOS_REQUIRE_SIGNED=1` Fail-Fast、`~/.conflua/data/` 回退及错密脱敏均通过。 |
| A03 | 通过（复验关闭 P1） | `scripts/desktop_build.py --check-version` 输出 `0.228.0`；`make version` 干跑输出 `0.234.6` / `234006`；隔离 git 副本实跑 `version_calc.py --version 0.229.0 --no-dry-run` 确认原子更新 `__version__`、插件清单、Android Gradle 与 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`（`Cargo.lock` 仅更新 `conflua-desktop` 1 处）；`scripts/release.py` 涵盖 14 项基础资产；`.github/workflows/build-desktop.yml` YAML 解析通过、`release` job `needs: [build, build-windows-tauri, build-macos-tauri]`，且第 371 行补齐 `sys.modules[spec.name] = mod` 后 Python 3.12 动态导入 `scripts/desktop_build.py` 验证通过。 |
| A04 | 通过（GUI 实操作待人工抽检） | 静态审查与单测确认：`desktop/src/native_dialog.rs` 通过参数化 `/usr/bin/osascript`（`on run argv` + `--`，无字符串拼接）实现 macOS 错误框与确认框，且通过 `/usr/bin/osacompile -o /dev/null` 编译测试；`desktop/src/messages.rs`、`tray.rs`、`main.rs` 实现 `Locale::detect_system()` 与 macOS 顶部菜单中英本地化同步；`desktop/src/navigation.rs` 与 `main.rs` 接入 `.on_new_window(...)` 仅放行外部 `http/https` 交由系统浏览器并拦截同源与非 `http/https` 协议；`web/src/services/shell/tauriUpdater.ts` `openTauriUpdateDownload()` 具备 `releaseTag` 与 `/releases` 兜底；Rust 45 项与 Web `tauriUpdater.test.ts` 6 项单测全绿。 |
| A05 | 通过 | 全仓 `make check`（Python `mypy`/`ruff` + Web `typecheck`/`lint`/`format` + Rust `cargo fmt --check`/`cargo clippy --all-targets -- -D warnings`）、`make test`（Python 1697 passed / 2 skipped 零警告、Web 183 files / 1181 passed、Rust 45 passed）、二轮受影响检查（`ruff check`/`ruff format --check`/`mypy` 与 `pytest tests/unit/packaging/test_desktop_build.py` 86 passed）、`git diff --check`、`plutil -lint packaging/macos/entitlements.plist` 全绿；`make -n desktop-restart edition=tauri`（含 `detach=1 fast=1 skip_web=1 delay=3`）展开正确且 `scripts/desktop_restart.py` 透传并脱敏打印 `CONFLUA_MACOS_*`。 |
| A06 | 通过（复验关闭 2 项 P2） | `docs/guide/macos-signing-release.md` 内容完整且 OpenSSL `-legacy` 导出命令实测可用；`.gitignore` 已屏蔽 `*.p12` / `*.pfx`；全仓工作树零 `.p12`/`.pfx`/私钥/密码泄露，10 份指南/帮助/README 相对链接零断链；首轮检出的 `T01`–`T04` 4 处本机绝对路径已全部替换为 `conflua-tauri` worktree（全仓文档与代码扫描零个人路径泄露（仅单测含虚构 `example` 钥匙串占位路径）），`docs/guide/windows-desktop.md:17` 已对齐 `macos-desktop.md:17` 补齐 PyWebView→Tauri 跨壳升级描述。 |
| A07 | 通过（远端 CI 与正式发布闭环） | ① 规范提交并推送 `github/conflua/tauri`（`60782880`、`dfc811ef`、`592ad93c`），首轮 PR #3 CI 检出的 Windows `clippy`/`mypy` 与 Intel macOS 定时单测抖动均以 `27c98511` 修复并通过全部 6 平台（`Build desktop` Run `51372616020`、`Help Pages` Run `51372616074`，macOS 四路均通过 Secrets `.p12` 强制签名与冒烟）；② 快进合回 `develop`（PR #3 `MERGED`），更新 `RELEASE.md`/`RELEASE.en.md` 并经 `scripts/release.py github draft --no-dry-run` 刷新 9 份版本清单至 `v0.237.1`（`db301889`）推 GitHub；③ `v0.237.1` 正式流水线全绿（`Build Android` Run `51382718019`、`Build desktop` Run `51382718042`、`Help Pages` Run `51382717617`）；④ 14/14 资产齐备且双语 Notes 为 1755 字符，经 `scripts/release.py github release --no-dry-run` 转正上线：`https://github.com/leoninew/conflua/releases/tag/v0.237.1`（`/releases/latest` 已验证 `draft: false`）。 |

## Defects closure / 缺陷修复与复验闭环

| 级别 | 关联验收 | 位置 | 首轮问题与复验关闭证据 |
| --- | --- | --- | --- |
| **P0** | `A02` | `scripts/desktop_build.py:535-665`（`parse_macos_keychain_list` + `temporary_macos_keychain`） | **已修复并复验通过**：已补齐 `Path(tmp_dir).resolve()`、`security list-keychains -d user` 读取、`security list-keychains -d user -s <tmp> <orig...>` 注册与 `finally` 优先恢复原搜索列表再删钥匙串，并在 `tests/unit/packaging/test_desktop_build.py` 新增单测（86 passed）。二轮未改动代码实测真实临时 OpenSSL `.p12` + `CONFLUA_MACOS_REQUIRE_SIGNED=1`：异常路径钥匙串恢复通过；Tauri 与 PyWebView 完整 `Conflua.app` 各连续 2 次签名 + `validate_package` 全通过，4 次 DR 锚定完全一致且用户钥匙串搜索列表与临时目录零残留。 |
| **P1** | `A03` | `.github/workflows/build-desktop.yml:366-374` | **已修复并复验通过**：已在第 371 行 `spec.loader.exec_module(mod)` 前补齐 `sys.modules[spec.name] = mod`，YAML 语法解析与 Python 3.12 动态导入复测均退出码 0。 |
| **P2** | `A06` | `docs/task/20261223-tauri-transition-and-macos-signing/T01`–`T04` | **已修复并复验通过**：4 处本机绝对路径均已替换为 `conflua-tauri` worktree，全仓新增/修改文档与代码扫描零个人路径泄露。 |
| **P2** | `A06` | `docs/guide/windows-desktop.md:17` | **已修复并复验通过**：PyWebView 并行对比表“应用内更新”栏已同步更新为优先匹配 `windows-x64.zip`、目标纯 Tauri Release 缺失时自动跨壳匹配 `windows-x64-tauri-setup.exe`（回退 `windows-x64-tauri.zip`）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 授权范围与 `mobile/` 隔离审计 + 二轮全仓泄露/链接扫描 | 通过：全部改动在授权范围内，`mobile/` 零改动，零 `.p12`/`.pfx`/私钥/密码泄露，文档零个人路径、10 份指南/帮助/README 相对链接零断链（仅单测含虚构 `example` 钥匙串占位路径） |
| 首轮全仓 `make check` | 通过（`mypy src tests` 534 files、`mypy migrations` 10 files、`mypy scripts` 6 files、`ruff check .`、`ruff format --check .` 1321 files、`web` `vue-tsc`/`eslint`/`prettier`、`desktop` `cargo fmt --check`/`cargo clippy --all-targets -- -D warnings` 全绿） |
| 首轮全仓 `make test` | 通过（Python `pytest` 1697 passed / 2 skipped 零警告；Web `vitest` 183 files / 1181 passed；Rust `cargo test --locked` 45 passed） |
| 二轮受影响检查：`ruff check`、`ruff format --check`、`mypy`、`pytest tests/unit/packaging/test_desktop_build.py`、`git diff --check` | 全部通过（`ruff` 0 issues、`2 files already formatted`、`mypy` `Success: no issues found in 2 source files`、`86 passed in 3.12s`、`git diff --check` 退出码 0） |
| `plutil -lint packaging/macos/entitlements.plist` | 通过（`OK`） |
| 二轮 YAML 解析 + `.github/workflows/build-desktop.yml:366-374` Python 3.12 动态导入 | 通过（4 jobs，`release.needs` 含 `build-macos-tauri`，动态导入 `validate_updater_manifest` 成功） |
| 隔离 `HOME` 下无证书 `make desktop-tauri-build` + `make desktop-tauri-smoke` | 通过（产出 `dist/conflua-0.228.0-macos-arm64-tauri.zip` 42M + `.sha256`；CLI/MCP/sidecar 冒烟通过；`codesign --verify --deep --strict --verbose=2` 通过；`Identifier=io.github.leoninew.conflua`、`Signature=adhoc`） |
| 隔离 `HOME` 下无证书 `make desktop-build` + `make desktop-smoke` | 通过（产出 `dist/conflua-0.228.0-macos-arm64.zip` 37M；CLI/MCP 冒烟通过；`codesign --verify --deep --strict --verbose=2` 通过；`Identifier=io.github.leoninew.conflua`、`Signature=adhoc`） |
| 二轮隔离临时 OpenSSL 自签 `.p12`（`CONFLUA_MACOS_REQUIRE_SIGNED=1`）双版实测 | 通过：未改动 `scripts/desktop_build.py` 对 Tauri 与 PyWebView 完整 `Conflua.app` 各执行 2 次 `sign_macos_app_bundle` + `validate_package` 全部通过；4 次 `codesign --verify --deep --strict --verbose=2` 通过、`codesign -dv --requirements -` 无 `Signature=adhoc` 且 DR 完全一致（`identifier "io.github.leoninew.conflua" and certificate leaf = H"34e6b901a1fd54ae16ce2a6e0db1d8272de011d8"`）；正常与异常路径下 `security list-keychains` / `-d user` 前后完全一致、临时目录零残留、stdout/stderr 零密码泄露（临时证书与目录已销毁） |
| 隔离 `.env.prod` 含全部 6 个 `CONFLUA_MACOS_*` 键下 `load_settings()` | 通过（`prod`, port `9081`） |
| 隔离临时目录两跳升级闭环（`v0.228.0` → 过渡版 PyWebView → 模拟纯 Tauri） | 通过：macOS 消费真实 `dist/*.zip` + `.sha256` 完成 Hop 1 规则校验与 Hop 2 下载、校验、解压暂存及隔离 `.sh` 原地替换（为避免拉起真实 GUI 污染宿主 `~/.conflua`，执行套壳中仅将 `/usr/bin/open -n` 替换为可执行文件存在性断言，同时对未修改脚本做了 `/bin/sh -n` 语法校验），替换后 `codesign --verify --deep --strict` 与 `conflua-cli --version` 均通过；Windows 路径通过模拟 ZIP/NSIS 校验、脚本生成审计及单测验证 |
| `scripts/desktop_build.py --check-version`、`make version`、隔离 `version_calc.py --no-dry-run`、`make -n desktop-restart edition=tauri` | 全部通过（`--check-version` 输出 `0.228.0`；`make version` 干跑输出 `0.234.6` / `234006`；隔离副本应用 `0.229.0` 完整同步含 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`；`desktop-restart` 命令展开正确） |

## Risks and conclusion / 风险与结论

- **验收结论**：本轮交付在本地 macOS arm64 环境内可核验的 `A01`–`A06` 全部通过，允许进入提交、PR CI 与发版阶段。
- **环境受限待补验项（推送/发版前需关注）**：
  - **Windows 实机验证**：Windows x64 PyWebView / Tauri 打包、PowerShell 实机执行 `apply-update-*.ps1` 与 `bridge-install-*.ps1`（含 NSIS `/S` 静默安装与 `$env:LOCALAPPDATA\Conflua\conflua.exe` 自动拉起）及 `portable-migration.json` 实机体验；
  - **远端 GitHub Actions 6 平台 CI**：推送分支/触发 `Build desktop` 工作流验证 `windows-latest`、`macos-15-intel`（含静态 OpenSSL）、`macos-15` 在 Secrets 缺失（`ad-hoc` 回退）与配置 Secrets（`.p12` 强制签名 + `if: always()` 清理）及 Draft Release 12 项桌面产物汇总上传；
  - **macOS 真实 GUI 人工抽检**：启动真实 Tauri `Conflua.app` 验证退出原生 `osascript` 确认框（确定/取消）、运行期中英文切换时 macOS 顶部菜单实时刷新、点击 `target="_blank"` 外链拉起系统默认浏览器，以及导入 `.cer` 信任后覆盖升级 `Conflua.app` 的 TCC 权限延续。
- **收口声明**：验收全程未修改任何实现或测试代码，未执行 `git commit`/`git push`，所有临时证书、临时钥匙串与隔离目录已彻底清理且未触碰本机 `~/.conflua` 与 `/Applications`。
