# Task / 子任务 T04：docs-and-draft-archives

最后修改时间: 2026-12-24 08:57:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`（修订 1），对应频道任务 `T5`（负责人：`文档开发`）。
- **交付目标与验收**：将全部用户文档、开发指南与 README 收敛为纯 Tauri 正式版口径，归档已过时草案，并确保相对链接零断链、零私人路径或密钥泄露（归属 `A06`）。
- **可写范围与前置依赖**：
  - 无前置依赖，基线 `develop` @ `a49d3cf0`。
  - 可写文件边界：
    - 修改：`docs/guide/windows-desktop.md`、`docs/guide/macos-desktop.md`、`docs/guide/macos-signing-release.md`、`docs/guide/releases.md`、`help/content/getting-started/install.md`、`help/content/en/getting-started/install.md`、`help/content/reference/cli.md`、`help/content/en/reference/cli.md`、`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`README.md`、`README.en.md`、`desktop/README.md`、`docs/archives/README.md`（如需）；
    - 归档迁移：`docs/intent/20261223-macos-persistent-codesigning.md` → `docs/archives/intent/20261223-macos-persistent-codesigning.md`，`docs/plan/20261223-macos-persistent-codesigning.md` → `docs/archives/plan/20261223-macos-persistent-codesigning.md`（遵循 `docs/archives/README.md`，保持归档正文与原样）；
    - 本任务文档。
    - 禁止触碰：任何代码/脚本/配置/CI/`Makefile`/`RELEASE*.md`/其他 `docs/{intent,plan,task,verification,design}` 历史记录。
- **实施步骤与对齐契约（务必与 T03 保持 100% 一致）**：
  1. **统一命令口径**：
     - 开发：`make desktop-dev`（移除所有 `desktop-tauri-*` 与 `edition=tauri` 写法）；
     - 打包/冒烟/重启：`make desktop-build`、`make desktop-bundle [unsigned=1]`、`make desktop-smoke`、`make desktop-restart`；
     - 本地产物目录：`dist/conflua`（Windows）、`dist/Conflua.app`（macOS）。
  2. **统一 Release 资产与更新口径（11 项全必填，零 PyWebView、零 Windows 便携 ZIP）**：
     - Windows x64：签名按用户安装 NSIS 安装包 `conflua-<ver>-windows-x64-tauri-setup.exe`（配 `.sha256`、`.sig`、`latest.json`、`latest.json.sha256`），使用 `tauri-plugin-updater` + minisign 签名校验（公钥已内置于 `desktop/tauri.conf.json`，私钥与口令托管于 GitHub Secrets）；
     - macOS `amd64`/`arm64`：`conflua-<ver>-macos-{amd64,arm64}-tauri.zip`（配 `.sha256`），使用固定自签 `.p12` 临时钥匙串签名（缺失时回退规范 `ad-hoc`）与 `desktop_update` 原地替换；
     - Android：`conflua-<ver>-android.apk`（配 `.sha256`）；
     - 简明保留「从旧版（`v0.228.0` / `v0.237.1`）升级说明」：旧版通过保留 `-tauri` 资产名与 `.sha256` 自动完成升级（Windows 便携版升级到 NSIS 安装版后旧目录原样保留并提示手动清理，`conflua.com` 换为 `conflua-cli.exe`；macOS 共享 `~/.conflua/` 核心数据完整保留，WKWebView `localStorage` 轻量前端态会重置）。
  3. 同步更新 `desktop/README.md`（修正过时描述：如 `native_dialog.rs` 已含 macOS `osascript` 对话框、`tauri.conf.json` 已启用生产 minisign `pubkey`、本地构建入口等）；
  4. 归档 `docs/{intent,plan}/20261223-macos-persistent-codesigning.md` 至 `docs/archives/{intent,plan}/`；
  5. 检查所有修改文档内的 Markdown 相对链接（零断链），确认 `help/` 站点构建（如 `cd help && corepack pnpm run build` 或检查脚本）无报错，且零私人本机路径或密钥泄露。
