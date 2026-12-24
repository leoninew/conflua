# Plan / 计划：pure-tauri-release

最后修改时间: 2026-12-24 08:53:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261224-pure-tauri-release.md](../intent/20261224-pure-tauri-release.md)（`Accepted`，验收 `A01`–`A06`）。
- 工作区与基线：主工作区仓库根目录，分支 `develop`，起始基线 `a49d3cf0`（已发布过渡版 `v0.237.1`）。
- 主责前置已落地事项：
  - 已复核 `channel_worktree_removal_preview` 并清理旧 worktree 频道 `1223 tauri`（`0SM9J77GR0F3T`）、`conflua-tauri` worktree 目录与本地 `conflua/tauri` 分支；
  - 已生成带强口令的 Tauri updater minisign 密钥对并通过签名自测，加密私钥与说明已备份至外部知识库，已录入 GitHub Secrets（`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`），已将公钥写入 `desktop/tauri.conf.json` 的 `plugins.updater.pubkey`。

## Technical decisions / 技术设计与决策

- **C01（零兼容清零与目录布局收敛）**：
  - 彻底删除 `src/conflua/bootstrap/desktop/pywebview/`、`src/conflua/desktop.py`、`packaging/pywebview/`、`web/src/services/shell/pywebviewAdapter.ts`、`pyproject.toml` 中的 `desktop` 可选依赖（同步 `uv.lock`）及对应 PyWebView 测试。
  - `Makefile` 直接收回 `desktop-dev` / `desktop-build` / `desktop-bundle` / `desktop-smoke` / `desktop-restart` 给 Tauri，彻底移除 `desktop-tauri-*` 旧别名与 `edition` 变量。
  - `scripts/desktop_build.py` 与 `scripts/desktop_restart.py` 移除 `--edition`、PyWebView 构建、`conflua.com` 编译与共享 PYZ 分支；本地打包目录收敛为 `dist/conflua`（Windows）与 `dist/Conflua.app`（macOS），**同时严格保留 Release 产物名中的 `-tauri` 后缀与 `.sha256`**。
- **C02（11 项全必填 Release 资产契约与 `v0.237.1` 升级不断链）**：
  - GitHub Release 取消所有 PyWebView ZIP 与 Windows 便携 ZIP，资产收敛为 **11 项必填**：
    - Windows x64（5 项）：`conflua-<ver>-windows-x64-tauri-setup.exe`、`.sha256`、`.sig`、`latest.json`、`latest.json.sha256`；
    - macOS amd64（2 项）：`conflua-<ver>-macos-amd64-tauri.zip`、`.sha256`；
    - macOS arm64（2 项）：`conflua-<ver>-macos-arm64-tauri.zip`、`.sha256`；
    - Android（2 项，由 `build-android.yml` 产出，本轮不动 `mobile/`）：`conflua-<ver>-android.apk`、`.sha256`。
  - `v0.237.1` PyWebView 与便携 Tauri ZIP 在检测到新 Release 无旧资产时，Windows 优先命中 `conflua-<ver>-windows-x64-tauri-setup.exe` + `.sha256` 完成 NSIS 桥接安装，macOS 命中 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256` 完成 `.app` 原地替换，升级链完整不断链。
  - `scripts/release.py` 的 `expected_release_asset_names()` 同步更新为上述 11 项；`.gitlab-ci.yml` 同步切换至 Tauri NSIS/目录打包契约。
- **C03（`desktop_update` 精简边界）**：
  - `src/conflua/bootstrap/desktop/host/update/` 移除 `ShellEdition="pywebview"` 轨道及不再发布的 Windows 便携 ZIP 原地替换/NSIS 桥接脚本（`apply-update-*.ps1`、`bridge-install-*.ps1` 等），专注维护 macOS Tauri `Conflua.app` 原地替换（匹配 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256`）；
  - 保留 `portable-migration.json` 读取与消除接口（`read_portable_migration_marker`、`dismiss_portable_migration_marker`、`detect_current_install_dir` 与 `/local/desktop/shell`、`DELETE /local/desktop/shell/portable-migration`），确保从 `v0.237.1` 便携版升级至 NSIS 安装版的用户首次启动仍能看到旧便携目录手动清理提示；
  - Windows 安装版运行于 `updaterMode="tauri"`（由 `desktop/src/updater.rs` 通过非空 `pubkey` + `uninstall.exe` 自动判定），完全走 `tauri-plugin-updater` + `latest.json` + minisign 验签，sidecar 零 GitHub 外联；Windows 本地开发态（无 `uninstall.exe`）走 `bridge` 时 `detect_desktop_target()` 返回 `None`，不报错且不影响 `/local/desktop/shell` 冒烟。
