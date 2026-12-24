# Intent / 意图：profile-debug-release

最后修改时间: 2026-12-24 17:41:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 仓库内长期并存两套环境与构建原语：Python 后端、Web Vite 与 `Makefile` 使用 `profile=dev|prod`（对应 `.env.dev` / `.env.prod`），而 Android Gradle、Rust Cargo 与桌面/移动构建体系使用 `debug|release`（`Makefile` 与 `scripts/android_run.py` 因此不得不额外维护 `variant` 映射层）。
- 目标：将全仓 `profile` 原语统一改为 `debug` / `release`（`dev` → `debug`、`prod` → `release`），消除 Android `variant` 冗余参数，使后端配置、前端 Vite、桌面签名打包、Android 构建与发布脚本使用同一套原语。
- 约束：采用零兼容一次性切换，不保留 `dev`/`prod` 别名回退；严禁将本机 `.env.*` 或任何密钥/个人路径提交到 Git。

## Scope / 范围

- **纳入范围**：
  - Python 后端运行配置默认 `profile`（`prod` → `release`）与 `debug` 本地数据/状态目录判定（原 `== "dev"` → `== "debug"`）。
  - Web Vite 构建与开发模式（`web/package.json`：`--mode debug` / `--mode release`）。
  - `Makefile` 默认 `profile ?= debug`，删除 `variant` 参数，Android 目标统一由 `profile=debug|release` 驱动。
  - 维护脚本：`scripts/android_run.py`（移除 `--variant`/`variant` 与 `default_variant_for_profile()`，强校验 `profile in {"debug", "release"}`）、`scripts/desktop_build.py`（Windows/macOS 签名配置默认读取 `.env.release`）、`scripts/release.py`（默认 env 文件改为 `.env.release`）。
  - 配置模板（`.env.example`）、工程指南（`desktop/README.md`、`mobile/README.md`、`docs/guide/` 相关指南）及全部对应单元测试。
  - 未入库环境同步：本机仓库根 `.env.dev` → `.env.debug`、`.env.prod` → `.env.release` 重命名，以及外部知识库（Obsidian）下 `windows/`、`macos/`、`android/` 凭据说明文档中的 `.env.dev`/`.env.prod` 与 `profile` 引用同步。
- **明确不纳入范围**：
  - `src/conflua/bootstrap/paths.py` 中冻结桌面态内部使用的 `profile="app"`（读取 `~/.conflua/.env`）保持不变。
  - `load_settings()` 仍允许传入自定义 profile 名称（如单测中的 `qa`），不收窄通用配置文件加载能力。
  - 历史归档与既有 `/flow` 文档（`docs/archives/`、既有 `docs/{intent,plan,task,verification}/`、`RELEASE*.md`）以及 `Dockerfile` / `Dockerfile.cn`（本身未硬编码 `CONFLUA_PROFILE`）不回改。

## Acceptance criteria / 验收标准

- **A01（后端运行时原语归一）**：`CONFLUA_PROFILE` 未设置时默认 `"release"`（读取 `.env.release`）；`http.py`、`preferences.py`、`ui_order.py`、`remote_access.py`、`desktop/host/server.py`、`desktop/host/startup.py` 均仅在 `profile == "debug"` 时走仓库 `data/` 目录；`profile="app"` 与自定义 profile 行为保持正常；无任何 `dev`/`prod` 兼容分支。
- **A02（Android 移除 `variant` 并统一由 `profile` 驱动）**：`Makefile` 与 `scripts/android_run.py` 完全移除 `variant` / `--variant`；`make android-build` 默认 `profile=debug`、`make android-build profile=release` 构建 Release APK，仅接受 `debug` / `release` 两个合法值。
- **A03（桌面、发布脚本与 Web 模式归一）**：`scripts/desktop_build.py`（Windows / macOS 签名加载）与 `scripts/release.py` 默认读取 `.env.release`；`web/package.json` 使用 `vite --mode debug` 与 `vite build --mode release`；`Makefile` 的 `profile ?= debug` 及 `make help` / `make -n` 展开正确。
- **A04（文档、本机环境与外部知识库同步）**：`.env.example`、`desktop/README.md`、`mobile/README.md` 及 `docs/guide/` 活动指南无旧 `profile=dev/prod`、`.env.dev/.env.prod`、`variant=` 残留；本机 `.env.debug` / `.env.release` 就位且 `load_settings(profile="release")` 与 `resolve_windows_signing_config()` 通过实测；外部知识库（Obsidian）凭据说明同步更新。
- **A05（质量门禁与全量测试通过）**：Python `mypy`、`ruff check`/`format`、`pytest`、Web `typecheck`/`lint`/`format`/`test`/`build` 与 `git diff --check` 全部通过，无新增告警。
- **A06（安全与零泄露）**：工作区零未忽略私钥/口令文件，提交范围内零个人本机绝对路径与凭据泄露。

## Workload and decomposition / 工作量与拆分

- 涉及后端运行时、构建脚本/Makefile/Web、文档与外部环境同步三个职责清晰且文件零重叠的模块，并需独立审查验收，拆分为 3 个并行实施子任务（`T01`–`T03`）与 1 个独立验收子任务（`T04`），在 Conflua 频道建立对应任务 DAG。

## Questions and decisions / 未决问题与决定

- **D01（零兼容策略）**：不保留 `dev`/`prod` 兼容别名，一步切净为 `debug`/`release`（用户于 `seq: 44` 确认）。
- **D02（Android `variant` 处置）**：采纳方案 B，彻底移除 `Makefile` 与 `scripts/android_run.py` 的 `variant` / `--variant` 参数，统一使用 `profile=debug|release`（用户于 `seq: 44` 确认）。
- **D03（本机与外部知识库同步）**：同步重命名本机 `.env.dev` → `.env.debug`、`.env.prod` → `.env.release`，并同步更新外部知识库（Obsidian）中的 `.env.dev`/`.env.prod` 说明文档（用户于 `seq: 44` 确认）。

## Risks and review / 风险与审查记录

- **风险**：如外部托管环境（如 Orbit / 自建服务器）此前显式配置过 `CONFLUA_PROFILE=prod`，切换后虽不会误进 `debug` 分支，但需同步改为 `release` 或移除以保持一致；协作机器（如 macOS）本地的 `.env.dev`/`.env.prod` 需同步重命名。
- **授权来源**：频道 `0SMG40XT00AQH`，用户于 `seq: 42` 要求先分析清楚、于 `seq: 44` 确认全部 3 项决策并授权通过 `/conflua:flow` 完成记录与任务拆分。
