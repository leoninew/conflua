# Plan / 计划：GitHub Actions 打包制品的单一入口、Skill 与 MCP 交付补齐

最后修改时间: 2026-11-30 10:59:00

## Review status / 审查状态

Accepted（2026-11-30 `seq: 60` 用户授权进入 Implementation，同步接受本计划及 `T01`–`T03` 方案）

## Intent basis / 意图依据

关联 [意图文档](../intent/20261130-packaged-skill-mcp-readiness.md)（`Accepted`，`seq: 48`–`49`）。结合 `开发1` 在 `seq: 52` 的审阅意见与只读宿主证据，形成本方案修订 2：
- 消除 `conflua` 与 `conflua-gui` 双可执行文件困惑，统一为单一入口 `conflua(.exe)`；
- 将 `plugins/conflua` 与 `.agents/plugins/marketplace.json` 打入 GitHub Actions 制品并对齐版本号，在冻结态桌面启动时按宿主 CLI 报告版本检查并在缺失或低版本时同步覆盖；
- **范围裁剪**：原 `A04` 中的 `help/` 文档更新暂不纳入本次实施，由用户在另一会话重写（`A04` 保留前后端 `make check`、`make test` 与打包/隔离宿主自动验收）。

## Technical decisions / 技术设计与决策

### 1. 单一可执行入口 `conflua(.exe)`（A01）
- **统一入口分发**：通过统一入口（如 `src/conflua/cli.py` 或新增 `src/conflua/entrypoint.py`）分发：
  - 过滤 macOS Finder 传入的 `-psn_*` 进程参数后，若无业务参数（`len(args) == 0`），调用 `conflua.bootstrap.desktop.main()` 启动桌面 GUI；
  - 传入任意 CLI/MCP 参数（如 `mcp`、`--help`、`room ...`）时，调用 `conflua.interfaces.cli.main(args)` 执行 CLI / stdio MCP。
- **Windows 与 macOS 子系统选型**：
  - macOS：构建单一 `Conflua.app/Contents/MacOS/conflua`（`console=True`，`Info.plist` `CFBundleExecutable="conflua"`、`LSBackgroundOnly=False`），Finder 启动 GUI 无 Terminal 窗口，终端与 MCP 子进程原生具备完整 stdio。
  - Windows：PyInstaller windowed（`console=False`）无法保证有效的 Python `stdin`/`stdout`/fd 0/1，而现用 MCP SDK 会直接接管 fd 0/1，`AttachConsole` 亦不能替代 Python 流、fd 与管道重定向语义。因此 **优先原型采用 `console=True`**，仅在无参数启动桌面 GUI 分支处理控制台（如 `FreeConsole()`），并把 Explorer 双击启动时的短暂黑框闪烁作为明确实测取舍；若尝试保留 `console=False`，必须实测证明能从有效系统句柄恢复 CLI/MCP stdio 与交互等待行为。
  - **Windows / macOS 真制品门槛**：
    - Windows 真制品实测：Explorer 无参启动、`cmd`/`pwsh` 直接调用、`--help` 标准输出捕获与退出码、错误退出码、重定向管道下 MCP `initialize`/`tools/list` 往返且 `stdout` 仅含协议帧；
    - macOS CI（`.github/workflows/build-desktop.yml`）：对 `amd64` 与 `arm64` 两架构真制品运行 CLI（`--help`）与 stdio MCP（`initialize`/`tools/list`）冒烟校验。
- **冻结态托管 MCP 路径**：`src/conflua/infrastructure/runtimes/hosted.py` 中 `resolve_conflua_mcp_command()` 在 `getattr(sys, "frozen", False)` 时**只认当前 `sys.executable`**，返回 `(sys.executable, ["mcp"])`，不再受系统 `PATH` 上旧版本或同名命令干扰。

