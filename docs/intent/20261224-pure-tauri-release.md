# Intent / 意图：pure-tauri-release

最后修改时间: 2026-12-24 08:52:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状与基线**：
  - 过渡版 `v0.237.1`（`develop` @ `a49d3cf0`）已正式上线，同时发布 PyWebView 与 Tauri 2 双平台制品，并已打通 `v0.228.0` → `v0.237.1` → 纯 Tauri 版的两跳跨壳升级能力：当未来纯 Tauri Release 不再包含 PyWebView 资产但继续保留 `-tauri` 资产名与 `.sha256` 时，`v0.237.1` PyWebView 更新器会自动在 Windows 优先匹配 `conflua-<ver>-windows-x64-tauri-setup.exe`（回退 `-tauri.zip`）、在 macOS 匹配 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 并完成跨壳替换/安装。
  - Tauri 2 外壳（`desktop/`）与前端适配（`web/src/services/shell/tauriUpdater.ts`）已完成 `tauri-plugin-updater` / `tauri-plugin-process` 及 NSIS `currentUser` 打包接入，仅缺生产 minisign 签名密钥（`desktop/tauri.conf.json` 的 `plugins.updater.pubkey` 留空，GitHub Secrets 尚未配置 `TAURI_SIGNING_PRIVATE_KEY*`）。
  - 当前代码库、依赖清单、前端测试、构建/发布脚本、CI 工作流与指南文档中仍残留完整的 PyWebView 代码、打包配置、双版本并行分支与 `desktop-tauri-*` 过渡命令。
- **目标**：
  1. **零兼容零遗留彻底退役 PyWebView**：从后端、前端、依赖（`pyproject.toml`/`uv.lock`）、打包配置、Makefile、构建与发布脚本、CI 与文档中彻底移除所有 PyWebView 代码、入口、别名与并行分支，桌面端全面收敛为单一 Tauri 2 外壳。
  2. **Windows 正式切换签名 NSIS 安装包 + Tauri 原生更新器**：生成并安全托管 minisign 更新签名密钥对（公钥写入 `desktop/tauri.conf.json`，私钥与口令录入 GitHub Secrets，离线加密备份至外部知识库，严禁私钥或个人路径入库）；GitHub Release 停止提供 Windows 便携 ZIP，收敛为 11 项全必填正式资产（Windows 签名 NSIS 安装包 + `.sha256` + `.sig` + `latest.json` + `.sha256`、macOS `amd64`/`arm64` `-tauri.zip` + `.sha256`、Android `.apk` + `.sha256`）。
  3. **守住升级不断链与 CI 门禁零缺失红线**：继续保留 `-tauri` 资产命名契约与 `.sha256` 保障 `v0.237.1` 跨壳升级到纯 Tauri 正式版不断链；移除 3 个 PyWebView CI job 时将全量 Python/Web `make check` 与 `make test` 迁入保留的 Windows / macOS（`amd64`/`arm64`）Tauri job；macOS 继续沿用已配置的固定自签 `.p12` Secrets 与 `desktop_update` 原地替换链路。
- **与既有文档的关系**：
  - 本意图承接并落幕 [20261223-pywebview-retirement.md](20261223-pywebview-retirement.md)（退役执行）与 [20261223-tauri-updater-migration.md](20261223-tauri-updater-migration.md)（生产 minisign 密钥启用与 Windows 停止便携 ZIP 收敛）；同步归档已被替代的过时草案 `20261223-macos-persistent-codesigning.md`（intent 与 plan）至 `docs/archives/`。

## Scope / 范围

