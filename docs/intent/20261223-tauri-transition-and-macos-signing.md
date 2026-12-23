# Intent / 意图：tauri-transition-and-macos-signing

最后修改时间: 2026-12-23 23:05:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状与背景**：
  - 当前 `conflua/tauri` 分支（基线 `2e7bdc0d`）已完成 Windows x64 与 macOS amd64/arm64 Tauri 2 桌面外壳、sidecar 协议与 CI 构建冒烟，可在双平台正常构建运行。
  - 已发布的存量基线 `v0.228.0`（PyWebView 版）更新逻辑已固化在用户本机：
    - 仅匹配不带 `-tauri` 后缀的资产（`conflua-<ver>-windows-x64.zip`、`conflua-<ver>-macos-{amd64,arm64}.zip`）；
    - Windows 硬性校验归档必须含 `conflua/_internal/conflua-cli.exe`（与 Tauri 平级 `conflua/conflua-cli.exe` 不兼容）；
    - 当 `/releases/latest` 缺失旧文件名时，自动扫描 `/releases?per_page=10` 并命中最新一个带旧文件名的 Release。
  - 当前分支存在四处阻断“两版本平滑切纯 Tauri”与日常完成度的缺口：
    1. **跨外壳升级缺失**：当前 PyWebView 更新器严格拒绝 Tauri 资产与 Tauri 归档布局，导致 `v0.228.0` 升到本过渡版后，仍无法自动升到下个纯 Tauri 版本；同时 `build-desktop.yml` 的 `release` job 尚未纳入 `build-macos-tauri`。
    2. **发版版本同步与资产门禁缺口**：`scripts/version_calc.py`、`scripts/release.py` 与 `scripts/desktop_build.py --check-version` 未联动或校验 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`，且 `release.py` 资产校验未覆盖 Tauri 产物。
    3. **macOS 固定自签证书支持缺失**：当前尚无 Apple Developer 账号；`assemble_macos_tauri_app` 未对外层 `Conflua.app` 执行统一 `codesign`，且缺少类似 Android（`data/` + `~/.conflua/data/` + `.env.prod` + GitHub Secrets）的固定自签 `.p12` 证书签名链与指南，导致每次重建/更新丢失 macOS TCC 隐私授权。
    4. **Tauri 日常体验与工程小缺口**：`desktop/src/native_dialog.rs` 非 Windows 分支为空桩、macOS 顶部菜单硬编码英文且启动前错误硬编码中文、`desktop/src/main.rs` 缺少 `.on_new_window(...)` 拦截 `target="_blank"` 外链、`tauriUpdater.ts` 下载页跳转缺少 URL 兜底、`Makefile` 的 `check/test` 未包含 Rust 门禁、`scripts/desktop_restart.py` 仍写死 PyWebView、`docs/guide/windows-desktop.md` 安全描述过期。
- **目标**：
  1. **打通两版本平滑切换纯 Tauri 升级链**：确保 `v0.228.0` 能一键升级到本次过渡版（并行发布 PyWebView + 双平台 Tauri），且过渡版能自动跨外壳原地升级到后续纯 Tauri 版本（后续纯 Tauri 版本停止发布 PyWebView、保持 `-tauri` 资产名）。
  2. **落地对齐 Android 范式的 macOS 固定自签代码签名链**：支持从被 `.gitignore` 忽略的 `data/conflua-macos-codesign.p12`（回退 `~/.conflua/data/`）或 GitHub Secrets 通过一次性临时钥匙串完成由内而外签名与 Designated Requirement 强校验（无证书时默认补齐规范 `ad-hoc` 签名），并同步产出 `docs/guide/macos-signing-release.md`。
  3. **一次补齐发版链路、Tauri 外壳弹窗/外链与开发工程小修小补**，提高本过渡版本及后续纯 Tauri 版本的完成度。
- **与既有文档关系**：
  - 本意图整合并替代早先仅面向 PyWebView `conflua.spec` 的草稿 [20261223-macos-persistent-codesigning.md](20261223-macos-persistent-codesigning.md)（原历史草案保留原样），同时作为 [20261223-pywebview-retirement.md](20261223-pywebview-retirement.md) 的跨外壳过渡桥接实现（正式移除 PyWebView 代码与 CI 任务留待纯 Tauri 版本执行）。

## Scope / 范围

- **纳入本轮范围**：
  1. **双平台跨外壳升级引擎**：PyWebView 更新器在目标新版本仅提供 Tauri 资产（无 PyWebView 资产）时自动匹配对应平台 Tauri 资产（Windows 匹配 `-tauri-setup.exe` / `-tauri.zip`，macOS 匹配 `-tauri.zip`），按目标归档外壳形态校验与原地替换，并补齐 Windows NSIS 桥接脚本安装完成后的自动重启拉起逻辑。
  2. **macOS 固定自签 / 规范 `ad-hoc` 代码签名链**：
     - 统一环境变量与 `.env.prod` 契约（对齐 Android `data/` → `~/.conflua/data/` 查找顺序），将 `CONFLUA_MACOS_*` 加入 `src/conflua/bootstrap/config.py` 运行期忽略列表，在 `.gitignore` 追加 `*.p12` / `*.pfx`；
     - 新增 `packaging/macos/entitlements.plist`（预留 Developer ID / Hardened Runtime 最小权限）；
     - 改造 `scripts/desktop_build.py` 与 `packaging/pywebview/conflua.spec`，支持经一次性临时钥匙串由内而外签发 Tauri 与过渡期 PyWebView 的 `Conflua.app`（自签默认关闭 Hardened Runtime 与 `--timestamp=none`，`Developer ID Application:` 自动启用 `--options runtime --timestamp` 与 entitlements），无证书时统一补齐规范 `ad-hoc` bundle 签名；
     - 后置强校验 `codesign --verify --deep --strict` 与 `codesign -dv --requirements -`（有固定证书时断言非 `adhoc`、锚定 `identifier "io.github.leoninew.conflua"` 与 `certificate`，拒绝纯 `cdhash`）。
  3. **发版版本同步、CI 接入与发布门禁**：
     - `scripts/version_calc.py` 与 `scripts/release.py` 同步更新 `desktop/tauri.conf.json`、`desktop/Cargo.toml`、`desktop/Cargo.lock`；
     - `scripts/desktop_build.py --check-version` 校验 Rust 版本一致；
     - `scripts/release.py` 资产检查纳入 Windows/macOS Tauri 产物；
     - `.github/workflows/build-desktop.yml` 将 `build-macos-tauri` 接入 `release` job（上传 `macos-{amd64,arm64}-tauri.zip` + `.sha256`），并为 macOS 构建任务接入可选 Secrets 签名与 `if: always()` 清理。
  4. **小修小补（Tauri 外壳、前端与开发工具链）**：
     - `desktop/src/native_dialog.rs` 补齐 macOS 原生错误框与确认框；
     - `desktop/src/main.rs` / `messages.rs` / `tray.rs` 修复启动前系统语言兜底与 macOS 顶部菜单本地化，新增 `.on_new_window(...)` 使 `target="_blank"` / `window.open` 外链走系统默认浏览器；
     - `web/src/services/shell/tauriUpdater.ts` 为 `openTauriUpdateDownload()` 补充 `releaseTag` / GitHub Releases 兜底 URL；
     - `Makefile` 将 `desktop/` Rust 检查（`fmt`/`clippy`/`test`）纳入 `make check` / `make test`，更新过时 help 文案；`scripts/desktop_restart.py` 新增 `--edition tauri` 并透传 macOS 签名配置。
  5. **文档与指南**：新增 `docs/guide/macos-signing-release.md`（对齐 `docs/guide/android-signing-release.md`，完整说明自签证书制作、本地 `data/` 与 `.env.prod` 配置、GitHub Secrets 写入与重签、自用 Mac 导入 `.cer` 信任及未来升级 Developer ID），同步修正 `docs/guide/{windows-desktop,macos-desktop,releases}.md`、`help/` 与 `README*.md`，严禁泄露个人路径或真实密钥。
- **明确不纳入本轮范围**：
  - 删除 PyWebView 代码、依赖与 CI 任务（留待下个纯 Tauri 版本按 `pywebview-retirement` 执行）；
  - Apple Developer ID 公证（`notarytool` / `stapler`）与 Windows Authenticode 签名（无对应付费证书，分别归属 `macos-tauri-signing` 与 `windows-code-signing`）；
  - 配置生产 Windows Tauri updater minisign 私钥（本轮继续兼容既有 `desktop_update` ZIP 与可选 NSIS 路径，不阻塞过渡发版）；
  - `mobile/`（Android）业务或构建变更、数据库 Schema 与 `/api/*` 契约变更。

## Acceptance criteria / 验收标准

- **A01（双平台两跳升级闭环）**：`v0.228.0`（PyWebView）可按既有规则升级到本过渡版 PyWebView；本过渡版 PyWebView 在目标新 Release 仅提供 `-tauri` 资产时，能自动匹配对应平台 Tauri 资产（Windows `-tauri.zip` / `-tauri-setup.exe`，macOS `-tauri.zip`），按目标 Tauri 布局校验并通过原地替换（或 NSIS 桥接并拉起新装程序）无缝切入纯 Tauri 版；Windows/macOS 单测与隔离模拟两跳升级验证通过。
- **A02（macOS 固定自签与规范 `ad-hoc` 签名链）**：未配置证书且未开启 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 时，`make desktop-tauri-build` 与 `make desktop-build` 自动产出通过 `codesign --verify --deep --strict` 的规范 `ad-hoc` 签名 `Conflua.app`；配置 `data/conflua-macos-codesign.p12`（或 `~/.conflua/data/` / `CONFLUA_MACOS_SIGNING_P12_PATH`）与密码后，通过一次性临时钥匙串完成由内而外签名，校验非 `adhoc` 且 Designated Requirement 锚定 `identifier "io.github.leoninew.conflua"` 与 `certificate`（非纯 `cdhash`）；CI 缺失 Secrets 时平滑回退 `ad-hoc`，齐全时强制签名并 `if: always()` 清理临时文件与钥匙串；写进 `.env.prod` 的 `CONFLUA_MACOS_*` 不影响运行时 `load_settings()`。
- **A03（发版版本同步与 macOS Tauri Release 接入）**：`make version apply=1` 与 `scripts/release.py github draft` 同步更新 `src/conflua/__init__.py`、插件清单、Android Gradle 与 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`；`scripts/desktop_build.py --check-version` 校验 Rust 版本一致；`scripts/release.py` 资产校验涵盖双平台 PyWebView 与 Tauri 制品；`.github/workflows/build-desktop.yml` 的 `release` job 汇总上传 Windows 与 macOS 双架构 Tauri ZIP 及 `.sha256`（仍保持 Draft 门禁）。
- **A04（Tauri 外壳与前端小修小补）**：macOS 下 `native_dialog.rs` 提供真实原生错误弹窗与确认弹窗（不再静默或恒返 `false`），顶部菜单随语言正确本地化且启动前错误遵循系统语言；`WebviewWindowBuilder` 拦截 `target="_blank"` / `window.open` 外链并交由系统默认浏览器打开（不放行非 `http/https` 协议）；`tauriUpdater.ts` 的 `openTauriUpdateDownload()` 在 `latest.json` 缺 `releaseUrl` 时能回退到对应 tag/Releases 页打开。
- **A05（开发工作流与质量门禁统一）**：`make check` 与 `make test` 纳入 `desktop/` 的 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 与 `cargo test --locked`；`scripts/desktop_restart.py` 支持 `--edition tauri`（含 Windows/macOS 路径与 macOS 签名环境变量透传）；全仓 Python、Web、Rust 门禁全绿。
- **A06（签名与发布文档完备且零泄露）**：新增 `docs/guide/macos-signing-release.md`（覆盖证书生成、本地 `data/` + `.env.prod`、GitHub Secrets 写入与重签、自用 Mac 信任 `.cer` 及 Developer ID 升级路径），同步更新 `docs/guide/{windows-desktop,macos-desktop,releases}.md`、`help/` 与 `README*.md`；仓库内零私人路径、零 `.p12`/私钥或密码泄露，`.gitignore` 已屏蔽 `*.p12` / `*.pfx`。
- **A07（规范提交、远端 CI 全平台验证与 GitHub Release 转正）**：`T05` 验收通过后，按 `/commit` 规范提交并推送 GitHub，确认 `Build desktop` 全平台 CI 制品构建通过（遇错修复至全绿）；使用 `scripts/version_calc.py` 刷新版本、补充 `RELEASE.md`/`RELEASE.en.md`、创建并推送 `vX.Y.Z` tag，待桌面与 Android 流水线全绿且全部预期资产齐备后将 GitHub Draft Release 转正发布。

## Workload and decomposition / 工作量与拆分

- 涉及后端更新器、构建/签名/发布脚本、Rust 外壳与前端适配、CI 与指南文档四条边界清晰的模块，按无重叠可写文件范围拆分为 5 个子任务（`T01`–`T03` 并行 → `T04` 依赖 `T02` → `T05` 独立验收）：
  - `T01`（`cross-edition-updater`）：双平台 PyWebView→Tauri 跨壳升级引擎与单测；
  - `T02`（`macos-signing-and-release-scripts`）：macOS `.p12`/ad-hoc 签名链、版本同步、`config.py` 白名单、`Makefile` 与 `desktop_restart.py`；
  - `T03`（`tauri-shell-polish`）：macOS 原生弹窗与本地化、`on_new_window` 外链与 `tauriUpdater.ts` 下载页兜底；
  - `T04`（`ci-release-and-signing-guides`）：`build-desktop.yml` macOS Tauri Release + CI 签名接入、`docs/guide/macos-signing-release.md` 及相关指南更新；
  - `T05`（`transition-acceptance`）：全仓门禁、模拟两跳升级与 macOS 签名独立验收及验证文档收口；
  - `T06`（`ci-release-publish`）：按 `/commit` 提交推送 GitHub、跟踪并修复 CI 至全平台全绿、刷新版本并打 tag 触发发布，流水线通过后将 GitHub Release 转正（依赖 `T05`）。

## Questions and decisions / 未决问题与决定

- **D01（两版本切纯 Tauri 路线，已决定）**：采用“过渡版（PyWebView + 双平台 Tauri 并行、PyWebView 具备跨壳升级到 Tauri 能力）→ 后续纯 Tauri 版（移除 PyWebView、保留 `-tauri` 资产名）”的两跳路线；版本号由 `version_calc.py` 按提交自动推导，不假设固定递增。
- **D02（纯 Tauri 资产命名红线，已决定）**：后续纯 Tauri 版本必须继续使用 `-tauri` 资产名（不得复用旧的非 `-tauri` 文件名），使跳过过渡版的 `v0.228.0` 老用户也能依赖 `/releases?per_page=10` 自动两跳升级。
- **D03（macOS 固定自签证书存储与构建方式，已决定）**：对齐 Android 范式——个人离线备份存放于外部笔记目录，本机构建副本放在被忽略的 `data/conflua-macos-codesign.p12`（回退 `~/.conflua/data/conflua-macos-codesign.p12`），密码与身份配在 `.env.prod`（或环境变量）；`scripts/desktop_build.py` 通过一次性临时钥匙串执行 `codesign` 并自动销毁，与 GitHub Actions CI 共用同一套签名逻辑。
- **D04（GitHub Secrets 契约，已决定）**：使用 `MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY` 三个 Secrets，缺失时平滑回退规范 `ad-hoc`。
- **D05（过渡版签发范围，已决定）**：过渡版中 macOS Tauri 与 macOS PyWebView 的 `Conflua.app` 共用同一固定自签证书与 `io.github.leoninew.conflua` 标识，使自用 Mac 从过渡版 PyWebView 跨壳升级到纯 Tauri 版时 TCC 授权也能无缝延续。

## Risks and review / 风险与审查记录

- **风险**：
  - macOS 从 PyWebView 跨壳升级到 Tauri WKWebView 时，共享 `~/.conflua/` 核心数据完全保留，但浏览器 `localStorage` 内的轻量前端态（界面缩放、消息提醒开关、未发草稿）会重置，需在 Release 说明中明确告知。
  - Windows 原地替换为 Tauri 后同目录 `conflua.com` 会变为 `conflua-cli.exe`（托管 MCP 插件启动自动重同步，手工 CLI 脚本需同步调整）。
  - 自签名证书仅保障已导入并信任公钥 `.cer` 的自用/团队 Mac 的 TCC 持久授权，无法绕过陌生电脑首次下载的 Apple Gatekeeper 拦截，需在指南与 Release 说明保留首启放行指引。
  - GitHub Actions macOS runner 不会预先信任自签名证书，身份探测必须避免 `security find-identity -v` 的 `CSSMERR_TP_NOT_TRUSTED` 误判，且自签模式必须使用 `--timestamp=none`。
- **用户确认与授权来源**：
  - 2026-12-23，用户在 Conflua 频道 `0SM9J77GR0F3T`（`1223 tauri`）消息 `seq: 3`、`seq: 5`、`seq: 7`、`seq: 9` 明确确认两版本切纯 Tauri 路线、固定自签证书 `data/` + GitHub Secrets 方案及小修小补范围，并指令执行 `/conflua:flow` 记录和拆分任务；2026-12-23 22:46 在消息 `seq: 11` 授权按需拉齐 `antigravity` 开发/验收成员并由主责统筹进入实施；2026-12-23 23:04 在消息 `seq: 22` 追加授权本阶段验收完成后执行规范提交、推送 GitHub 核验 CI（遇错修复至全绿）、使用 `scripts/version_calc.py` 刷新版本并打 tag、待流水线完成后将 GitHub Release 转正。