### 2. 制品内置 `plugins/conflua`、Marketplace 契约与版本对齐（A02）
- **固定资源路径**：统一使用 `resource_root() / "plugins" / "conflua"`（现有 `resource_root()` 在开发态已指向仓库根目录，在冻结态指向 `resources/`）。
- **Codex 本地 Marketplace 契约**：`packaging/conflua.spec` 同时打包 `plugins/conflua` 至 `resources/plugins/conflua` 与 `.agents/plugins/marketplace.json` 至 `resources/.agents/plugins/marketplace.json`。`scripts/binary.py` 的 `validate_package()` 校验 `resources/plugins/conflua/`（`skills/conflua/SKILL.md`、`plugin.json`、`.codex-plugin/plugin.json`、`.mcp.json`、`mcp_config.json`）以及 `resources/.agents/plugins/marketplace.json` 的存在性、相对路径指向（`./plugins/conflua`）和 manifest 版本一致性。
- **插件版本联动（方案 1，已由用户 `seq: 58` 确认）**：`scripts/version-calc.py --no-dry-run` 同步更新 `plugins/conflua/plugin.json` 与 `plugins/conflua/.codex-plugin/plugin.json` 的 `"version"` 为当前 `conflua` 版本；`scripts/binary.py --check-version` 同步校验两份 manifest 版本与 `pyproject.toml`/`__version__` 一致，确保版本单调递增（由当前的 `0.1.0` 同步至发布版本）。启动检查以宿主 CLI 报告的语义版本号作数值比较为主判定依据（缺失安装、低版本更新、同/高版本跳过、不可解析跳过并记录）；若可选写入辅助 `version` 文件仅作构建溯源，同语义版本不同提交按同版处理。

### 3. 冻结态启动检查与低版本覆盖同步（A03）
- **触发边界与隔离**：仅在 **冻结态桌面端（`getattr(sys, "frozen", False)` 的 `run_desktop`）** 启动时运行自动同步；逐宿主设置独立超时与异常隔离（记录日志，绝不阻塞桌面窗口或另一个宿主的启动）。复用偏好设置中配置的或自动探测到的 `codex` / `agy` 可执行路径，宿主未安装时静默跳过并记录。
- **宿主 CLI 版本判定与原生安装契约**：
  - 通过宿主 CLI 报告检查已安装状态与版本（已实测 `codex plugin list --json` 在 `installed` 返回 `pluginId`、`marketplaceName`、`version`、`enabled`，`agy plugin list --json` 在 `plugins` 返回 `name`、`version`、`enabled`、`path`）：
    - **缺失 `conflua`**：执行安装；
    - **`installed_version < bundled_version`**：执行覆盖更新；
    - **`installed_version >= bundled_version`**：不覆盖写入；
    - **无法解析已安装版本**：跳过覆盖并记录告警（不盲目破坏现有状态）。
  - 沿用 `scripts/install.py` 的宿主管理契约：Codex 使用 `plugin marketplace add ...` + `plugin add conflua@conflua-local --json`（保持 `~/.codex/plugins/cache/` 由 Codex 宿主管理）；`agy` 使用 `plugin validate` + `plugin install`（同步至 `~/.gemini/config/plugins/conflua/`）。
- **打包态只读目录隔离、Marketplace 冲突与同版搬迁决策**：
  - 将渲染好 `command` 绝对路径（当前 `sys.executable`）的 `plugins/conflua` 与 `.agents/plugins/marketplace.json` 写入受管暂存目录（如 `user_data_root() / "plugin-stage"`），不修改包内只读 `resources/`，也不污染源码仓目录。
  - 若 Codex 已注册同名 `conflua-local` marketplace 但指向不同 `root`（例如源码仓旧注册或制品目录搬迁），在版本缺失或需升级更新时先刷新/替换 `conflua-local` marketplace 注册指向当前暂存根再安装，并尽力保留用户原 `enabled` 状态（在隔离宿主中实测验证已注册源码升级、目录搬迁与可重试失败）。
  - **同版搬迁决策**：遵循「同/高版本不写」规则；若同版本制品被用户移动到新目录导致原绝对路径失效，启动时不会因同版本而自动覆写，用户可通过升级新版本或手动调整配置/重新注册解决，并在日志与验证记录中明示该边界。
- **严格边界**：绝不安装 Codex/`agy` 本体，绝不修改 `conflua` 以外的任何插件或用户全局设置。

