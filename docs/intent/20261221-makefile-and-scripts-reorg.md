# Intent / 意图：makefile-and-scripts-reorg

最后修改时间: 2026-12-21 10:10:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 随着桌面打包、重启、Go Gate/Portal、Android 与本机 CLI 工具入口增多，现有 `Makefile`（21 个平铺 target）和 `scripts/`（混合短横线/下划线命名、构建命令在 `Makefile` 与重启脚本重复维护、缺少 `scripts/` 的 `mypy` 门禁）出现职责重叠和命名歧义：
  - `make binary` 未标明子系统归属，与 `gate-build`、`portal-build`、`android-build` 风格不一致；
  - `make desktop`（源码启动桌面）游离于桌面子系统命令族之外；
  - `make skill` / `scripts/refresh_plugin.py` 已被 Conflua 启动自动同步（`plugin_sync.py`）覆盖，保留价值有限；
  - `Makefile` 与 `scripts/rebuild-and-restart.py` 重复硬编码了前端构建和 PyInstaller 参数，存在双处事实源；
  - `build/rebuild-and-restart-conflua.{ps1,cmd}` 仍残留在本地未追踪目录中。
- 目标：重整 `Makefile` 与 `scripts/`，做到**按正交子系统分组**、**`<子系统>-<动作>` 命名对称**、**桌面构建逻辑单一事实源**、**手写 `scripts/` 全量统一 `snake_case` 并纳入 `make check` 类型门禁**，并同步更新 CI、测试与文档。

## Scope / 范围

- **纳入范围**：
  - `Makefile`：按 7 个正交域分组并分组打印 `help`；以 `desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart` 替代 `desktop` / `binary`；新增 `version` 入口；移除 `skill`；`check` 补齐对维护态 `scripts/` 的 `mypy` 检查。
  - `scripts/`：
    - `binary.py` → `desktop_build.py`（升级为桌面构建 + 校验 + 冒烟 + 归档 + 版本检查的唯一事实源，新增 `--build` 与 `build_desktop_package()`）；
    - `rebuild-and-restart.py` → `desktop_restart.py`（专注进程停止、`--detach` 脱离拉起与重启，直接复用 `desktop_build.py` 构建流程，零重复命令）；
    - `version-calc.py` → `version_calc.py`（统一 `snake_case`）；
    - 移除 `refresh_plugin.py`；
    - 保持 `android_run.py`、`install_cli.py`、`uninstall.py` 独立正交；
    - 保持 vendored `agent.py`、`test_agent.py` 原位原样不动。
  - `pyproject.toml`：`tool.mypy.mypy_path` 增加 `"scripts"`，支持 `mypy` 校验手写维护脚本。
  - CI、测试与活跃文档同步更新：`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`、`tests/unit/packaging/`、`README.md`、`README.en.md`、`docs/guide/releases.md`、`docs/guide/tsid-primary-keys.md`、`help/content/`、`.agents/skills/orbit-build-deploy/SKILL.md`。
  - 清理本地遗留未追踪文件 `build/rebuild-and-restart-conflua.{ps1,cmd,log}`。
- **明确不纳入**：
  - 不修改 vendored `scripts/agent.py` 与 `scripts/test_agent.py`。
  - 不修改历史归档文档（`docs/archives/`、`docs/design/`、`docs/intent|plan|task|verification/` 历史记录、`RELEASE*.md`）。
  - 不改变现有桌面、Gate、Portal、Android 的产物格式或运行时业务行为。

## Acceptance criteria / 验收标准

- A01：`Makefile` 的发行子系统入口统一 `<子系统>-<动作>` 风格：`desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart`、`gate-test` / `gate-build` / `portal-build`、`android-deps` / `android-sync` / `android-test` / `android-build` / `android-install`，移除 `binary`、`desktop`、`skill`；`make help` 按职责域分组输出且无副作用。
- A02：`scripts/` 除 vendored `agent.py` / `test_agent.py` 外全部统一为 `snake_case`（`desktop_build.py`、`desktop_restart.py`、`android_run.py`、`version_calc.py`、`install_cli.py`、`uninstall.py`），移除 `refresh_plugin.py`、`binary.py`、`rebuild-and-restart.py`、`version-calc.py` 及本地 `build/rebuild-and-restart-conflua.{ps1,cmd}`；桌面构建命令仅在 `scripts/desktop_build.py` 维护一份。
- A03：`make check` 纳入全部 6 个手写维护脚本的 `mypy` 严格检查，`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml` 与所有活跃文档引用同步对齐，全量 `mypy`、`ruff`、`pytest`（含打包脚本测试）全部通过。

## Workload and decomposition / 工作量与拆分

- 改动集中于构建入口、维护脚本、CI、单测与文档引用，紧密联动且范围清晰，由主会话一次性完成并验证，不拆分子任务。

## Questions and decisions / 未决问题与决定

- D01（频道 `0SK6ASA2M019W` `seq: 35`）：桌面打包与 Gate/Portal/Android 命名风格对齐，去掉无子系统前缀的 `binary`，统一使用 `desktop-*`。
- D02（频道 `0SK6ASA2M019W` `seq: 37`）：移除 `make skill` / `scripts/refresh_plugin.py`（已被启动自动同步覆盖）；源码启动桌面端 `make desktop` 统一改为 `make desktop-dev` 归入 `desktop-*` 族。

## Risks and review / 风险与审查记录

- 剩余风险：`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 切换至 `make desktop-build` / `make desktop-smoke` / `scripts/desktop_build.py --check-version`，需在下次推送分支触发 CI 时实机复核 Windows + macOS 三端 runner。
- 授权来源：频道 `0SK6ASA2M019W` `seq: 33`（发起评估）、`seq: 35`（要求 4/5/6 风格统一）、`seq: 37`（拍板移除 `make skill` 并将 `make desktop` 统一为 `desktop-*`）。
