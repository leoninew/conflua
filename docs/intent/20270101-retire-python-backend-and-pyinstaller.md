# Intent / 意图：retire-python-backend-and-pyinstaller

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段一 / Flow 1.3**（前置依赖：Flow 1.1 与 Flow 1.2 完成并提交）。
- **目标定位（对等实现与轻装减负）**：在保持 100% Rust 运行时、打包、发版与契约测试能力不降级的前提下，按可审计清单彻底退役已停更分叉的 Python 后端（`src/conflua/` 6.4 万行）、PyInstaller 打包链与 5.2 万行遗留 Python 后端单测，让后续阶段二/三/四的开发、`make check`/`make test` 与三平台 CI 彻底摆脱死代码包袱。
- **现状问题**：`src/conflua/` 自 `604aae3f` 停更，已缺少外部收件箱、默认模型/推理强度及 `0006`–`0008` 数据库迁移，无法回退使用；但仓库每轮仍执行 `mypy src tests`、`mypy migrations`、`pytest tests/unit`（142 个文件）并维护 `sidecar=python` 与 `packaging/tauri/backend.spec`。

## Scope / 范围

- **纳入本轮范围（显式减法与收口清单）**：
  1. **删除遗留 Python 后端与 PyInstaller 资产**：
     - 删除 `src/conflua/`（全部 Python 后端源码）、`packaging/tauri/backend.spec`、`alembic.ini`；
     - 删除遗留 Python 后端测试目录：`tests/unit/{application,bootstrap,domain,infrastructure,interfaces}`、`tests/unit/test_mock_gate.py`、`tests/integration/`、`tests/thread/`、`tests/helpers/mock_gate.py`（保留 `tests/unit/packaging/`、`tests/contract/` 与 `scripts/test_agent.py`）；
     - 保留 `migrations/{sqlite,postgresql}/sql/` 纯 SQL 迁移目录（Rust `conflua-storage` 运行期/编译期直接嵌入与校验），删除仅服务 Alembic Python 脚手架的 `migrations/env.py`、`migrations/sqlite/env.py`、`migrations/postgresql/env.py`、`migrations/*/versions/*.py`（核实 `conflua-storage` 仅消费 `sql/` 目录后精确清理）。
  2. **收敛 `pyproject.toml` / `uv.lock` 为纯工程脚本与契约测试环境**：
     - 移除 `[build-system]`、`[project.scripts]`、`[tool.hatch.*]` 与后端运行/打包依赖（`alembic`/`cryptography`/`dynaconf`/`fastapi`/`pydantic`/`sqlalchemy`/`sqlparse`/`uvicorn`/`websockets`/`mcp`/`pillow`/`python-multipart`/`tsidpy`/`psycopg`/`pyinstaller`），仅保留维护脚本与契约测试所需最小依赖（`PyYAML`、`python-dotenv`、`click`、`psutil`、`httpx2`、`mypy`、`pytest`、`ruff`、`types-psutil`、`types-PyYAML`）并重新锁定 `uv.lock`。
  3. **清理 `sidecar=python` 分支与精简门禁/CI**：
     - 清理 `scripts/desktop_build.py`、`scripts/desktop_restart.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml` 中的 `sidecar=python` 与 PyInstaller 构建/PYZ 校验分支（桌面打包固定走 Rust，保留现有 13 项发布资产命名契约与升级校验）；
     - 精简 `Makefile` 的 `make check`（保留 `mypy $(MAINTAINED_SCRIPTS)`、`ruff`、`web`、`cargo fmt/clippy`）与 `make test`（保留 `pytest tests/unit/packaging scripts/test_agent.py`、`web`、`cargo test --workspace --locked`）；
     - 收敛 `tests/contract/`（移除仅面向 Python 后端的默认回退与双端分叉分支，默认直接面向 Rust `conflua-cli` / `conflua-server` 二进制；`test_upgrade_and_rollback.py` 保留升级 ZIP 布局与防穿越/防混包校验，并将原依赖 `src/conflua` `validate_desktop_archive` 的断言改为调用 Rust 侧校验或保留等价验证）；
     - 更新 `scripts/bench_rust_poc.py` 或移除其中对 Python 后端的强依赖，使其专注 Rust 基准采集；
     - 收敛 `README.md`、`README.en.md`、`desktop/README.md`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`tests/README.md` 中关于 Python sidecar / PyInstaller 回退的过时说明。
