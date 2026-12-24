# Verification / 验证：pure-tauri-release

最后修改时间: 2026-12-24 09:09:45

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **验收基线与范围**：主工作区仓库根目录，分支 `develop`，起始基线 `a49d3cf0`（过渡版 `v0.237.1`）。当前未提交工作区含 94 处已跟踪变更（`16 D / 76 M / 2 R100`，`+1537 / -7698`）及本轮 `/flow` 文档目录（`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`、`docs/task/20261224-pure-tauri-release/`、`docs/verification/20261224-pure-tauri-release.md`）。验收全程严格限定可写范围为验证文档与 `T05` 任务文档，未修改任何实现/测试/配置代码，未执行 `git commit` / `git push`。
- **最终验收结论**：**通过（零 P0 / 零 P1；首轮检出的 2 项 P2 文档项已全部修复并通过定向复验，`A01`–`A06` 全量达标；保留环境受限待补验项）**。
- **子任务交付与集成审查摘要**：
  - **主责前置与首轮/二轮补修**：`desktop/tauri.conf.json` 已写入有效 minisign `plugins.updater.pubkey`（`key_id=75550CB3E0FBE1F2`）；GitHub Secrets 已配置 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；首轮补修 `docs/guide/tsid-primary-keys.md` 与 `docs/guide/design-system.html` 残留 `pywebview` 文案；二轮已关闭首轮检出的 2 项 P2（脱敏 5 处 `/flow` 文档本机绝对路径，并更新 `migrations/README.md:10` 为纯 Tauri 2 CLI 路径）。
  - **`T01`（`T2`，后端与依赖清零）**：已删除 `src/conflua/bootstrap/desktop/pywebview/**`、`src/conflua/desktop.py`、`tests/unit/bootstrap/desktop/pywebview/**`、`tests/unit/packaging/test_desktop_entrypoint.py`；`pyproject.toml` 移除 `desktop = ["pywebview==6.2.1"]` 并同步 `uv.lock`（零 `pywebview`/`pythonnet`/`clr-loader`/`pyobjc` 依赖）；`host/` 与 `remote_access.py` 清除 `attach_window` 等遗留适配；`host/update/` 精简为纯 macOS Tauri `Conflua.app` 原地替换并完整保留 Windows `portable-migration.json` 读取与消除接口；`test_layering.py` 补齐 `pythonnet` 禁止导入防回归断言。
  - **`T02`（`T3`，前端清零与单测迁移）**：已删除 `web/src/services/shell/pywebviewAdapter.ts`；`web/index.html:23` 切换为 `Boolean(window.__confluaDesktopShell)`；`shellKind.ts`、`desktopBridge.ts`、`desktopEvents.ts`、`desktopExit.ts`、`desktopPathPicker.ts`、`desktopUpdate.ts` 清除所有 `PyWebView*` 类型、助手与分支；18 份 `web/tests/` 单测全部迁至 Tauri shell 契约，`web/` 下零 `pywebview` 残留。
  - **`T03`（`T4`，构建、脚本与 CI 收敛）**：已删除 `packaging/pywebview/`；`packaging/tauri/backend.spec` 移除已删子包排除并保留防回归黑名单；`Makefile` 将 `desktop-{dev,build,bundle,smoke,restart}` 收回给 Tauri 且移除 `desktop-tauri-*` 与 `edition`；`scripts/desktop_build.py` 与 `desktop_restart.py` 收敛为 `dist/conflua` / `dist/Conflua.app` 并保留 `-tauri` Release 产物名与 `.sha256`；`scripts/release.py` 收敛为 11 项全必填资产；`.github/workflows/build-desktop.yml` 移除 PyWebView `build` job，将全量 `make check`/`make test` 迁入 3 平台 Tauri job，保留 macOS `.p12` 签名 + `if: always()` 清理与 Windows 发布态缺 Secret Fail-Fast；`.gitlab-ci.yml` 对齐纯 Tauri NSIS 打包与 5 项产物。
  - **`T04`（`T5`，文档收敛与草案归档）**：13 份指南/中英帮助/README 均已收敛为纯 Tauri 正式版口径（含 11 项资产与 `v0.228.0`/`v0.237.1` 跨壳升级说明）；`docs/{intent,plan}/20261223-macos-persistent-codesigning.md` 已按原样 `R100` 归档至 `docs/archives/`；47 条相对/内部链接零断链，`help` 站点构建通过。
  - **`mobile/` 隔离核对**：`git diff HEAD -- mobile/` 与 `git status --short -- mobile/` 均为空（零改动）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过（复验关闭 P2-2） | 8 处待删 PyWebView 目录/文件均已移除；`pyproject.toml` 与 `uv.lock` 对 `pywebview`/`pythonnet`/`clr-loader`/`pyobjc`/`bottle`/`proxy-tools` 零命中；全仓（排除 `docs/{archives,intent,plan,task,verification,design}` 与 `RELEASE*.md`）扫描 `pyi_rth_shared_pyz`、`desktop-tauri`、`dist/tauri`、`src/conflua/desktop.py`（仅余 logger 名 `conflua.desktop*`）均零残留，`edition=tauri`/`--edition` 仅余负向单测 `test_desktop_restart.py:185`，`pythonnet`/`pywebview` 仅余防回归黑名单、负向单测及文档退役/升级说明；首轮检出的 `migrations/README.md:10` 旧路径已更新为纯 Tauri 路径并复验通过。 |