- **纳入本轮范围**：
  1. **后端与依赖 PyWebView 彻底清零（`T01`）**：
     - 删除 `src/conflua/bootstrap/desktop/pywebview/`、`src/conflua/desktop.py`、`tests/unit/bootstrap/desktop/pywebview/`、`tests/unit/packaging/test_desktop_entrypoint.py`；
     - 删除 `pyproject.toml` 中的 `desktop = ["pywebview==6.2.1"]` 可选依赖并同步更新 `uv.lock`；
     - 清理 `src/conflua/bootstrap/desktop/host/` 与 `src/conflua/bootstrap/remote_access.py` 中 PyWebView 专用适配（`attach_window`、`_LegacyEvaluateJsEventSink`、`wrap_window_event_sink`、`ShellEdition="pywebview"` 与 PyWebView 归档布局校验）；
     - 精简 `src/conflua/bootstrap/desktop/host/update/`：保留 macOS Tauri `Conflua.app` 原地替换与 Windows `portable-migration.json` 读取/关闭 API（供 `v0.237.1` 便携版升级至 NSIS 后的首次启动提示），移除 PyWebView 轨道及不再发布的 Windows 便携 ZIP 原地替换/桥接脚本；同步更新对应单测与架构分层测试。
  2. **前端 PyWebView 彻底清零（`T02`）**：
     - 删除 `web/src/services/shell/pywebviewAdapter.ts`；
     - 更新 `web/index.html`（`window.pywebview` → `window.__confluaDesktopShell`）、`web/src/services/shell/{shellKind,desktopBridge,desktopEvents}.ts` 及 `web/src/services/{desktopExit,desktopPathPicker,desktopUpdate}.ts` 中所有 `PyWebView*` 类型、助手与分支；
     - 迁移 18 份 `web/tests/` 中依赖 `window.pywebview` / `pywebviewready` 的单元测试到 Tauri shell 契约，确保零残留 `pywebview` 符号。
  3. **构建、打包、发布脚本与 CI 收敛（`T03`）**：
     - 删除 `packaging/pywebview/`（`conflua.spec`、`conflua_com.cs`、`pyi_rth_shared_pyz.py`）；清理 `packaging/tauri/backend.spec` 中已删除的 `conflua.bootstrap.desktop.pywebview` 排除项（保留 `webview`/`clr`/`pythonnet` 防回归排除）；
     - `Makefile` 将 `desktop-dev` / `desktop-build` / `desktop-bundle` / `desktop-smoke` / `desktop-restart` 直接收回给 Tauri，不保留 `desktop-tauri-*` 旧别名与 `edition` 变量；
     - 精简 `scripts/desktop_build.py` 与 `scripts/desktop_restart.py`（移除 `--edition`、PyWebView 打包与 `conflua.com` 构建逻辑；本地输出目录收敛为 `dist/conflua` / `dist/Conflua.app`，Release 产物名严格保留 `-tauri` 后缀与 `.sha256`）；
     - 更新 `scripts/release.py` 的 `expected_release_asset_names` 为 11 项纯 Tauri + Android 资产，同步收敛 `.gitlab-ci.yml`；
     - 改造 `.github/workflows/build-desktop.yml`：移除 PyWebView `build` job，将 Python/Web/Rust 全量 `make check` 与 `make test` 迁入 `build-windows-tauri` 与 `build-macos-tauri`（`amd64`/`arm64`）job；Windows job 产出并校验签名 NSIS 安装包、`.sha256`、`.sig` 与 `latest.json`（打 tag 发布时缺少签名 Secret 直接失败，不静默跳过；不再上传 Windows 便携 ZIP）；`release` job 汇总上传 9 项纯 Tauri 桌面资产（保持 Draft 发布门禁）。
  4. **生产 minisign 签名密钥配置与文档/草案归档（主责 + `T04`）**：
     - 主责生成强口令 minisign 密钥对，加密备份至外部知识库，录入 GitHub Secrets（`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`），并将公钥写入 `desktop/tauri.conf.json`；
     - `T04` 全面清理 `docs/guide/`、`help/content/`（中英）、`README.md`、`README.en.md`、`desktop/README.md` 中的 PyWebView 并行描述与 `desktop-tauri-*` 命令，补充纯 Tauri / Windows NSIS 安装与 `v0.237.1` 升级迁移说明；将已过时草案 `docs/intent/20261223-macos-persistent-codesigning.md` 与 `docs/plan/20261223-macos-persistent-codesigning.md` 归档至 `docs/archives/`。
  5. **独立验收（`T05`）**：全仓 diff 审查、零 PyWebView 扫描、全量 `make check` / `make test`、macOS 打包与冒烟、`v0.237.1` 第二跳升级契约校验与零泄露审查，落盘验证文档。
