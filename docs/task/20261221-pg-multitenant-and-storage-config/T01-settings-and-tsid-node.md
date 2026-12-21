# Task / 子任务 T01：settings-and-tsid-node

最后修改时间: 2026-12-21 11:19:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261221-pg-multitenant-and-storage-config.md`、`docs/plan/20261221-pg-multitenant-and-storage-config.md`（`T01`、`rev-1`）
- 交付与验收：落地多租户与存储配置模型及可配置 TSID 节点底座，对应 A01/A02/A03 配置契约。
- 工作范围与直接依赖：
  - 直接前置任务：无（基线 `develop@0b5d40b`）。
  - 可写文件：`config/conflua.yaml`、`src/conflua/domain/identifiers.py`、`src/conflua/application/config.py`、`src/conflua/bootstrap/settings.py`、`src/conflua/bootstrap/paths.py`、`tests/unit/domain/test_identifiers.py`、`tests/unit/bootstrap/test_config.py`、`tests/unit/bootstrap/test_paths.py`。
  - 共享约束：不得改动 `infrastructure/persistence/`、`infrastructure/images/` 或 `bootstrap/http.py`（分别归属 T02/T03/T04）。
- 技术方案与检查：
  1. 在 `DatabaseSettings` 新增 `postgresql_schema: str = "public"`（校验 `^[a-z_][a-z0-9_]{0,62}$` 且拒绝 `pg_` 系统前缀）与 `tsid_node: int = Field(default=0, ge=0, le=1023)`。
  2. 新增 `ImagesLocalSettings`（`directory: Path | None = None`）、`ImagesSettings`（`backend: Literal["local"] = "local"`、`local`）及 `AppConfig.images`（`ImageStorageConfig`）；在 `config/conflua.yaml` 补默认配置，在 `bootstrap/paths.py` 解析相对 `images.local.directory`（为空时保持 `None` 由运行期回退 `<data.directory>/rooms`）。
  3. 在 `domain/identifiers.py` 实现线程安全 `configure_tsid_node(node: int) -> None` 与 `current_tsid_node() -> int`，通过修改默认 `TsidSource` 实例的内部 generator 让所有已导入 `new_tsid` 的模块立即生效。
  4. 检查入口：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync pytest tests/unit/domain/test_identifiers.py tests/unit/bootstrap/test_config.py tests/unit/bootstrap/test_paths.py`。

## Handoff and reception / 交接与接收

- 分配与授权：已获频道 `1221`（`seq: 2`）用户授权实施；分配编号 `T01-A1`，主责 `产品`（`0SKGBWX1803A4`）→ 执行者 `后端开发`（`0SKGD4DGW03SJ`，`antigravity` / `gemini-helium` / `high`）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`、`develop@0b5d40b`、无前置。
- 回报位置与渠道：写入本文件“进展与交付”节，并在 Conflua 频道 `1221` 定向回报主责 `产品`（`0SKGBWX1803A4`）。
- 接收记录：已于 2026-12-21 11:19 派发给 `后端开发`（`0SKGD4DGW03SJ`）。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部实现与单测，无阻塞；待主责 `产品` 审查 diff 后收口（未修改 `T1` 状态为 `done`，未执行 `git commit`）。
- 交付：
  - `config/conflua.yaml`：补充 `database.postgresql_schema: public`、`database.tsid_node: 0` 与 `images:\n  backend: local`。
  - `src/conflua/domain/identifiers.py`：保留默认 `_DEFAULT_TSID_SOURCE = TsidSource()` 与 `new_tsid = _DEFAULT_TSID_SOURCE.next`；新增 `_build_tsid_generator`（校验 `0 <= node <= 1023` 且拒绝 `bool`）、`TsidSource.node`、`TsidSource.configure`（锁外构造、锁内原子替换 `_node`/`_generator`）、`configure_tsid_node(node: int) -> None` 与 `current_tsid_node() -> int`。
  - `src/conflua/application/config.py`：新增冻结 dataclass `ImageStorageConfig(backend: Literal["local"] = "local", local_directory: Path | None = None)`，并挂到 `AppConfig.images`。
  - `src/conflua/bootstrap/settings.py`：`DatabaseSettings` 新增 `postgresql_schema: str = "public"`（去首尾空白后 `fullmatch` `r"[a-z_][a-z0-9_]{0,62}"` 且拒绝 `pg_` 前缀）与 `tsid_node: int = Field(default=0, ge=0, le=1023)`；新增 `ImagesLocalSettings`（空白字符串归一化为 `None`）与 `ImagesSettings`，挂到 `Settings.images` 并在 `to_app_config()` 映射至 `AppConfig.images`；`limits.image_max_bytes` 保持原位兼容。
  - `src/conflua/bootstrap/paths.py`：`load_app_settings` 中当 `settings.images.local.directory` 非 `None` 时用 `resolve_path(..., root=path_root)` 解析，为 `None` 时保持 `None`。
  - `tests/unit/domain/test_identifiers.py`：覆盖 `configure_tsid_node`/`current_tsid_node` 对默认 `new_tsid()` 产出的 10-bit node 提取校验、越界/布尔值拒绝且不污染原状态、并发切换线程安全，并在 `finally` 恢复 node `0`。
  - `tests/unit/bootstrap/test_config.py`：覆盖 `postgresql_schema` 默认值/空白规范化/63 字符上限/非法与 `pg_` 保留前缀拒绝、`tsid_node` 默认值/环境变量覆盖与边界校验、`images` 默认值/空白转 `None`/`to_app_config()` 映射/非法 backend 拒绝及 `limits.image_max_bytes` 兼容。
  - `tests/unit/bootstrap/test_paths.py`：覆盖 `images.local.directory` 未配置与空白保持 `None`、相对路径按 `path_root`（`user_root` / `resources`）解析及绝对路径保留。
- 版本和证据：基线 `develop@0b5d40b`，未提交工作区变更（`8 files changed, 328 insertions(+), 9 deletions(-)`，未触碰 `infrastructure/persistence/`、`infrastructure/images/`、`bootstrap/http.py`）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → 通过（`Success: no issues found in 505 source files`）
  - `uv run --locked --no-sync ruff check .` → 通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .` → 通过（`1234 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/domain/test_identifiers.py tests/unit/bootstrap/test_config.py tests/unit/bootstrap/test_paths.py` → 通过（`72 passed in 2.70s`）
- 风险与未完成项：无（首次运行 `test_paths.py` 时因 `load_settings` 缓存未清理导致单测失败，已在测试调用间补充 `load_settings.cache_clear()` 后全量重跑通过）。
