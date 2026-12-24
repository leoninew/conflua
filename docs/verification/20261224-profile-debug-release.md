# Verification / 验证：profile-debug-release

最后修改时间: 2026-12-24 17:44:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- **意图与计划对齐（二轮复验通过）**：对照 [intent](../intent/20261224-profile-debug-release.md) 与 [plan](../plan/20261224-profile-debug-release.md)（修订 1，起始基线 `a1ea9bfe`），独立审查全部 35 个已修改文件及新增 `/flow` 文档。首轮检出的 **P2（`migrations/README.md:15,24` 残留旧 `dev` 原语）** 与 **P3（`Makefile:47` `make doc` 帮助列对齐）** 已全部关闭；同时按 `testing-policy` 红线 4（用户于 `seq: 50` 确认），已清除全部针对废弃旧原语的反向断言与夹具。
- **子任务交付与集成核对**：
  - `T01`（`T2`，[T01-backend-runtime-profile.md](../task/20261224-profile-debug-release/T01-backend-runtime-profile.md)）：8 个运行时文件默认 `profile` 已切为 `"release"`、6 处本地调试目录判定已切为 `"debug"`，全仓 `src/` `.profile` 引用无漏改；保留冻结态 `profile="app"` 与自定义 profile；8 份后端单测全部同步（已按测试原则清除 `"dev"`/`.env.dev`/`.env.prod` 反向断言与夹具）。
  - `T02`（`T3`，[T02-build-scripts-web-and-makefile.md](../task/20261224-profile-debug-release/T02-build-scripts-web-and-makefile.md)）：`Makefile`（`profile ?= debug`、移除 `variant` 与 `--variant`、`Local Dev:` 帮助列对齐修复）、`scripts/android_run.py`（移除 `default_variant_for_profile()` 与 `--variant`，新增 `normalize_android_profile()` 校验合法枚举 `{"debug", "release"}`）、`scripts/desktop_build.py` / `scripts/release.py`（默认 `.env.release`）、`web/package.json`（`--mode debug` / `--mode release`）及 4 份打包单测均通过核验（已清除旧原语反向夹具与测试）。
  - `T03`（`T4`，[T03-docs-env-and-backup-sync.md](../task/20261224-profile-debug-release/T03-docs-env-and-backup-sync.md)）：`.env.example`、`desktop/README.md`、`mobile/README.md`、`migrations/README.md` 与 `docs/guide/` 6 份指南共 10 份活动文档全部同步；本机 `.env.debug`/`.env.release` 就位且实测加载正常；外部知识库（Obsidian）`conflua/{windows,macos,android}/` 4 份凭据说明零旧原语残留。
  - 历史归档与明确不纳入范围项（`docs/archives/`、既有 `/flow` 文档、`docs/design/20261112-webview-integration-assessment.md`、`RELEASE*.md`）保持未回改。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 核对 `src/` 全部 `.profile` 引用：`src/conflua/bootstrap/config.py:48` 与 `src/conflua/application/config.py:101` 默认值为 `"release"`；`http.py`、`preferences.py`、`ui_order.py`、`remote_access.py`、`desktop/host/server.py`、`desktop/host/startup.py` 6 处均切至 `"debug"`；`paths.py` 保留 `"app"`；本机实测 `load_settings()` 默认返回 `release`、`profile="debug"` 返回 `debug`，8 份后端单测全部通过且无 `dev`/`prod` 兼容分支。 |
