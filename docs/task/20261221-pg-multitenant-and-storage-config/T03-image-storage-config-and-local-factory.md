# Task / 子任务 T03：image-storage-config-and-local-factory

最后修改时间: 2026-12-21 11:26:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261221-pg-multitenant-and-storage-config.md`、`docs/plan/20261221-pg-multitenant-and-storage-config.md`（`T03`、`rev-1`）
- 交付与验收：将图片存储工厂接入 `images` 配置（默认 `local` 与可选自定义本地目录，未支持后端 fail-fast，明确未来 S3/MinIO 扩展与本地缓存契约边界），对应 A03。
- 工作范围与直接依赖：
  - 直接前置任务：`T01`（需 `ImageStorageConfig` / `ImagesSettings` 已审查接受）。
  - 可写文件：`src/conflua/application/images/ports.py`、`src/conflua/infrastructure/images/dependencies.py`、`src/conflua/infrastructure/images/files.py`、`src/conflua/bootstrap/dependencies.py`、`tests/unit/application/test_image_service.py`（或新增 `tests/unit/infrastructure/test_image_storage.py`）。
  - 共享约束：与 `T02` 完全零文件交集，可并行推进；不改动 `bootstrap/http.py`（归 T04）或 `infrastructure/dispatch/`（归 T02）。
- 技术方案与检查：
  1. 升级 `create_image_store(default_rooms_root, *, image_config=None, max_bytes=None)`：当 `image_config.backend == "local"` 时选用 `image_config.local_directory or default_rooms_root` 构造 `FileImageStore`；遇到未知 backend 抛出清晰 `ValueError`（预留未来 `s3` / `minio` 扩展点）。
  2. 更新 `bootstrap/dependencies.py` 中 `create_http_dependencies`，从 `config.images` 传入 `create_image_store`，默认未配置时完全兼容既有 `paths.rooms`。
  3. 在 `application/images/ports.py` 明确注释 `ImageStore` 与 `StoredImage.path` 供本地 Agent 投递读取的契约，方便后续对接 S3/MinIO 本地缓存层。
  4. 检查入口：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync pytest tests/unit/application/test_image_service.py tests/unit/infrastructure/test_image_storage.py`。

## Handoff and reception / 交接与接收

- 分配与授权：已获频道 `1221`（`seq: 2`）授权，`T01` 与 `T02` 均已审查接受；分配编号 `T03-A1`，主责 `产品`（`0SKGBWX1803A4`）→ 执行者 `后端开发`（`0SKGD4DGW03SJ`）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`、`develop@0b5d40b` + 已接受的 `T01`/`T02` 变更。
- 回报位置与渠道：写入本文件“进展与交付”节，并在 Conflua 频道 `1221` 定向回报主责 `产品`（`0SKGBWX1803A4`）。
- 接收记录：已于 2026-12-21 11:26 派发给 `后端开发`（`0SKGD4DGW03SJ`）。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部实现与单测，无阻塞；待主责 `产品` 审查 diff 后收口（未将 `T3` 改 `done`，未执行 `git commit`）。
- 交付：
  - `src/conflua/infrastructure/images/dependencies.py`：新增 `resolve_local_image_directory(default_root, config=None) -> Path`（`backend == "local"` 返回 `(config.local_directory or default_root).expanduser().resolve()`，未知后端抛 `ValueError(f"Unsupported image storage backend: {backend!r}")`）；升级 `create_image_store(root, *, config=None, max_bytes=None) -> ImageStore` 复用该解析与校验逻辑。
  - `src/conflua/bootstrap/dependencies.py`：`create_http_dependencies` 调用 `create_image_store` 时透传 `config=config.images if config is not None else None`（保持 `max_bytes` 与 `config=None` 回退 `paths.rooms` 兼容）。
  - `src/conflua/application/images/ports.py`：保持 `ImageStore` 接口不变，补充 docstring 说明 `StoredImage.path` 需指向本地可读文件，以及未来 S3/MinIO 对象存储通过本地缓存/落盘桥接的扩展边界。
  - `tests/unit/infrastructure/test_image_storage.py`（新增）：覆盖默认 `config=None` / `local_directory=None` 回退 `root`、`backend="local"` 自定义目录实际落盘读写与 `max_bytes` 限制、未知 backend（`s3` / `minio`）抛 `ValueError`、`create_http_dependencies` 透传 `config.images` 与默认回退。
- 版本和证据：基线 `develop@0b5d40b` + 已接受 `T01`/`T02` 变更，未改动 `T01`/`T02`、`infrastructure/images/files.py`、`bootstrap/http.py` 或 `infrastructure/dispatch/`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → 通过（`Success: no issues found in 506 source files`）
  - `uv run --locked --no-sync ruff check .` → 通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .` → 通过（`1235 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/application/test_image_service.py tests/unit/infrastructure/test_image_storage.py` → 通过（`6 passed in 1.24s`）
- 风险与未完成项：`DeliveryRunner` 与启动期自定义图片目录可写校验待 `T04` 总装配接入。