- **C04（前端与 `web/index.html` 纯 Tauri 化）**：
  - `web/index.html` 首屏主题防闪烁脚本将 `Boolean(window.pywebview)` 改为 `Boolean(window.__confluaDesktopShell)`；
  - `shellKind.ts`、`desktopBridge.ts` 仅识别 `window.__confluaDesktopShell`，移除 `pywebviewAdapter.ts`、`pywebview` 与 `pywebviewready`；`desktopExit.ts`、`desktopPathPicker.ts`、`desktopUpdate.ts` 将 `PyWebView*` 类型与内部函数统一改名为 `Desktop*` 语义名称（对外导出函数签名不变）；
  - 18 份 `web/tests/` 单测全部迁至 Tauri `window.__confluaDesktopShell` 与 Tauri bridge/fetch 契约。
- **C05（CI 门禁迁移与签名硬门禁）**：
  - `.github/workflows/build-desktop.yml` 删除 PyWebView `build` job（3 平台），将完整 `make check` 与 `make test` 迁入保留的 `build-windows-tauri`（`windows-latest`）与 `build-macos-tauri`（`macos-15-intel`、`macos-15`），保持三平台完整 Python + Web + Rust 门禁覆盖；
  - `build-windows-tauri` 运行 `make desktop-build` + `make desktop-smoke` 验证目录布局、CLI/MCP 与 sidecar 握手，再执行签名 NSIS 打包（`scripts/desktop_build.py --bundle --skip-web-build`）与 `validate_updater_manifest(latest.json)` 校验；当 `RELEASE_TAG != ''` 且缺少 `TAURI_SIGNING_PRIVATE_KEY` 时直接失败（Fail-Fast），非发布 PR/分支缺 Secret 时允许跳过签名步骤（或执行 `--unsigned-bundle`）不破外部 fork PR；
  - `release` job `needs: [build-windows-tauri, build-macos-tauri]`，强制校验并上传 9 项桌面资产（Windows NSIS `.exe`/`.sha256`/`.sig` + `latest.json`/`.sha256` 与 macOS `amd64`/`arm64` `-tauri.zip`/`.sha256`），保持 Draft 发布门禁；
  - macOS 继续沿用已配置的固定自签 `.p12` Secrets（`MACOS_SIGNING_CERT_P12_BASE64` / `MACOS_SIGNING_CERT_PASSWORD` / `MACOS_CODESIGN_IDENTITY`）与 `if: always()` 清理。
- **C06（文档收敛与过时草案归档）**：
  - 同步更新 `docs/guide/{windows-desktop,macos-desktop,macos-signing-release,releases}.md`、`help/content/{,en/}{getting-started/install,reference/cli,reference/settings-updates}.md`、`README.md`、`README.en.md`、`desktop/README.md`；
  - 将已过时草案 `docs/intent/20261223-macos-persistent-codesigning.md` 与 `docs/plan/20261223-macos-persistent-codesigning.md` 归档至 `docs/archives/intent/` 与 `docs/archives/plan/`（保持原文不改写，遵循 `docs/archives/README.md`）。

## Implementation steps / 实施步骤

1. **前置准备（主责已完成）**：清理旧 worktree 频道 `1223 tauri`，生成 minisign 密钥对并备份至外部知识库，写入 GitHub Secrets，将公钥写入 `desktop/tauri.conf.json`，建立 `/flow` 文档与频道任务 DAG。
2. **第一波并行开发（`T01`、`T02`、`T03`、`T04` 同时推进，文件零重叠）**：
   - `T01`（`后端开发`）：清理后端 PyWebView 代码/依赖/测试，更新 `pyproject.toml` 与 `uv.lock`，精简 `host/` 与 `host/update/`；
   - `T02`（`前端开发`）：清理前端 PyWebView 代码与 `web/index.html`，迁移全部 `web/tests/` 并通过 Web 全量门禁与构建；
   - `T03`（`构建发布`）：删除 `packaging/pywebview/`，收敛 `Makefile`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`、`scripts/release.py`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml` 及 packaging 单测；
   - `T04`（`文档开发`）：更新全部指南、中英帮助文档与 README，归档 `20261223-macos-persistent-codesigning.md` 过时草案。
