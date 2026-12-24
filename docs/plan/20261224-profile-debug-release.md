# Plan / 计划：profile-debug-release

最后修改时间: 2026-12-24 17:41:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261224-profile-debug-release.md](../intent/20261224-profile-debug-release.md)（`Accepted`，验收 `A01`–`A06`）。
- 工作区与基线：主工作区仓库根目录，分支 `develop`，起始基线 `a1ea9bfe`。

## Technical decisions / 技术设计与决策

- **C01（后端运行时原语与默认值）**：
  - `src/conflua/bootstrap/config.py` 中 `CONFLUA_PROFILE` 默认值由 `"prod"` 改为 `"release"`；`src/conflua/application/config.py` 中 `AppConfig.profile` 默认值由 `"prod"` 改为 `"release"`。
  - 6 处本地调试数据根目录判断统一由 `profile == "dev"` / `profile != "dev"` 改为 `profile == "debug"` / `profile != "debug"`：`http.py`、`preferences.py`、`ui_order.py`、`remote_access.py`、`desktop/host/server.py`、`desktop/host/startup.py`。
  - 保留 `load_settings()` 对任意 profile 名称（如 `qa`）以及 `paths.py` 中冻结桌面态 `profile="app"` 的支持，不引入 `dev`/`prod` 别名映射。
- **C02（Android 去除 `variant` 并强校验 `profile`）**：
  - `Makefile` 移除 `variant` 变量，默认 `profile ?= debug`；`android-build` 与 `android-install` 仅传递 `--profile "$(profile)"`；`help` 中 `Local Dev:` 与 `Android:` 同步改为 `profile=debug` / `profile=debug|release`。
  - `scripts/android_run.py` 移除 `--variant` CLI 参数、`build_android_env(..., variant=...)` 参数与 `default_variant_for_profile()`；新增 `normalize_android_profile(profile)` 校验合法枚举 `{"debug", "release"}`；`--profile` 默认值为 `"debug"`；`apk_paths(repo_root, profile)` 直接接收 `profile`。
  - `android test` 子命令继续运行 `testDebugUnitTest`，默认 `--profile debug`；读取 `.env.<profile>` 保持 `终端环境变量 > .env.<profile>` 优先级及严格显式路径规则不变。
- **C03（桌面、发布脚本与 Web 模式归一）**：
  - `scripts/desktop_build.py` 中 `build_windows_signing_env`、`resolve_windows_signing_config`、`build_macos_signing_env`、`resolve_macos_signing_config` 的默认 `profile` 均由 `"prod"` 改为 `"release"`，日志与提示中的 `.env.prod` 同步改为 `.env.release`。
  - `scripts/release.py` 中 `DEFAULT_ENV_FILE` 改为 `REPO_ROOT / ".env.release"`，缺失 token 错误提示同步改为 `.env.release`。
  - `web/package.json` 的 `dev` / `build` 脚本分别改为 `vite --mode debug` 与 `vue-tsc --build && vite build --mode release`（已核查 `web/vite.config.ts` 与 `web/src/**` 无 `import.meta.env.MODE` 硬编码）。
- **C04（配置模板、文档与本机/外部知识库同步）**：
  - 同步更新 `.env.example`、`desktop/README.md`、`mobile/README.md`、`docs/guide/{windows-desktop,macos-signing-release,android-signing-release,android-adb,releases,tsid-primary-keys}.md`。
  - 本机未跟踪文件重命名：`.env.dev` → `.env.debug`、`.env.prod` → `.env.release`（同步核验 `.env.release` 中的 Android 与 Windows 签名配置可被 `load_settings(profile="release")` 与 `resolve_windows_signing_config()` 正常加载）。
  - 外部知识库（Obsidian）下 `conflua/{windows,macos,android}/` 凭据说明文档中的 `.env.dev`/`.env.prod` 与 `profile=dev/prod` / `variant=` 同步更新（严禁修改或泄露密钥与口令本身）。
- **C05（回退策略）**：
  - 仓库内变更完全由 Git 管理，可按提交一键回退；本机 `.env.debug`/`.env.release` 仅做文件名切换，内容不丢失，随时可反向改回。

## Implementation steps / 实施步骤

1. **T01（后端运行时与单测）**：修改 `src/conflua/` 8 个文件的默认 profile 与 `debug` 判定分支，更新对应 7 份后端单测并验证 `pytest`、`mypy`、`ruff`。
2. **T02（Makefile、构建发布脚本、Web 模式与打包单测）**：修改 `Makefile`、`web/package.json`、`scripts/{android_run,desktop_build,release}.py` 及 4 份打包单测，验证 `make help` / `make -n`、脚本 `mypy`、`pytest` 与 Web 检查。
3. **T03（模板、指南、本机 `.env` 与外部知识库同步）**：更新 `.env.example` 与 8 份指南文档，重命名本机 `.env.dev`/`.env.prod` 并实测加载，同步更新外部知识库凭据说明文档。
4. **T04（独立审查与验收）**：由 `审查` 对照 `A01`–`A06` 审查真实 diff、复跑全仓门禁、执行残留扫描与敏感信息零泄露检查，产出 `docs/verification/20261224-profile-debug-release.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录为主工作区仓库根目录（分支 `develop`，基线 `a1ea9bfe`）；用户于频道 `0SMG40XT00AQH` `seq: 44` 确认全部 3 项决策并授权记录与拆分。父任务 `T1`（`开发`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`开发`） | [T01-backend-runtime-profile.md](../task/20261224-profile-debug-release/T01-backend-runtime-profile.md) | 无 | 后端运行时 `debug`/`release` 原语切换与 7 份单测；`A01`、`A05` |
| T02 | `T3`（`开发`） | [T02-build-scripts-web-and-makefile.md](../task/20261224-profile-debug-release/T02-build-scripts-web-and-makefile.md) | 无 | `Makefile`（移除 `variant`）、`web/package.json`、3 份脚本与 4 份打包单测；`A02`、`A03`、`A05` |
| T03 | `T4`（`开发`） | [T03-docs-env-and-backup-sync.md](../task/20261224-profile-debug-release/T03-docs-env-and-backup-sync.md) | 无 | `.env.example`、8 份文档、本机 `.env.debug`/`.env.release` 重命名与外部知识库同步；`A04`、`A06` |
| T04 | `T5`（`审查`） | [T04-verification-and-review.md](../task/20261224-profile-debug-release/T04-verification-and-review.md) | `T2`、`T3`、`T4` | 独立 diff 审查、全仓门禁复跑、残留扫描与验证报告；`A01`–`A06` |

- 集成顺序与责任：`T01`、`T02`、`T03` 文件边界完全互不重叠，可由 `开发` 依次或批量实施；全部完成后运行全仓门禁并通知 `审查` 执行 `T04` 独立验收，待 `T04` 通过且获用户授权后再提交。

## Checks and review / 检查与审查记录

- 检查入口：`uv run --locked --no-sync mypy src tests migrations scripts/{android_run,desktop_build,desktop_restart,install_cli,uninstall,version_calc,release}.py`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`、`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm build`、`make help`、`make -n desktop`、`make -n android-build profile=release`、`git diff --check`，以及活动文件旧原语（`.env.dev`/`.env.prod`/`profile=dev`/`profile=prod`/`variant=`）零残留扫描。
- 审查状态：待用户确认计划后进入 Implementation 阶段。