## Implementation steps / 实现步骤

1. 完成 **T01**（单一可执行入口 `conflua(.exe)`、Windows 子系统验证、`hosted.py` 只认 `sys.executable`、macOS CI 冒烟与单测）。
2. 完成 **T02**（`resource_root() / "plugins" / "conflua"` 与 `.agents/plugins/marketplace.json` 打包校验、`version-calc.py` 与 `binary.py` 版本联动与单测）。
3. 完成 **T03**（冻结态桌面启动宿主 CLI 版本检查与低版本覆盖同步、隔离宿主测试与端到端发现/连接验证）。
4. 集成各交付并运行全量 `make check`、`make test`、`scripts/install.py plugin check --codex --agy` 与真制品/隔离宿主验收。

## Files to change / 需修改文件

- `src/conflua/cli.py`、`src/conflua/desktop.py`（或新增 `src/conflua/entrypoint.py`）、`pyproject.toml`
- `packaging/conflua.spec`、`scripts/binary.py`、`tests/unit/packaging/test_binary.py`、`.github/workflows/build-desktop.yml`
- `src/conflua/infrastructure/runtimes/hosted.py`、`tests/unit/infrastructure/acp/test_hosted.py`
- `scripts/version-calc.py`、`plugins/conflua/plugin.json`、`plugins/conflua/.codex-plugin/plugin.json`
- `src/conflua/bootstrap/desktop.py`、新增插件启动同步模块（如 `src/conflua/bootstrap/plugin_sync.py`）及单元测试 `tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：2（采纳 `开发1` `seq: 52` 审阅意见，收敛 Windows 子系统策略、Codex marketplace 契约、宿主 CLI 版本判定与隔离验证要求）
- 权威协调根：`D:\SourceCodes\mywork\conflua`（当前仓库工作区 `docs/plan/20261130-packaged-skill-mcp-readiness.md`）
- 仲裁会话：「架构」（`0SCQ2BJB4026A`）
- 阶段授权：用户在 `seq: 48` 授权进入 Plan，在 `seq: 49` 指定「架构」协作和验收、「开发1」（`0SCPZ6VFW00MN`）辅助，并在 `seq: 60` 授权进入 **Implementation**（范围：`T01`–`T03`，不含 `help/` 文档与 Git 提交/推送）。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-single-executable-entry.md](../task/20261130-packaged-skill-mcp-readiness/T01-single-executable-entry.md) | 无 | 合并 `conflua-gui` 与 `conflua` 为单一入口 `conflua(.exe)`，完成 Windows 真制品门槛与 macOS CI 冒烟配置，冻结态 `hosted.py` 只认 `sys.executable`，通过相关检查与单测 | A01 |
| T02 | [T02-bundle-plugin-and-version-alignment.md](../task/20261130-packaged-skill-mcp-readiness/T02-bundle-plugin-and-version-alignment.md) | T01（需已接受的单一包结构 `conflua.spec` 与 `binary.py` 基线） | 固定 `resource_root() / "plugins" / "conflua"`，打包并校验 `plugins/conflua` 与 `.agents/plugins/marketplace.json`，`version-calc.py` 与 `binary.py` 联动校验版本号并更新单测 | A02 |
| T03 | [T03-startup-skill-mcp-version-sync.md](../task/20261130-packaged-skill-mcp-readiness/T03-startup-skill-mcp-version-sync.md) | T01、T02（需已接受的单一 `sys.executable` 入口与内置插件/marketplace 资源与版本契约） | 冻结态 GUI 启动时经宿主 CLI 检查 Codex/`agy` 版本并执行低版本/缺失覆盖，保护用户启用态与同名 marketplace 迁移，完成单测与隔离宿主会话验证 | A03、A04 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发1（`0SCPZ6VFW00MN`） | `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001` | 基线 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` / 共享工作区交付 + `dist/conflua-0.87.1-windows-x64.zip`（SHA-256 `416697...2e3f7`） | 2026-11-30 10:16 架构复核 25 项打包/入口/hosted 单测、`mypy`(320 文件)、`ruff` 及 `scripts/binary.py --smoke` 全部通过，接受交付；Explorer 真实双击黑窗闪烁观察与 macOS CI runner 实跑列为整体验收/CI 观察项，不阻塞 T02 |
| T02 | accepted | 开发1（`0SCPZ6VFW00MN`） | `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` | 基线 `T01` 快照 / 共享工作区交付 + `dist/conflua-0.87.1-windows-x64.zip`（SHA-256 `dbce1e...d522`） | 2026-11-30 10:27 架构复核 38 项打包/入口/版本测试、`--check-version`、`--smoke`、`plugin check`、`mypy`(322 文件) 与 `ruff` 全部通过，接受交付 |
| T03 | accepted | 开发1（`0SCPZ6VFW00MN`） | `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003` | 基线 T01+T02 快照 / 共享工作区交付 + `dist/conflua-0.87.1-windows-x64.zip`（SHA-256 `a08c20...26442`） | 2026-11-30 10:59 架构复核 `plugin_sync.py`/`desktop.py`、785 项后端单测、349 项前端单测、`mypy`(324 文件)、`ruff`、`vue-tsc`/`eslint`/`prettier`、`--check-version`、`--smoke` 与 `plugin check` 全部通过，接受交付；隔离 `agy` 新建会话（`session/new` 基线超时）、Explorer 双击黑窗闪烁观察与 macOS CI runner 实跑列为整体 Verification 待补验项 |