3. **主责合流审查与全仓自检**：审查 `T01`–`T04` 真实 diff，必要时顺手修复跨线胶水细节，统一运行全仓 `make check`、`make test`、macOS `make desktop-build` + `make desktop-smoke` 与残留扫描。
4. **独立验收收口（`T05`，`验收`）**：对照 `A01`–`A06` 独立审查 diff、复跑门禁与实测验证，产出 `docs/verification/20261224-pure-tauri-release.md` 并向用户汇报，等待提交与发版授权。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录为主工作区仓库根目录（分支 `develop`，基线 `a49d3cf0`）；用户于 2026-12-24 在频道 `1224 pure-tauri`（`0SMDYGNJM0E67`）`seq: 4` 采纳全部推荐方案并授权拉起并行开发与验收团队。父任务 `T1`（`产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`后端开发`） | [T01-backend-pywebview-retirement](../task/20261224-pure-tauri-release/T01-backend-pywebview-retirement.md) | 无 | 后端与 `pyproject.toml`/`uv.lock` 清零 PyWebView、`host/update` 精简与 Python 单测；`A01`、`A03`、`A05` |
| T02 | `T3`（`前端开发`） | [T02-frontend-pywebview-retirement](../task/20261224-pure-tauri-release/T02-frontend-pywebview-retirement.md) | 无 | 前端与 `web/index.html` 清零 PyWebView、18 份 `web/tests/` 迁移与 Web 全量门禁；`A01`、`A05` |
| T03 | `T4`（`构建发布`） | [T03-build-ci-release-convergence](../task/20261224-pure-tauri-release/T03-build-ci-release-convergence.md) | 无 | 删 `packaging/pywebview/`、Makefile/脚本/CI/GitLab/release.py 收敛与 packaging 单测；`A01`、`A03`、`A04`、`A05` |
| T04 | `T5`（`文档开发`） | [T04-docs-and-draft-archives](../task/20261224-pure-tauri-release/T04-docs-and-draft-archives.md) | 无 | 指南/帮助/README 收敛与 `20261223-macos-persistent-codesigning.md` 草案归档；`A06` |
| T05 | `T6`（`验收`） | [T05-pure-tauri-acceptance](../task/20261224-pure-tauri-release/T05-pure-tauri-acceptance.md) | `T2`、`T3`、`T4`、`T5` | 全仓 diff 审计、门禁复跑、macOS 打包冒烟、跨壳升级契约与零泄露验收；`A01`–`A06` |

- **文件边界与集成责任**：
  - `T01` 仅修改 `src/conflua/bootstrap/desktop/**`、`src/conflua/desktop.py`、`src/conflua/bootstrap/remote_access.py`、`pyproject.toml`、`uv.lock`、`tests/unit/bootstrap/**`、`tests/unit/interfaces/test_agent_setup_routes.py`、`tests/unit/packaging/test_desktop_entrypoint.py`（删除）及 `T01` 任务文档。
  - `T02` 仅修改 `web/**` 及 `T02` 任务文档。
  - `T03` 仅修改 `packaging/**`、`Makefile`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`、`scripts/release.py`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`、`tests/unit/packaging/{test_desktop_build,test_desktop_restart,test_release}.py` 及 `T03` 任务文档。
  - `T04` 仅修改 `docs/guide/**`、`help/content/**`、`README.md`、`README.en.md`、`desktop/README.md`、`docs/archives/**`、删除迁移后的 `docs/{intent,plan}/20261223-macos-persistent-codesigning.md` 及 `T04` 任务文档。
  - `desktop/tauri.conf.json` 已由主责写入生产公钥，四条开发线**禁止覆写或清空** `desktop/tauri.conf.json`；`mobile/` 全程禁止触碰。

## Checks and review / 检查与审查记录

- 质量门禁入口：`make check`、`make test`、`cd web && corepack pnpm build`、`git diff --check`、macOS `make desktop-build` & `make desktop-smoke`、`make -n desktop-restart`、YAML 与脚本导入校验、全仓 PyWebView 残留与敏感信息零泄露扫描。
- Windows NSIS 构建与实机签名验签受限于本机 macOS arm64 环境，待本地验收收口并获授权推送 GitHub 后通过 `windows-latest` CI 与实机补验闭环。