- **不纳入本轮范围**：
  - Apple Developer ID 公证 / DMG 安装器（归属 `20261223-macos-tauri-signing.md`）；
  - Windows Authenticode 代码签名证书采购（预留 `CONFLUA_WIN_SIGN_COMMAND` 钩子，归属 `20261223-windows-code-signing.md`）；
  - `mobile/` Android 业务变更、后端领域模型与数据库 Schema 变更；
  - 本阶段先完成编码与本地验收，Git 提交/推送/发版待验收通过后按用户进一步授权执行。

## Acceptance criteria / 验收标准

- **A01（PyWebView 代码与依赖清零）**：仓库业务源码、测试、打包配置、脚本、`Makefile`、`.github/workflows/`、`.gitlab-ci.yml` 与 `pyproject.toml` / `uv.lock` 中不再存在 PyWebView / `pythonnet` 依赖、入口、分支或 `desktop-tauri-*` 旧别名（仅保留防回归黑名单与历史 `docs/archives`、`docs/intent`、`docs/plan`、`docs/task`、`docs/verification`、`docs/design`、`RELEASE*.md` 记录）。
- **A02（Windows NSIS 签名与 Tauri 原生更新器就绪）**：`desktop/tauri.conf.json` 已写入有效 minisign `plugins.updater.pubkey`，GitHub Secrets 已配置 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`，私钥与口令仅存于外部离线备份与 CI Secrets（仓库内零私钥/口令/个人路径泄露）。
- **A03（升级不断链与 11 项 Release 资产契约）**：Release 资产严格保留 `-tauri` 命名契约与 `.sha256`，收敛为 11 项全必填（Windows `-tauri-setup.exe`/`.sha256`/`.sig` + `latest.json`/`.sha256`、macOS `amd64`/`arm64` `-tauri.zip`/`.sha256`、Android `.apk`/`.sha256`），不再发布 PyWebView ZIP 与 Windows 便携 ZIP；核对 `v0.237.1` 更新器匹配逻辑可无损命中新 Release 完成第二跳升级；macOS `desktop_update` 原地替换与 Windows `portable-migration.json` 读取/关闭 API 完整可用。
- **A04（CI 门禁零缺失与本地构建闭环）**：`.github/workflows/build-desktop.yml` 移除 PyWebView job 后仍在 Windows x64、macOS `amd64` 与 macOS `arm64` 三个平台完整运行 `make check` 与 `make test`，macOS 继续沿用固定 `.p12` Secrets 签名链；本机 macOS `make desktop-build` + `make desktop-smoke` 与 `make -n desktop-restart` 验证通过。
- **A05（全仓三端质量门禁全绿）**：`make check`（Python `mypy`/`ruff`、Web `vue-tsc`/`eslint`/`prettier`、Rust `cargo fmt`/`clippy -D warnings`）、`make test`（Python `pytest` 零警告、Web `vitest`、Rust `cargo test --locked`）、`web` 生产构建与 `git diff --check` 全部通过，`mobile/` 零改动。
- **A06（文档收敛、草案归档与零泄露）**：`docs/guide/`、`help/content/`（中英）、`README*.md`、`desktop/README.md` 全部收敛为纯 Tauri 正式版口径且内部相对链接零断链；`20261223-macos-persistent-codesigning.md`（intent 与 plan）已归档至 `docs/archives/`；全仓扫描零私钥、口令或个人绝对路径泄露。

## Workload and decomposition / 工作量与拆分

- 按无重叠可写文件边界拆分为 4 条并行实施子任务（`T01` 后端与依赖、`T02` 前端与测试、`T03` 构建/发布脚本与 CI、`T04` 文档与草案归档），前置由主责完成 minisign 密钥与旧 worktree 清理，4 条开发线合流并经主责全量检查后由独立验收成员执行 `T05` 收口。

## Questions and decisions / 未决问题与决定

- **D01（零兼容退役，已确认）**：不保留 PyWebView 兼容分支、`src/conflua/desktop.py` 与 `desktop-tauri-*` Makefile 旧别名，`desktop-dev` / `desktop-build` / `desktop-bundle` / `desktop-smoke` / `desktop-restart` 全部直接收回给 Tauri。
- **D02（取消 Windows Release 便携 ZIP，已确认）**：GitHub Release 停止发布 `conflua-<ver>-windows-x64-tauri.zip`，全量发布资产收敛为 11 项必填；`desktop_update` 精简为保留 macOS `.app` 原地替换与 Windows `portable-migration.json` 提示，移除 Windows 便携 ZIP 原地替换与 PyWebView 轨道；本地仍保留 `make desktop-build` / `desktop-smoke` / `desktop-restart` 构建 `dist/conflua` 目录用于开发冒烟。
- **D03（签名密钥托管，已确认）**：由主责生成带强口令的 minisign 密钥对，私钥与说明离线备份至外部知识库目录，写入 GitHub Secrets，并将公钥写入 `desktop/tauri.conf.json`。
- **D04（CI 门禁迁移，已决定）**：将原挂在 PyWebView `build` job 下的 `make check` 与 `make test` 直接迁入保留的 `build-windows-tauri` 与 `build-macos-tauri`（`amd64`/`arm64`），保持三平台全量质量门禁覆盖且不额外增加 runner 数量。
- **D05（旧 Worktree 清理，已确认）**：主责在开工前已复核 `channel_worktree_removal_preview` 安全并清理旧频道 `1223 tauri`（`0SM9J77GR0F3T`）、`conflua-tauri` worktree 目录与本地 `conflua/tauri` 分支。

## Risks and review / 风险与审查记录

- **风险**：
  - 本机为 macOS arm64，无法在本地执行 Windows NSIS 打包（`makensis`）与实机 NSIS 安装测试；本地以单测、配置/脚本校验、YAML/Python 导入测试与 macOS 完整打包冒烟覆盖，Windows NSIS 构建与签名校验需在推送触发 GitHub Actions `windows-latest` runner 时实测闭环，实机升级待首份签名 NSIS 制品产出后复核。
  - 彻底删除 `src/conflua/bootstrap/desktop/pywebview/` 时，需同步清理其他测试文件（如 `test_api.py`、`test_sidecar.py`、`test_update.py`、`test_window_state.py`、`test_remote_access.py`、`test_agent_setup_routes.py`、`test_desktop_build.py`）中对其的间接导入，避免遗漏导致导入报错。
  - `T01` 与 `T03` 并行修改不同测试文件时，单任务内运行全量 `pytest` 可能在对方完成前触发对方文件的旧导入，合流前各自跑本范围测试，合流后由主责与 `T05` 统一跑全仓 `make check` / `make test`。
- **用户授权与来源**：
  - 2026-12-24，用户在 Conflua 频道 `1224 pure-tauri`（`0SMDYGNJM0E67`）`seq: 1`、`seq: 2`（跨频道引述 `0SM9J77GR0F3T?seq=54`）与 `seq: 4` 明确采纳全部推荐方案并授权拉起 `antigravity / gemini-helium / xhigh` 开发成员与 `antigravity / gemini-4-neon / xhigh` 验收成员按 `/conflua:flow + /conflua:lead` 推进实施与验收。