### DAG and parallelism / DAG 与并行安排

```text
T01（单一入口、托管路径与 CI 冒烟） ──▶ T02（插件/Marketplace 打包与版本联动） ──▶ T03（冻结态启动宿主同步与隔离验证）
```

- **串行依据**：T01 修改 `packaging/conflua.spec`、`scripts/binary.py` 与入口骨架；T02 在同一批打包与校验文件上叠加 `plugins/conflua` 与 `.agents/plugins/marketplace.json` 并联动版本；T03 消费 T01 的单一 `sys.executable` 入口与 T02 的资源布局和版本契约，串行执行避免共享文件冲突。
- **协调与集成**：Plan 获接受并授权进入 Implementation 后，由「架构」依次登记派发（可由「开发1」辅助承担或交叉验证），「架构」对每项交付执行审查与接收后再放行下游及整体验收。

### Assignment history / 分配历史

- 2026-11-30 09:59:00 | `T01` | `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001` | `开发1（0SCPZ6VFW00MN）` | 派发（assign） | 用户在 `seq: 49` 指定「开发1」辅助、`seq: 60` 授权进入 Implementation；T01 无前置依赖且无共享写入冲突，以基线 `3afa057d89d1e3b1fd9e359d86016c1450b586bb` 派发。
- 2026-11-30 10:16:00 | `T01` | `T01-9f4c2e10-8b3a-4d5e-91c2-000000000001` | `开发1（0SCPZ6VFW00MN）` | 接受（accept） | 核对 `T01-single-executable-entry.md` 交付记录（`seq: 72`）及本地 `pytest`/`mypy`/`ruff`/`binary.py --smoke` 复核通过；Explorer 视觉黑窗闪烁与 macOS CI runner 延至整体 Verification/CI 验证。
- 2026-11-30 10:16:30 | `T02` | `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` | `开发1（0SCPZ6VFW00MN）` | 派发（assign） | 前置任务 `T01` 已接受且单入口制品结构可用，沿用 `seq: 49` 与 `seq: 60` 授权以 T01 交付工作区快照派发 `T02`。
- 2026-11-30 10:27:00 | `T02` | `T02-9f4c2e10-8b3a-4d5e-91c2-000000000002` | `开发1（0SCPZ6VFW00MN）` | 接受（accept） | 核对 `T02-bundle-plugin-and-version-alignment.md` 交付记录（`seq: 76`）及本地 38 项打包/入口/版本测试、`--check-version`、`--smoke`、`plugin check`、`mypy`、`ruff` 全部通过。
- 2026-11-30 10:27:30 | `T03` | `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003` | `开发1（0SCPZ6VFW00MN）` | 派发（assign） | 前置任务 `T01`、`T02` 均已接受，沿用 `seq: 49` 与 `seq: 60` 授权以 T01+T02 交付工作区快照派发 `T03`。
- 2026-11-30 10:59:00 | `T03` | `T03-9f4c2e10-8b3a-4d5e-91c2-000000000003` | `开发1（0SCPZ6VFW00MN）` | 接受（accept） | 核对 `T03-startup-skill-mcp-version-sync.md` 交付记录（`seq: 90`）及独立复核 785 后端/349 前端单测、全套静态检查、`--check-version`、`--smoke` 与 `plugin check` 全部通过；隔离 `agy` 新建会话发现 Skill/MCP 因基线 `session/new` 超时留待整体 Verification 补验。