| A02 | 通过 | 核对 `Makefile` 与 `scripts/android_run.py` 已完全移除 `variant` / `--variant` 与 `default_variant_for_profile()`，由 `normalize_android_profile()` 校验合法枚举 `{"debug", "release"}`；实测 `make -n android-build` 与 `make -n android-build profile=release` 均仅传 `--profile`；`test_android_run.py` 全部通过且符合 `testing-policy` 红线 4（无废弃原语反向测试）。 |
| A03 | 通过 | 核对 `scripts/desktop_build.py`（Windows/macOS 签名函数）与 `scripts/release.py`（`DEFAULT_ENV_FILE`）默认读取 `.env.release`；`web/package.json` 已改为 `vite --mode debug` 与 `vue-tsc --build && vite build --mode release`（且核对 `web/vite.config.ts` 与 `web/src/**` 无 `mode` 硬编码）；`make help`（二轮复核 `Local Dev:` 对齐）与 `make -n` 干跑 `web`/`webapi`/`desktop`/`migrate`/`android-*` 展开正确。 |
| A04 | 通过（二轮关闭 P2） | 二轮已修复 `migrations/README.md:15,24`（`dev` → `debug`）；全仓活动文件（含 `tests/`、`migrations/README.md`、`.env.example`、`desktop/README.md`、`mobile/README.md`、`docs/guide/`）与外部知识库（Obsidian）4 份凭据说明扫描均为 **0 命中**；本机仅存 `.env.debug`/`.env.release`/`.env.example`，实测 `load_settings(profile="release")`、`resolve_windows_signing_config()`（`signed` 模式）与 `build_android_env(..., "debug"|"release")` 均通过。 |
| A05 | 通过 | 首轮全仓门禁通过（`pytest` `1613 passed`、Web `typecheck`/`lint`/`format`/`test` `184` 文件 `1184 passed` & `vite build --mode release` 构建成功）；二轮修完文档与精简测试后复跑 `git diff --check`、`mypy`（539 源文件零问题）、`ruff check .` / `ruff format --check .`（1328 文件通过）与全部受影响单元测试（`261 passed`，仅移除 1 条旧原语反向测试，核心逻辑与前端零变动）全绿。 |
| A06 | 通过 | `git status --short` 确认本机 `.env.debug`/`.env.release` 与密钥文件均未进入跟踪；二轮自动化扫描全量 `git diff` 新增行与全部 `/flow` 文档，确认零私钥、零口令、零个人本机绝对路径泄露。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 首轮全量：`uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过：`1613 passed in 72.54s`（二轮仅移除旧原语反向测试，未改动生产逻辑）。 |
| 首轮全量：`cd web && corepack.cmd pnpm run typecheck && lint && format && test && build` | 通过：`vue-tsc`、`eslint`、`prettier` 零问题；`vitest` `184 passed (1184 tests)`；`vite build --mode release` 构建成功（7.92s；二轮未改动 `web/`）。 |
| 二轮复跑：`git diff --check`、`uv run --locked --no-sync mypy src tests migrations scripts/{android_run,desktop_build,desktop_restart,install_cli,uninstall,version_calc,release}.py`、`ruff check .`、`ruff format --check .` | 通过：`git diff --check` 退出码 0；`mypy` `539` 源文件零问题；`ruff check` 通过、`1328 files already formatted`。 |
| 二轮复跑：`uv run --locked --no-sync pytest tests/unit/packaging tests/unit/bootstrap/{test_profiles,test_preferences,test_config,test_paths,test_shell_env}.py tests/unit/interfaces/{test_ui_order,test_migrate_cli}.py tests/unit/infrastructure/remote_access/test_device_identity.py` | 通过：`261 passed in 7.27s`。 |
| 二轮复跑：`bash -lc 'make help'`（连同首轮 `make -n` 全目标干跑） | 通过：`Local Dev:` 5 行列对齐正常；`web`/`webapi`/`desktop`/`migrate`/`android-*` 命令展开与 `profile=debug|release` 一致且无 `--variant`。 |
| 本机加载实测（`load_settings`、`resolve_windows_signing_config`、`build_android_env`） | 通过：默认 `release`、`debug` 正常加载；Windows 签名命中 `signed`；Android `debug`/`release` keystore 均正常解析。 |
| 二轮全仓活动文件（含 `tests/`）+ Obsidian 残留扫描 + 敏感信息/路径泄露扫描 | 通过：活动文件旧原语命中 `0`（除 2026-11-12 历史评估文档 `docs/design/20261112-webview-integration-assessment.md` 外无任何残留）；Obsidian 4 份凭据说明旧原语命中 `0`；全量 diff 与 `/flow` 文档零私钥/口令/个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **最终验收结论**：**全部通过（`A01`–`A06` 均已满足），具备提交条件**（注意当前工作区存在部分暂存 + 部分未暂存修改，提交前需统一整理暂存区包含全部 35 个修改文件及本次 `/flow` 文档）。
- **剩余已知风险（已在 Intent 记录）**：
  - 外部托管环境（如 Orbit / 自建服务器）若此前显式配置过 `CONFLUA_PROFILE=prod`，切换后虽不会误进 `debug` 分支，仍建议同步改为 `release` 或移除。
  - 其他协作机（如 macOS）本地未跟踪的 `.env.dev` / `.env.prod` 需同步重命名为 `.env.debug` / `.env.release`。
- **待用户决策**：请确认验收结果；若认可，可授权整理暂存区并创建提交。