| A02 | 通过（复验关闭 P2-1） | `desktop/tauri.conf.json` 的 `plugins.updater.pubkey` 经 Base64 解码校验为合法 2 行 minisign 公钥（`untrusted comment: minisign public key: 75550CB3E0FBE1F2`，42 字节 = `b"Ed"` + 与注释一致的 8 字节 key ID + 32 字节 Ed25519 公钥）；`gh secret list --repo leoninew/conflua` 确认已配置 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；工作树零 `.p12`/`.pfx`/`.key`/`.pem`/私钥头/口令泄露；二轮复核本轮 8 份 `/flow` 文档与全部 94 个已跟踪改动文件零真实个人绝对路径（仅单测含虚构 `example`/`demo` 占位路径）。 |
| A03 | 通过 | `scripts/release.py` `expected_release_asset_names()` 返回精确 11 项必填资产，与 `.github/workflows/build-desktop.yml` `release_files`（9 项桌面资产：Windows NSIS 5 项 + macOS `amd64`/`arm64` 4 项，无 PyWebView 与 Windows 便携 ZIP）+ Android 2 项完全一致；加载基线 `a49d3cf0`（`v0.237.1`）的 `extract_desktop_release_candidate` 对模拟 `v0.238.0` 11 项纯 Tauri Release 实测全部 6 路组合（`pywebview`/`tauri` × Windows x64 + macOS `amd64`/`arm64`）6/6 精准命中 Windows `-tauri-setup.exe`（`asset_kind="nsis"`、`target_shell_edition="tauri"` + `.sha256`）与 macOS `-tauri.zip`（`asset_kind="zip"`、`target_shell_edition="tauri"` + `.sha256`）；当前纯 Tauri `release.py` 精准命中 macOS `amd64`/`arm64` 且 `detect_desktop_target(win32/linux)` 返回 `None`；macOS 原地替换与 Windows `portable-migration.json` 读取/消除单测 78 passed。 |
| A04 | 通过（Windows NSIS 与远端 CI 待补验） | `.github/workflows/build-desktop.yml` YAML 解析与结构校验通过（仅 3 jobs：`build-windows-tauri`、`build-macos-tauri` [`macos-15-intel`/`amd64` + `macos-15`/`arm64`]、`release`；`release.needs` 为前两者；三平台均含 `make check`/`make test`/`make desktop-build`/`make desktop-smoke`；Windows 发布态缺 `TAURI_SIGNING_PRIVATE_KEY` Fail-Fast；Python 3.12 实跑工作流内嵌 `sys.modules[spec.name] = mod` 动态导入校验 `validate_updater_manifest` 退出码 0；macOS 保留 `.p12` 解码 + `CONFLUA_MACOS_REQUIRE_SIGNED=1` + `if: always()` 清理与 `amd64` 静态 OpenSSL 检查）；`.gitlab-ci.yml` YAML 与结构校验通过；`scripts/desktop_build.py --check-version` 输出 `0.237.1`；`make -n desktop-{dev,build,bundle,smoke,restart}` 展开正确且 `make -n desktop-tauri-build` 报无目标；隔离 `HOME` 实跑 `make desktop-build` + `make desktop-smoke` 产出 `dist/Conflua.app` 与 `dist/conflua-0.237.1-macos-arm64-tauri.zip`（42M）+ `.sha256`（104B），`shasum -a 256 -c`、`codesign --verify --deep --strict --verbose=2`、`lipo -archs`（双 `arm64`）、`validate_desktop_archive` 及 CLI/MCP/sidecar 握手与零令牌泄露全部通过，无临时目录残留。 |
| A05 | 通过 | 全仓 `make check`（Python `mypy` 522+10+6 文件及独立 `mypy scripts/release.py`、`ruff check`/`format` 1318 文件、Web `vue-tsc`/`eslint`/`prettier`、Rust `cargo fmt --check`/`cargo clippy --all-targets -- -D warnings`）、`make test`（`pytest` 1604 passed / 2 skipped 零警告、`vitest` 183 files / 1181 passed 零警告、`cargo test --locked` 45 passed 零警告）、`cd web && corepack pnpm build`（5.02s）及 `git diff --check` / `git diff --cached --check` 全部通过；`mobile/` 零改动。 |
| A06 | 通过（复验关闭 2 项 P2） | 14 份改动指南/帮助/README 核验 47 条相对/内部链接零断链；`docs/archives/{intent,plan}/20261223-macos-persistent-codesigning.md` 按原样 `R100` 归档（`9787` / `10683` 字节，`0 insertions / 0 deletions`）；`cd help && corepack pnpm run build` 通过（VitePress `v1.6.4`，5.95s）；二轮定向复验确认 P2-1（本轮 `/flow` 文档及全部改动文件零个人绝对路径）与 P2-2（`migrations/README.md:10` 纯 Tauri CLI 路径）均已关闭。 |