## Verification plan / 验证计划

- 全量质量与测试门禁：`make check`（`mypy`、`ruff check`、`ruff format --check`、`vue-tsc`、`eslint`、`prettier`）、`make test`（后端 `pytest` 与前端 `vitest`）、`uv run --locked --no-sync python scripts/install.py plugin check --codex --agy`。
- Windows 真制品验证：`make binary` 构建单一 `conflua.exe` 后实测 Explorer 无参启动、`cmd`/`pwsh` 直调、`--help` 捕获与退出码、错误退出码、重定向管道下 MCP `initialize`/`tools/list` 往返且 `stdout` 仅含协议帧。
- macOS CI 冒烟：在 `.github/workflows/build-desktop.yml` 对 `macos-amd64` 与 `macos-arm64` 真制品执行 CLI（`--help`）与 stdio MCP（`initialize`/`tools/list`）验证。
- 隔离宿主验证（T03）：使用独立 `CODEX_HOME` / 隔离 `agy` 配置目录验证已有源码插件升级、制品目录搬迁、可重试失败，以及新启会话能发现 `conflua` Skill 并连接制品提供的 MCP。

## Risks / blockers / assumptions / 风险 / 阻塞项 / 假设

- Windows `console=True` 原型在 Explorer 双击启动时可能短暂闪现控制台窗口，需在 T01 实测确认是否可接受；若切换 `console=False` 则需证明 stdio/重定向/交互等待完全可靠。
- 同版本制品被搬迁到新目录时，按「同/高版本不写」规则不会自动刷新原 MCP 绝对路径，须在验收记录中说明。
- macOS 真制品双架构实测依赖 GitHub Actions `macos-15-intel` 与 `macos-15` runner。
- 隔离配置下 `agy` `session/new` 在空白无插件基线亦复现超时，导致“新启 `agy` 会话内发现 Skill/MCP”未在隔离配置闭环，需在具备可用登录/会话能力的隔离环境于整体 Verification 阶段补验。
- 若用户自行删除原 Codex 市场根目录且原生 `codex plugin list --json` 报错，启动同步记录警告并跳过，不强删未知市场配置。

## Rollback / recovery / 回滚 / 恢复

- T01–T03 不涉及数据库 schema 变更，异常时可通过 Git 回退。
- 启动同步仅作用与 `conflua` 自身插件/marketplace，且逐宿主异常隔离，失败不影响桌面启动与用户其他插件。

## User review notes / 用户审查记录

- 2026-11-30：方案修订 2 已吸收 `开发1`（`seq: 52`、`seq: 57`）审阅意见；用户在 `seq: 58` 确认采用 **方案 1**，并在 `seq: 60` 授权进入 **Implementation**。本计划及 `T01`–`T03` 均已置为 `Accepted`，并登记派发 `T01`。用户在 `seq: 65` 再次明确「开发1」辅助「架构」完成本任务、「开发2」接手另案文档工作。
- 2026-12-16（后续修订说明）：原第 3 节中的「同版搬迁不自动覆写」与「`agy` 单次 `plugin install`」「Codex 删除原市场根直接失败」已由活跃计划 [20261216-desktop-plugin-sync-hardening.md](../../plan/20261216-desktop-plugin-sync-hardening.md) 修订覆盖：同版本下仅当检测到已安装插件 MCP 绝对路径在磁盘上已失效时触发自愈修复，且为 `agy` 补充 Windows 目录锁重试与原地文件同步回退。