- **必跑检查**：
  - 扫描更新后的指南/帮助/README 确认无 `desktop-tauri-`、`edition=tauri`、旧 PyWebView 并行下载表或私人本机路径；
  - 验证全部改动文档中的相对 Markdown 链接指向真实存在文件；
  - 若 `help/` 依赖已安装，运行 `cd help && corepack pnpm run build` 确认帮助站点构建通过（如未安装则如实记录）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`，起始基线 `a49d3cf0`（频道任务 `T5`）。
- 实际变更与偏差：
  - 修改 13 份文档并收敛为纯 Tauri 2 正式版口径（全部命令收敛为 `make desktop-dev` / `make desktop-build` / `make desktop-bundle [unsigned=1]` / `make desktop-smoke` / `make desktop-restart`，本地输出目录为 `dist/conflua` 与 `dist/Conflua.app`；Release 资产收敛为 11 项必填，移除 PyWebView 并行对比表与 Windows 便携 ZIP；保留 `-tauri` 资产名、`v0.228.0` / `v0.237.1` 跨壳升级说明、`portable-migration.json` / `conflua.com` → `conflua-cli.exe` / macOS WKWebView `localStorage` 重置提示）：
    - `docs/guide/windows-desktop.md`
    - `docs/guide/macos-desktop.md`
    - `docs/guide/macos-signing-release.md`
    - `docs/guide/releases.md`（并对照 T03 已落地的 `.gitlab-ci.yml` 同步更新 GitLab Release 步骤与两条 NSIS 安装包/SHA-256 链接）
    - `help/content/getting-started/install.md`、`help/content/en/getting-started/install.md`
    - `help/content/reference/cli.md`、`help/content/en/reference/cli.md`（修正 macOS CLI 路径为 `Conflua.app/Contents/Resources/backend/conflua-cli`）
    - `help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`
    - `README.md`、`README.en.md`
    - `desktop/README.md`（补齐 `commands.rs` 的 `prepare_update_install`、`native_dialog.rs` 的 macOS `osascript`、`tray.rs` 的 `MacosAppMenu`、`tauri.conf.json` 已启用生产 minisign `pubkey` 与 `latest.json` 端点、macOS 外部签名说明及统一 `make desktop-*` 命令）
  - 归档迁移（`git mv`，保持原样正文，未改写 `docs/archives/README.md` 以与其余 94 份历史归档体例一致）：
    - `docs/intent/20261223-macos-persistent-codesigning.md` → `docs/archives/intent/20261223-macos-persistent-codesigning.md`（`9787` 字节，`0 insertions / 0 deletions`）
    - `docs/plan/20261223-macos-persistent-codesigning.md` → `docs/archives/plan/20261223-macos-persistent-codesigning.md`（`10683` 字节，`0 insertions / 0 deletions`）
  - 未触碰任何代码/脚本/配置/CI/`Makefile`/`RELEASE*.md`/其他历史 `docs/{intent,plan,task,verification,design}`；未执行 `git commit` / `git push`。
- 检查结果：
  - 禁用模式扫描（`desktop-tauri-`、`edition=tauri`、`--edition tauri`、`dist/tauri/`、私人本机绝对路径、私钥/口令片段、`14 项`、`conflua-windows-x64.zip`）：**0 命中**；人工复核全部剩余 `pywebview`/`conflua.com`/`portable` 提及，均仅限于退役说明、`v0.228.0`/`v0.237.1` 跨壳升级迁移说明、`host/update/` 保留接口或防回归禁止导入列表。
  - 相对 Markdown 链接校验（覆盖全部 13 份修改文档，跳过围栏代码块）：**47 条相对链接，0 断链**。
  - 归档重命名校验：`git diff --cached --stat` 确认两份文件为纯重命名（`2 files changed, 0 insertions(+), 0 deletions(-)`）。
  - 空白与格式：`git diff --check -- docs/guide/ help/content/ README.md README.en.md desktop/README.md docs/archives/` 退出码 `0`。
  - 帮助站点构建：`cd help && corepack pnpm run build` 退出码 `0`（VitePress `v1.6.4`，`build complete in 11.97s`；仅有 VitePress 既有的 chunk > 500 kB 提示，无错误或断链告警）。
  - 与 T03 实装核对：已只读复核 `Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml` 与 `scripts/release.py`（`expected_release_asset_names` 行 212、Windows `--bundle --skip-web-build` 行 151、`release.needs: [build-windows-tauri, build-macos-tauri]` 行 390），文档口径 100% 一致。
- 风险与阻塞：无阻塞。两份 `git mv` 归档迁移当前处于暂存区（staged rename），其余 13 份修改文档与本任务文档位于工作区，待主责统一审查与授权提交。
