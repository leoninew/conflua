# Task / 子任务 T02：build-scripts-web-and-makefile

最后修改时间: 2026-12-24 17:41:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261224-profile-debug-release.md](../../intent/20261224-profile-debug-release.md)、[20261224-profile-debug-release.md](../../plan/20261224-profile-debug-release.md)（修订 1），对应频道任务 `T3`。
- 交付目标与验收：统一 `Makefile`、构建/发布脚本与 Web Vite 模式至 `debug`/`release`，彻底移除 Android `variant` 参数并强校验 Android `profile`；满足 `A02`、`A03`、`A05`。
- 可写范围与前置依赖：无前置依赖。可写文件限定于：
  - `Makefile`
  - `web/package.json`
  - `scripts/{android_run,desktop_build,release}.py`
  - `tests/unit/packaging/{test_android_run,test_desktop_build,test_desktop_restart,test_release}.py`
  - 本任务文档。
- 实施步骤与检查入口：
  1. `Makefile`：`profile ?= debug`，移除 `variant` 定义及 `--variant` 传递，更新 `help` 说明。
  2. `scripts/android_run.py`：移除 `--variant` / `variant` 参数与 `default_variant_for_profile()`，新增 `normalize_android_profile()` 校验 `debug` / `release` 枚举，`--profile` 默认 `"debug"`。
  3. `scripts/desktop_build.py` 与 `scripts/release.py`：默认 `profile="release"` / `DEFAULT_ENV_FILE = REPO_ROOT / ".env.release"`，更新日志与错误提示文案。
  4. `web/package.json`：`vite --mode debug` / `vite build --mode release`。
  5. 迁移 4 份打包单测至 `debug`/`release`（遵循 `testing-policy`，不新增旧原语或已删参数的反向测试）；运行 `mypy`、`ruff`、`pytest tests/unit/packaging`、Web `typecheck`/`lint`/`format`/`test`/`build` 以及 `make help` / `make -n`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，基线 `a1ea9bfe`。
- 实际变更与偏差：无偏差，全部按计划完成：
  - `Makefile`：`profile ?= debug`，彻底移除 `variant` 变量及 `--variant` 透传，更新 `help` 说明。
  - `web/package.json`：`dev` 改为 `vite --mode debug`，`build` 改为 `vue-tsc --build && vite build --mode release`。
  - `scripts/android_run.py`：移除 `default_variant_for_profile()`、`variant` 参数及 `--variant` CLI 选项，新增 `normalize_android_profile()` 校验 `debug`/`release` 枚举，默认 `--profile debug`。
  - `scripts/desktop_build.py`：Windows/macOS 签名函数默认 `profile="release"`，更新 `describe_windows_signing_config()` 提示为 `.env.release`。
  - `scripts/release.py`：`DEFAULT_ENV_FILE = REPO_ROOT / ".env.release"`，更新报错文案。
  - `tests/unit/packaging/{test_android_run,test_desktop_build,test_desktop_restart,test_release}.py`：迁移为 `debug`/`release` 与 `.env.debug`/`.env.release`（删除已失效的 `variant` 断言，不新增旧原语反向测试）。
- 检查结果：
  - `mypy`（含维护脚本 + `scripts/release.py`）与 `ruff check`/`format --check`：全部通过。
  - `pytest tests/unit/packaging` 与相关单测（清理反向测试后复跑 `190 passed`）；此前全量 `pytest tests/unit scripts/test_agent.py` 全绿通过。
  - `web`：`pnpm run typecheck`、`lint`、`format`、`test`（`184` 文件 / `1184 passed`）、`build`（`vite build --mode release`）全部通过。
  - `make help` 与 `make -n`（`web`/`webapi`/`desktop`/`migrate`/`android-test`/`android-build`/`android-install` 含默认 `debug` 与 `profile=release`）：输出正确且无 `--variant`。
- 风险与阻塞：无。
