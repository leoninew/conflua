# Task / 子任务 T04：ci-release-and-signing-guides

最后修改时间: 2026-12-23 22:45:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-1`）
  - 对应频道任务：`T5`（`0SM9X0QTW0EXT`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 将 `T02` 锁定的 macOS `.p12` 签名契约与 macOS Tauri 产物上传接入 `.github/workflows/build-desktop.yml`，新增对齐 Android 风格的 `docs/guide/macos-signing-release.md`，并同步更新桌面指南、发布指南、帮助文档与 README。
  - 对应意图验收标准：`A02`、`A03`、`A06`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T02`（`T3` / `0SM9WZJQM0EB9`，依赖其最终确认的环境变量与构建脚本接口）。
  - **可写文件边界**：
    - `.github/workflows/build-desktop.yml`
    - `docs/guide/macos-signing-release.md`（新增）
    - `docs/guide/macos-desktop.md`
    - `docs/guide/windows-desktop.md`
    - `docs/guide/releases.md`
    - `help/content/getting-started/install.md`
    - `help/content/en/getting-started/install.md`
    - `help/content/reference/settings-updates.md`
    - `help/content/en/reference/settings-updates.md`
    - `README.md`
    - `README.en.md`
  - **共享约束**：不得修改 `src/`、`desktop/`、`web/`、`scripts/` 或 `packaging/`；CI 步骤严禁打印任何 Secrets 或密码；文档中严禁出现个人本机绝对路径、私有域名或真实密码。
- **实施步骤与检查入口**：
  1. **改造 `.github/workflows/build-desktop.yml`**：
     - 在 `build`（`matrix.platform == 'macos'`）与 `build-macos-tauri` 中增加统一可选签名准备步骤：检测 `MACOS_SIGNING_CERT_P12_BASE64` 与 `MACOS_SIGNING_CERT_PASSWORD`（及可选 `MACOS_CODESIGN_IDENTITY`）；齐全时解码至 `$RUNNER_TEMP/conflua-macos-codesign.p12`（`chmod 600`），通过 `$GITHUB_ENV` 注入 `CONFLUA_MACOS_SIGNING_P12_PATH` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1`（密码与身份通过 step `env` 传入构建步骤，不落盘日志）；缺失时在 `$GITHUB_STEP_SUMMARY` 写明回退 `ad-hoc`；增加 `if: always()` 步骤删除 `$RUNNER_TEMP/conflua-macos-codesign.p12`。
     - `build-macos-tauri` 在 `env.RELEASE_TAG != ''` 时上传可供 `release` job 汇总的 `conflua-<ver>-macos-<arch>-tauri` artifact；
     - `release` job 改为 `needs: [build, build-windows-tauri, build-macos-tauri]`，将 `conflua-<ver>-macos-amd64-tauri.zip`、`conflua-<ver>-macos-arm64-tauri.zip` 及各自 `.sha256` 一并上传至 Draft Release。
  2. **新增 `docs/guide/macos-signing-release.md`（对齐 `docs/guide/android-signing-release.md` 结构与清晰度）**：
     - 安全边界说明（`.gitignore` 屏蔽 `/data/`、`*.p12`、`*.pfx`、`.env.*`，推荐离线主备份 + 本机 `data/` 或 `~/.conflua/data/` 副本）；
     - 10 年期自签名 Code Signing 证书生成与 `.p12`/`.cer` 导出步骤（含钥匙串助理推荐方式与 OpenSSL 3 `-legacy` 避坑）；
     - 本地 `.env.prod` / 环境变量签名打包（`make desktop-tauri-build` / `desktop-restart`）与 `codesign --verify --deep --strict` / `codesign -dv --requirements -` 校验命令；
     - GitHub Actions Secrets 写入（`gh secret set` 经 stdin + `tr -d '\r\n'`）、触发按 tag 重签（`gh workflow run build-desktop.yml -f tag=vX.Y.Z`）与证书不可随意重建的 TCC 连续性提醒；
     - 自用 Mac 一次性导入 `.cer` 信任验证 TCC 持久授权，以及未来无缝切换到 Apple Developer ID + 公证的说明。
  3. **同步更新指南、帮助文档与 README**：
     - `docs/guide/windows-desktop.md`：修正第 52 行过时安全说明（改为动态精确端口 Capability、零 `core:default`、6 条应用命令）；
     - `docs/guide/macos-desktop.md` 与 `docs/guide/releases.md`：更新 macOS Tauri 已入 Release、固定自签证书支持及链接至 `macos-signing-release.md`；
     - `help/content/{,en/}getting-started/install.md` 与 `settings-updates.md`：补充 macOS Tauri 下载/未公证首次放行指引、以及从 PyWebView 过渡升级到纯 Tauri 的数据保留与轻微差异说明；
     - `README.md` / `README.en.md`：本地开发前置工具补充 Rust 1.90+ 及 `make desktop-tauri-*` 常用入口。
  4. 必跑检查：
     - YAML 语法校验（`python3 -c 'import yaml, pathlib; yaml.safe_load(pathlib.Path(".github/workflows/build-desktop.yml").read_text())'`）
     - `git diff --check`
     - 全仓变更文档静态核对无个人路径与敏感信息泄露。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-tauri` worktree，分支 `conflua/tauri`（基线 `2e7bdc0d`，依赖 `T02` 已完成验收，未执行 `git commit`）。