## Defects closure / 缺陷修复与复验闭环

| 级别 | 关联验收 | 位置 | 首轮问题与复验关闭证据 |
| --- | --- | --- | --- |
| **P2** | `A02`、`A06` | `docs/plan/20261224-pure-tauri-release.md:12,61`、`docs/task/20261224-pure-tauri-release/{T01:40, T02:35, T04:40}` | **已修复并复验通过**：全部 5 处本机绝对路径均已替换为“主工作区仓库根目录”；二轮扫描全部 8 份 `20261224-pure-tauri-release` `/flow` 文档与 94 个已跟踪改动文件，真实个人绝对路径命中数为 `0`（仅单测含虚构 `example`/`demo` 占位路径）。 |
| **P2** | `A01`、`A06` | `migrations/README.md:10` | **已修复并复验通过**：手工迁移 CLI 入口说明已更新为 `Windows 桌面版可使用安装目录中的 conflua-cli.exe migrate（macOS 使用 Conflua.app/Contents/Resources/backend/conflua-cli migrate）`；核对 diff 不再包含 `conflua.com`、`_internal\conflua-cli.exe` 或 `Contents/MacOS/conflua`，`git diff --check` 通过。 |

> **附记（非缺陷观察）**：`src/conflua/infrastructure/runtimes/hosted.py:20-23`（`resolve_frozen_cli_executable`）及其单测 `tests/unit/infrastructure/acp/test_hosted.py:50` 仍保留 Windows `target.name == "conflua.exe"` 时查找 `_internal/conflua-cli.exe` 的旧兼容分支；纯 Tauri 下冻结侧车进程即 `conflua-cli.exe`（macOS 为 `Contents/Resources/backend/conflua-cli`），该分支永不命中且零功能影响，不在本轮任务修改范围内，后续常规整理时可择机精简。

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 真实 diff、范围边界与 `mobile/` 隔离审计（`git rev-parse --short HEAD`、`git status --short`、`git diff HEAD --stat`、`git diff HEAD -- mobile/`） | 通过：分支 `develop` 基线 `a49d3cf0`；最终 94 处已跟踪变更（`16 D / 76 M / 2 R100`，`+1537/-7698`）与 4 处本轮 `/flow` 文档均在授权边界内，`mobile/` 零改动。 |
| `desktop/tauri.conf.json` minisign 公钥校验 + `gh secret list --repo leoninew/conflua` + 一轮/二轮敏感信息与路径扫描 | 通过：公钥合法（`key_id=75550CB3E0FBE1F2`，`Ed` 42B）；GitHub Secrets 含 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`（及 3 项 macOS 签名与 4 项 Android Secrets）；工作树零证书/私钥/口令泄露；二轮复核本轮 8 份 `/flow` 文档与 94 个改动文件零真实个人绝对路径泄露。 |
| A01 全仓残留扫描 + `pyproject.toml` / `uv.lock` 依赖核对 + 二轮 `migrations/README.md` 复验 | 通过：8 处 PyWebView 目录/文件已删除，`pyproject.toml` / `uv.lock` 零残留，`desktop-tauri` / `dist/tauri` / `pyi_rth_shared_pyz` / `src/conflua/desktop.py` 均零残留；二轮确认 `migrations/README.md:10` 已切为纯 Tauri 路径。 |
| A03 11 项资产对齐 + 基线 `a49d3cf0`（`v0.237.1`）跨壳升级实测模拟 + 定向单测（`test_update.py`、`test_api.py`、`test_release.py`） | 通过：`scripts/release.py`（11 项）== `build-desktop.yml`（9 项）+ Android（2 项）；`a49d3cf0` 6 路客户端模拟全部精准命中对应 `-tauri-setup.exe` / `-tauri.zip` 与 `.sha256`；定向单测 `78 passed in 2.80s` 零警告。 |
| A04 YAML 解析（`build-desktop.yml` / `.gitlab-ci.yml`）+ Python 3.12 内嵌动态导入实测 + `scripts/desktop_build.py --check-version` + `make -n desktop-*` | 全部通过：3 jobs 结构、`release.needs`、三平台门禁、Windows 发布态 Fail-Fast、macOS `if: always()` 清理与 Python 3.12 动态导入 `validate_updater_manifest` 均退出码 0；`--check-version` 输出 `0.237.1`；5 个 `desktop-*` 目标展开正确，`desktop-tauri-build` 已移除。 |
| A04 隔离 `HOME` 实跑 macOS arm64 `make desktop-build` + `make desktop-smoke` + `shasum` / `codesign` / `lipo` / `validate_desktop_archive` | 通过（耗时 1m25s，exit 0）：产出 `dist/Conflua.app`、`dist/conflua-0.237.1-macos-arm64-tauri.zip`（42M）与 `.sha256`（104B）；`shasum -a 256 -c` OK；`codesign --verify --deep --strict --verbose=2` 通过（`Identifier=io.github.leoninew.conflua`，隔离无 `.p12` 下为规范 `Signature=adhoc`）；`lipo -archs` 双 `arm64`；CLI/stdio MCP/sidecar 握手及零令牌泄露全部通过；`validate_desktop_archive` 通过；临时 `HOME` 已自动销毁且工作区零污染。 |
| A05 全仓 `make check`（含补充 `uv run --locked --no-sync mypy scripts/release.py`） | 通过：`mypy src tests`（522 files）、`mypy migrations`（10 files）、`mypy` 维护脚本（6 files）+ `scripts/release.py`（1 file）、`ruff check .`、`ruff format --check .`（1318 files）、`web` `vue-tsc`/`eslint`/`prettier`、`desktop` `cargo fmt --check`/`cargo clippy --all-targets -- -D warnings` 全部退出码 0。 |
| A05 全仓 `make test` + `cd web && corepack pnpm build` + 二轮 `git diff --check` | 通过：`pytest` `1604 passed, 2 skipped in 28.94s`（0 警告；2 处跳过为宿主机多环回地址环境限制 `test_lan_listener.py:202,290`）、`vitest` `183 passed (183)` / `1181 passed (1181)`（0 警告/stderr）、`cargo test --locked` `45 passed; 0 failed`（0.18s，0 警告）；`web` 生产构建 `5.02s`；二轮 `git diff --check` 与 `git diff --cached --check` 退出码 0。 |
| A06 文档相对链接校验 + 归档原样比对 + `cd help && corepack pnpm run build` | 通过：14 份改动文档 47 条相对/内部链接 0 断链；2 份归档与 `a49d3cf0` 原文逐字节一致（`R100`，`0 insertions / 0 deletions`）；VitePress `v1.6.4` 构建通过（5.95s）。 |
| Windows x64 NSIS 签名打包（`make desktop-bundle`）、实机跨壳升级与远端 GitHub Actions 3 平台 CI | 环境受限未本地运行（本机为 macOS arm64，无 Windows / `makensis` 环境，且本阶段禁止 `git commit` / `git push`）；待获授权提交推送后在 `windows-latest` / `macos-15-intel` / `macos-15` runner 及 Windows 实机补验闭环。 |

## Risks and conclusion / 风险与结论

- **验收结论**：本轮交付在本机 macOS arm64 环境内可核验的 `A01`–`A06` 已**全部通过**（0 P0 / 0 P1，首轮 2 项 P2 已修复并复验关闭），允许向用户申请授权进入提交、推送与远端 CI / 发版阶段。
- **环境受限待补验项（推送/发版阶段闭环）**：
  1. **远端 GitHub Actions 3 平台 CI（`Build desktop`）**：推送分支或触发 `v*` tag 后，在 `windows-latest`、`macos-15-intel`（含静态 OpenSSL）、`macos-15` 实跑全量 `make check` / `make test`、`build-windows-tauri` 签名 NSIS 5 项产物（含 `TAURI_SIGNING_PRIVATE_KEY*` 实际签名与 `latest.json` 校验）、`build-macos-tauri` `.p12` 固定证书强制签名 + `if: always()` 清理，以及 `release` job 9 项桌面资产汇总入 Draft Release。
  2. **Windows x64 实机闭环**：使用首份签名 NSIS 安装包验证全新安装、`updaterMode="tauri"` 原生更新验签（读取 `latest.json` + minisign 校验）、以及从 `v0.237.1` PyWebView / 便携 ZIP 自动跨壳升级至 NSIS 后的 `portable-migration.json` 提示与消除体验。
  3. **GitLab CI（如启用）**：确认 GitLab CI 变量已同步配置 `TAURI_SIGNING_PRIVATE_KEY`（及口令），否则 `package_windows` 中的 `make desktop-bundle` 将按 Fail-Fast 失败。
- **收口声明**：验收全程严格遵守只读边界，未修改任何实现或测试代码，未执行 `git commit` / `git push`，所有临时隔离目录已自动销毁且未触碰本机 `~/.conflua`。