- **明确不纳入范围**：
  - 不改动 Tauri 桌面双进程 sidecar 运行架构（留待阶段二）；
  - 不改动 `migrations/{sqlite,postgresql}/sql/` 中的任何 SQL 迁移文件与既有数据库 Schema；
  - 不迁移 `scripts/` 为 Cargo `xtask` 或重写 `tests/contract/` 为 Rust（不在本轮主线）。

## Acceptance criteria / 验收标准

- **A01（Python 后端与 PyInstaller 零残留）**：仓库内不再存在 `src/conflua/`、`packaging/tauri/backend.spec`、`alembic.ini` 与 `sidecar=python` 分支；`pyproject.toml` 与 `uv.lock` 零后端运行/打包依赖残留。
- **A02（SQL 迁移与旧库兼容 100% 对等）**：`migrations/{sqlite,postgresql}/sql/` 零改动，`cargo test -p conflua-storage --locked`（含增量升级与全量 SQL 迁移校验）100% 通过。
- **A03（全量门禁、契约与打包冒烟全绿）**：精简后的 `make check`、`make test`（含 `tests/unit/packaging`、`scripts/test_agent.py`、Web 全量单测、Rust 全量单测）、Rust 端 `pytest tests/contract -v` 全绿，且本机 `make desktop-build` 与隔离 `HOME` 下 `make desktop-smoke` 一次通过。
- **A04（文档与 CI 校验零断链）**：`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` YAML 合法；全部更新文档相对链接 0 断链、0 个人路径/敏感信息泄露。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时按 3 个串行/可核对子任务推进（可写成单计划或 3 个小步骤）：① 核对并移除 `src/conflua/`、`packaging/tauri/backend.spec`、Alembic Python 脚手架与旧后端测试，重锁 `pyproject.toml`/`uv.lock`；② 清理 `scripts/`、`Makefile`、CI 中的 `sidecar=python` 与收敛 `tests/contract/` 为纯 Rust 契约；③ 文档收口、全量门禁、契约与本机桌面打包冒烟验收。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（`migrations/` 保留边界）**：严格保留 `migrations/sqlite/sql/**`、`migrations/postgresql/sql/**` 与 `migrations/README.md`，仅移除 `alembic.ini` 及 Alembic Python 入口脚本（若 `conflua-storage` 测试/源码引用任何非 `sql/` 路径则先检查确认后再清理）。
- **D02（`pyproject.toml` 形态）**：保留为无打包目标的 `[project]` / `[dependency-groups]` 工具环境配置（`uv sync --locked` 仍可用），专供 `scripts/`、`tests/unit/packaging/`、`scripts/test_agent.py` 与 `tests/contract/` 使用。
- **D03（`test_upgrade_and_rollback.py` 收敛）**：移除依赖 `src/conflua` 二进制的旧 `Python -> Rust -> Python` 往返用例，保留 Rust `conflua-desktop-host` 的升级 ZIP 布局、防路径穿越/防跨平台混包及 Rust 数据目录原地升级测试，确保升级验证能力不缩水。

## Risks and review / 风险与审查记录

- **风险**：
  1. `tests/unit/packaging/test_desktop_build.py` 中存在测试 `sidecar=python` 与 PYZ 洁净度的历史用例，须同步移除对应废弃用例并保留全部 Rust 打包/签名/NSIS/macOS/冒烟用例；
  2. `tests/contract/` 部分辅助函数可能隐式引用 `src/conflua` 常量，须在 Plan 阶段逐文件扫描清零。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段一 Flow 1.3，前置 Flow 1.1 与 Flow 1.2，无待定项。