- 实际变更与偏差：
  - `.github/workflows/build-desktop.yml`：
    - 在 `build`（`matrix.platform == 'macos'`）与 `build-macos-tauri` 新增 `Check macOS code-signing secrets`、`Decode macOS signing certificate`（解码至 `$RUNNER_TEMP/conflua-macos-codesign.p12` 并 `chmod 600`，仅把 `CONFLUA_MACOS_SIGNING_P12_PATH` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 写入 `$GITHUB_ENV`，缺失时在 `$GITHUB_STEP_SUMMARY` 记录回退规范 `ad-hoc`）以及 `if: always()` 清理步骤；
    - 仅在 build 与 smoke 步骤的 `env:` 注入 `CONFLUA_MACOS_SIGNING_P12_PASSWORD` 与 `CONFLUA_MACOS_CODESIGN_IDENTITY`（条件判断 `steps.macos_signing.outputs.has_signing == 'true'`，避免单独残留身份覆盖 `ad-hoc` 回退），绝不写入 `$GITHUB_ENV` 或打印日志；
    - 额外在 `build` job 补齐 `dtolnay/rust-toolchain@stable`（`rustfmt, clippy`）与 `Swatinem/rust-cache@v2`，适配 `T02` 将 Rust 检查/单测纳入 `make check`/`make test` 后的 CI 运行环境；
    - `build-macos-tauri` 按 `env.RELEASE_TAG` 拆分上传：`!= ''` 上传 `name: ${{ steps.tauri_binary.outputs.artifact_name }}`（匹配 `conflua-*`），`== ''` 上传 `name: macos-tauri-${{ steps.tauri_binary.outputs.artifact_name }}`，避免 tag 重复上传并保留非 tag 抽查产物；
    - `release` job 更新 `needs: [build, build-windows-tauri, build-macos-tauri]`，并将 `conflua-$version-macos-amd64-tauri.zip`、`conflua-$version-macos-arm64-tauri.zip` 及 `.sha256` 一并上传至 Draft Release。
  - `docs/guide/macos-signing-release.md`（新增）：对齐 `android-signing-release.md`，完整覆盖安全边界、10 年期自签证书制作（钥匙串助理 + OpenSSL 3 `-legacy` 避坑）、本地 `.env.prod`/临时环境变量签名与 `codesign` DR 核验、GitHub Secrets（`gh secret set` + `tr -d '\r\n'`）与按 tag 重签、自用 Mac 导入 `.cer` 信任与 TCC 连续性验证、未来无缝切 Apple Developer ID 与公证说明及排障表。
  - `docs/guide/windows-desktop.md`：依据 `desktop/src/capabilities.rs`、`desktop/capabilities/main.json`、`desktop/build.rs`、`desktop/src/main.rs` 修正第 52 行过时安全描述（`on_new_window`、静态 `capabilities/main.json` 置空、运行期 `CapabilityBuilder` 精确 loopback origin 动态授权、零 `core:default`、仅 `core:resources:allow-close` 与 6 条应用命令）。
  - `docs/guide/macos-desktop.md`、`docs/guide/releases.md`：更新 macOS Tauri 已入 Draft Release、固定自签 `.p12`/规范 `ad-hoc`、`version_calc.py` 与 `release.py` 覆盖 Rust/14 项资产、两跳过渡 `-tauri` 命名约定及 `make desktop-restart edition=tauri`。
  - `help/content/{,en/}getting-started/install.md`、`help/content/{,en/}reference/settings-updates.md`：补充 macOS Tauri 下载项、Gatekeeper 首启放行与 `.cer` 信任提示、两跳 PyWebView→Tauri 过渡升级数据保留与差异（macOS `localStorage` 轻量前端态重置、Windows `conflua.com` → `conflua-cli.exe`）。
  - `README.md`、`README.en.md`：前置条件补充 Rust 1.90+（含 `rustfmt`/`clippy`），补充 `make desktop-tauri-*`、`make desktop-restart edition=tauri` 与 macOS 签名指南链接。
- 检查结果：
  - YAML 解析与语义断言（`build-desktop.yml`）：`workflow YAML + semantic checks OK`
  - 文档相对链接与个人路径/敏感信息扫描（10 份文档）：`doc links + leak scan OK`
  - macOS `printf 'aGVsbG8=' | tr -d '\r\n ' | base64 --decode`：`hello`
  - `git diff --check -- .github/workflows/build-desktop.yml docs/guide/ help/ README.md README.en.md`：通过（无输出，退出码 0）。
- 风险与阻塞：无代码/文档阻塞；远端 `Build desktop` 工作流实际执行与双平台两跳升级/签名实测由 `T05`（`T6`）验收。
- 边界声明：仅修改 T04 可写范围内文件，未触碰 `src/`、`desktop/`、`web/`、`scripts/` 或 `packaging/`，未执行 `git commit`。
