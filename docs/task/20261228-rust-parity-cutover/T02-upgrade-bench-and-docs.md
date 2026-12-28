# Task / 子任务 T02：upgrade-bench-and-docs

最后修改时间: 2026-12-28 12:30:04

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-parity-cutover.md](../../intent/20261228-rust-parity-cutover.md)、[20261228-rust-parity-cutover.md](../../plan/20261228-rust-parity-cutover.md)（修订 1）。
- 交付目标与验收：
  1. **跨版本升级与回退黑盒契约**（`tests/contract/test_upgrade_and_rollback.py`）：
     - 验证存量 Python `src/conflua/bootstrap/desktop/host/update/archive.py::validate_desktop_archive()` 能无误通过 Rust sidecar 布局的 Windows ZIP（`conflua/{conflua.exe,conflua-cli.exe,_internal/resources/...}`）与 macOS ZIP（`Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/conflua-cli,Resources/backend/_internal/resources/...}`），同时拦截跨平台混包与 `../` 路径穿越；
     - 验证 Python → Rust → Python 数据升级与回退完整无损（同一隔离数据目录下的 `conflua.db`、`remote_access.db`、`device.json`、`preferences.json` 经 Rust 读写后切回 Python 仍能完整读取，且 `alembic_version` / `user_version` 不损坏）。
  2. **基准脚本扩展**（`scripts/bench_rust_poc.py`）：支持可选 `--macos-app` / `--archive` 参数输出打包后 `Conflua.app` 与 `.zip` 体积统计，保持原有 CLI/MCP/Server/Sidecar 基准参数 100% 兼容。
  3. **文档同步**（`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`desktop/README.md`、`README.md`、`README.en.md`）：
     - 同步说明 Phase I 默认桌面 sidecar 与无头镜像已切换为 Rust（`conflua-cli` / `conflua-server`），并记录 `sidecar=python`（`CONFLUA_DESKTOP_SIDECAR=python`）应急回退方式；
     - 确认 0 断链、0 个人绝对路径、0 敏感信息泄露。
- 严格禁止触碰：`crates/**`、`scripts/desktop_*.py`、`Makefile`、`.github/**`、`.gitlab-ci.yml`、`Dockerfile*`、`src/conflua/**`、`web/**`、`desktop/src/**`、`tests/unit/packaging/**`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`，分支 `conflua/pure-rust`，基线 `fbca79b7`（未执行 `git commit`/`git push`）。
- 实际变更与偏差：
  - 新增 `tests/contract/test_upgrade_and_rollback.py`（5 条用例）：
    - Windows x64 / macOS `arm64` / macOS `amd64` 模拟 Rust sidecar ZIP 通过存量 Python `validate_desktop_archive()` 校验；
    - 跨平台混包、缺失 `_internal/`、`../` 路径穿越均被 `ArchiveVerificationError` 拒绝；
    - 真实 **Python → Rust（自动检出 `target/release/conflua-cli` 或读取 `CONFLUA_CONTRACT_SERVER_CMD`）→ Python** 跨版本升级与回退无损验证：预先通过 `SqliteRemoteAccessStore` 生成真实 v2 `remote_access.db` 与 ECDSA P-256 `device.json`，校验房间/频道/成员/消息/任务依赖、`preferences.json`、`config.serverDeviceId`、`alembic_version`（单行 `sqlite_channel_base_branch_20261215`）及 `remote_access.db` `PRAGMA user_version = 2` 跨三段启动全程无损。
  - 扩展 `scripts/bench_rust_poc.py`：保留全部现有参数与输出契约不变，新增可选 `--macos-app` / `--archive`（未传时自动探测 `dist/Conflua.app` 与最新 `dist/conflua-*-macos-*.zip`），在 Markdown 表与 `--json-out`（`bundleArtifacts`）输出包体 MiB 统计（无产物时保持原输出完全一致）。
  - 同步更新 6 份文档：`docs/guide/macos-desktop.md`、`docs/guide/windows-desktop.md`、`docs/guide/releases.md`、`desktop/README.md`、`README.md`、`README.en.md`——说明桌面打包与无头容器镜像（`Dockerfile` / `Dockerfile.cn`）默认已切流 Rust（`conflua-cli` / `conflua-server`）、保留 `_internal/resources/` 升级布局兼容、记录 `sidecar=python`（`CONFLUA_DESKTOP_SIDECAR=python`）应急回退开关，11 项桌面 Release 资产命名契约与命令保持不变。
  - **未触碰任何禁改路径**（`git status -s` 仅包含上述 8 个代码/文档文件及本任务文档）。
- 检查结果：
  - `uv run --locked --no-sync ruff check tests/contract/test_upgrade_and_rollback.py scripts/bench_rust_poc.py`：**PASS**（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check tests/contract/test_upgrade_and_rollback.py scripts/bench_rust_poc.py`：**PASS**（`2 files already formatted`）。
  - `uv run --locked --no-sync mypy tests/contract/test_upgrade_and_rollback.py scripts/bench_rust_poc.py`：**PASS**（`Success: no issues found in 2 source files`）。
  - `uv run --locked --no-sync pytest tests/contract/test_upgrade_and_rollback.py -v`：**PASS**（`5 passed in 16.40s`，已实跑 Python → Rust `target/release/conflua-cli` → Python）。
  - `git diff --check`：**PASS**（exit 0）。
  - `scripts/bench_rust_poc.py` 临时 `.app` / `.zip` 体积统计与 Markdown 渲染冒烟：**PASS**。
  - 6 份修改文档链接 / 个人路径 / 密钥正则扫描：**PASS**（0 断链、0 个人绝对路径、0 敏感信息泄露）。
  - `cd help && corepack pnpm run build`：环境未安装 `help/node_modules`（`sh: vitepress: command not found`），未擅自执行安装；本次 `T27` 未修改 `help/` 下任何文件。
- 风险与阻塞：`T27` 自身无阻塞；`help/` 构建验证待 `T28` 或装齐 `help/node_modules` 的环境补跑。
