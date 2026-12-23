# Task / 子任务 T06：ci-release-publish

最后修改时间: 2026-12-24 01:33:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)（`A07`）
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-2`）
  - 对应频道任务：`T7`（`0SMA1ZR1G0EDW`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 在 `T05` 本地独立验收通过后，完成规范提交与推送 GitHub、核验远端 6 平台 `Build desktop` CI 全绿（遇错定位修复并重推直至全绿）、使用 `scripts/version_calc.py` / `scripts/release.py` 刷新版本与变更日志并打 tag 推送触发正式构建、核验全部 Release 资产齐备后将 GitHub Draft Release 转正发布。
  - 对应意图验收标准：`A07`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T05`（`T6` / `0SM9X1Q8M0EJD`）。
  - **可写文件边界**：
    - 版本与变更记录：`src/conflua/__init__.py`、`agent.json`、`plugins/conflua/{.antigravity-plugin,.codex-plugin,.claude-plugin}/plugin.json`、`mobile/android/app/build.gradle`、`desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`、`RELEASE.md`、`RELEASE.en.md`
    - 本任务记录与验证文档追加：`docs/task/20261223-tauri-transition-and-macos-signing/T06-ci-release-publish.md`、`docs/verification/20261223-tauri-transition-and-macos-signing.md`
    - 若远端 CI 检出缺陷：按实际根因修复对应源码/配置/工作流并复跑本地门禁后再提交重推。
  - **共享约束**：遵循 `/commit` Skill 规范暂存与提交；严禁将未忽略的 `.p12`/`.env.*`/临时构建产物纳入暂存区；Draft Release 仅在全部预期平台资产与 `.sha256` 齐备、中英 Release Notes 校验通过（<= 2000 字符）后转正。
- **实施步骤与检查入口**：
  1. **规范提交与推送 `conflua/tauri`（验证 PR CI）**：
     - 核对 `git status --short` 与 `T05` 验收通过结论，按 `/commit` 规范暂存提交到 `conflua/tauri` 并推送 `github conflua/tauri`（触发面向 `develop` 的 PR CI `Build desktop` 6 平台构建：Windows PyWebView / Windows Tauri / macOS amd64 & arm64 PyWebView / macOS amd64 & arm64 Tauri）。
     - 持续跟踪远端 GitHub Actions Run 状态；若任一平台构建或冒烟失败，读取失败日志定位根因、修复并重跑本地门禁、提交推送直至全绿。
  2. **合回 `develop`、刷新版本、更新变更记录与打 Tag 推 GitHub**：
     - 将已通过 PR CI 的 `conflua/tauri` 合回主仓 `develop` 分支（用户明确指示 `gitee` 不用管）；
     - 参考历史发版提交（如 `v0.228.0` / `7a3cacff`），补齐 `RELEASE.md` 与 `RELEASE.en.md` 的本次过渡发版记录；
     - 运行 `uv run --locked --no-sync python scripts/version_calc.py` 预览推导版本，并运行 `scripts/release.py github draft --no-dry-run`（创建 `chore(release): bump version to vX.Y.Z` 提交与 annotated tag `vX.Y.Z`）；
     - 仅推送 `develop` 与 `vX.Y.Z` tag 到 `github`（不推 `gitee`）。
  3. **跟踪 Tag 流水线并将 Draft Release 转正**：
     - 等待 `Build desktop` 与 `Build Android` 全部构建及上传 Draft Release 作业完成且全绿；
     - 核验 Draft Release 资产清单（全部 14 项核心资产：Windows PyWebView/Tauri ZIP、macOS amd64/arm64 PyWebView/Tauri ZIP、Android APK 及各自 `.sha256`）与精简中英 Release Notes（<= 2000 字符）；
     - 调用 `scripts/release.py github release --no-dry-run`（或 GitHub API / `gh release edit --draft=false`）将 GitHub Release 转正，并把最终 tag、CI Run URL、Release URL 记入本任务与验证文档。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-tauri` worktree（分支 `conflua/tauri`）与主仓 `develop` 分支，基线 `2e7bdc0d`。
- 实际变更与偏差：
  - 按 `/commit` 规范拆分提交至 `conflua/tauri`：`60782880`（跨壳更新）、`dfc811ef`（macOS 原生弹窗/菜单与外链路由）、`592ad93c`（macOS `.p12` 签名链、版本同步与 CI/文档）；推送至 `github/conflua/tauri` 并创建 Draft PR #3（`https://github.com/leoninew/conflua/pull/3`）。
  - 首轮 PR CI（Run `51368378281`）检出 3 项跨平台问题，已修复提交 `27c98511`（`desktop/src/{native_dialog,messages,geometry/debouncer}.rs` 与 `tests/unit/bootstrap/desktop/host/test_update.py`）并推送重跑；二轮 PR CI（`Help Pages` Run `51372616074` + `Build desktop` Run `51372616020`）全部 6 平台通过，且已核验 macOS 四路均通过 GitHub Secrets `.p12`（`Conflua Code Signing`）强制签名、严格校验与临时证书清理。
  - 将 `conflua/tauri`（`27c98511`）快进合入 `develop`（PR #3 自动标记为 `MERGED`）；更新 `RELEASE.md` 与 `RELEASE.en.md`（2026-12-22 与 2026-12-23 条目）；运行 `scripts/release.py github draft --no-dry-run` 自动同步全部 9 份版本清单（含 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}`）至 `0.237.1`（`android_version_code: 237001`），创建提交 `db301889` 与 annotated tag `v0.237.1`，仅推送至 `github`（按用户指示跳过 `gitee`）。
  - 跟踪 `v0.237.1` 正式发版流水线全部成功并上传 Draft Release：`Build Android` Run `51382718019`、`Build desktop` Run `51382718042`、`Help Pages` Run `51382717617`。
  - 核验 `v0.237.1` Draft Release 全部 14/14 核心资产齐备且双语 Release Notes 为 1755 字符（<= 2000 上限），执行 `scripts/release.py github release --tag v0.237.1 --title "Conflua v0.237.1" --notes-file ... --no-dry-run` 完成转正发布。
- 检查结果：
  - 本地复检：`uv run --locked --no-sync mypy --platform win32 src tests`（534 files 通过）、`ruff check/format`、`pytest tests/unit/bootstrap/desktop/host/test_update.py`（28 passed）、`cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`（45 passed）。
  - 远端 PR #3 CI：
    - `Help Pages`：https://github.com/leoninew/conflua/actions/runs/51372616074 （`success`）
    - `Build desktop`：https://github.com/leoninew/conflua/actions/runs/51372616020 （6/6 `success`）
  - 远端 `v0.237.1` 正式构建与发布：
    - `Build Android`：https://github.com/leoninew/conflua/actions/runs/51382718019 （`success`）
    - `Build desktop`：https://github.com/leoninew/conflua/actions/runs/51382718042 （6/6 + Draft Release 上传 `success`）
    - `Help Pages`：https://github.com/leoninew/conflua/actions/runs/51382717617 （`success`）
    - 已发布 GitHub Release（`draft: false`，`/releases/latest` 14/14 资产在线）：https://github.com/leoninew/conflua/releases/tag/v0.237.1
- 风险与阻塞：无阻塞；GitHub `macos-15` ARM64 托管机在本时段偶发 15 分钟排队超时，通过 `--failed` 重跑顺利获取机器并完成构建。
