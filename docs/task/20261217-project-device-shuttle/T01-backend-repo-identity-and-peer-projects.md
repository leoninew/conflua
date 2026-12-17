# Task / 子任务 T01：backend-repo-identity-and-peer-projects

最后修改时间: 2026-12-17 09:33:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-project-device-shuttle.md`、`docs/plan/20261217-project-device-shuttle.md`（任务 ID：`T01`，方案修订：`rev1`）
- 交付与验收：
  - Git 远端仓库地址标准化纯函数 + 按 `(workspace_path, mtime)` 轻缓存提取器，零数据库迁移随 `Room` 输出 `repositoryKey`；
  - PC 本地聚合接口 `GET /local/remote-peers/projects`（支持 `?refresh=true`），按设备聚合远端多通道、短超时并发拉取与缓存、智能选路 `preferredTargetId`、401 吊销联动及删除清理缓存；
  - 对应单元与接口测试；
  - 验收覆盖：`A01`、`A02`、`A07`（后端门禁部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（可与 `T02`、`T03` 并发执行）。
  - **可写文件范围（仅限 Python 后端与测试）**：
    - `src/conflua/domain/rooms/repository.py`（新增）
    - `src/conflua/domain/rooms/models/rooms.py`
    - `src/conflua/infrastructure/git/repository.py`（新增）
    - `src/conflua/infrastructure/persistence/repositories/rooms.py`
    - `src/conflua/application/persistence.py`、`src/conflua/application/rooms/queries.py`、`src/conflua/application/rooms/service.py`
    - `src/conflua/application/dto/remote_peers.py`、`src/conflua/application/remote_access/peer_service.py`、`src/conflua/application/remote_access/peer_projects.py`（可新增）
    - `src/conflua/infrastructure/remote_access/peer_client.py`、`src/conflua/interfaces/http/local_remote_peers.py`、`src/conflua/server.py`（如需挂载）
    - `tests/` 下对应新增/更新测试文件
  - **共享约束**：禁止修改 `web/`、`mobile/`、`gate/` 及数据库 Alembic 迁移文件；响应中严禁泄露 `grant_token` 或 Git remote 凭据。
- 技术方案与检查：
  1. **标准化规则（`domain/rooms/repository.py`）**：严格按总计划 §1 实现 `normalize_repository_url(raw: str) -> str | None`：
     - 支持 `git@host:owner/repo.git`、`ssh://`、`http://`、`https://`、`git://`；
     - 丢弃 `user[:pass]@`、query、fragment；host 小写并去尾 `.`；省略默认端口（22/80/443/9418），保留非默认端口；路径去首尾 `/`、折重复 `/`、拒 `..`、去 `.git` 后缀；最终整体小写化为 `host[:port]/path`；
     - 拒绝空串、控制字符、空白、`file://` 及本地文件路径（`/`、`C:\`、`./`、`../`、`~/`）。
  2. **提取与缓存（`infrastructure/git/repository.py`）**：
     - 支持标准 `.git/config` 与 linked worktree 的 `.git` 文本指针（解析 `gitdir:` → `commondir`）；优先 `origin`，无 `origin` 时取所有 remote 名按字典序首个有效 URL；必要回退 `git config` 时必须传 `CREATE_NO_WINDOW` 且短超时；
     - 进程内线程安全缓存按 `(workspace_path, config_mtime_ns)` 失效（无 Git/目录不存在设短 TTL 如 10s）。
  3. **`Room` 注入**：`Room.repository_key: str | None = None`，持久化 `insert` 排除 `repository_key`；`RoomReader.rooms()`、`build_metadata()`、`RoomService.create_room()`/`update_room()` 统一注入。
  4. **聚合索引接口（`GET /local/remote-peers/projects`）**：
     - 严格按总计划 §2 JSON 契约输出 `{ localDevice, peers }`；
     - 复用 `RemotePeerClient` 按目标通道携带凭据拉取 `/api/room`（LAN `3s` / Gate `8s` 超时），支持 `?refresh=true` 与 `15s` TTL 缓存；
     - 同 `server_device_id` 聚合并按 `LAN(本次成功) > Gate(本次成功) > LAN(authorized) > Gate(authorized) > 首个目标` 计算 `preferredTargetId`；
     - 收到 401 `grant_missing`/`grant_revoked` 时调用 `peers.mark_revoked(target)` 并尝试同设备备选通道；设备离线时保留上次成功缓存的 `rooms` 且标 `liveStatus = "offline"`；删除 peer/设备时同步清理缓存。
  5. **检查入口**：
     - `uv run pytest`
     - `uv run mypy src`
     - `uv run ruff check src tests`
     - `uv run ruff format --check src tests`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-project-device-shuttle.md`（`rev1`）；频道任务 `T1`（`0SJ65KPPM03KR`）；分配编号 `D01`；执行者 `后端开发`（`0SJ69BADW02PX`）；授权依据：频道 `0SJ6011ZR03KF` 消息 `#8`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`，无前置交付依赖。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ6011ZR03KF` 定向 `@产品` 回报。
- 接收记录：2026-12-17 09:12:00 `后端开发`（`0SJ69BADW02PX`）已接单（分配编号 `D01`，基线 `ac95ef29`，分支 `conflua/1217`），已将频道任务 `T1` 更新为 `in_progress` 并开始按总计划 `rev1` §1–§2 实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01`（频道 `T1`，分配编号 `D01`）全部实施与验证，无阻塞，已就绪待主责 `@产品` 审查验收。
- 交付：
  1. **标准化 Git 仓库地址识别（领域纯函数）**：新增 `src/conflua/domain/rooms/repository.py`（`normalize_repository_url`），支持 SCP（`git@host:owner/repo.git`）与 `ssh`/`http`/`https`/`git` URL，严格剔除 `user[:pass]@` 凭据、query/fragment、默认端口（22/80/443/9418）、`.git` 后缀与首尾 `/`，统一折叠重复 `/` 并小写化为 `host[:port]/path`，拒绝空白/控制字符、`..` 段、`file://` 及本地文件路径（`/`、`C:\`、`C:/`、`./`、`../`、`~/`）和无协议 `host:port/path`。
  2. **仓库提取与轻缓存（基础设施）**：新增 `src/conflua/infrastructure/git/repository.py`（`GitRepositoryResolver`）与 `src/conflua/infrastructure/git/dependencies.py`（`create_git_repository_resolver`），支持标准 `.git/config`、linked worktree `.git` 指针（`gitdir:` → `commondir` / `config.worktree`）与子目录向上查找；优先 `origin`，无 `origin` 时按 remote 名词典序取首个有效 URL；进程内线程安全按 `(workspace_path, config_mtime_ns, size)` 失效刷新（缺失/非 Git 附 10s 短 TTL）；仅在存在 `[include]`/`[includeIf]` 或配置缺失时回退带 `CREATE_NO_WINDOW`、`stdin=DEVNULL` 且超时 `<= 2.0s` 的 `git config` 子进程。
  3. **`Room.repositoryKey` 零迁移注入**：更新 `src/conflua/domain/rooms/models/rooms.py` 新增 `repository_key: str | None = None`（经 `RoomModel` 自动序列化为 `repositoryKey`）；`src/conflua/infrastructure/persistence/repositories/rooms.py` 在 `insert` 中显式排除 `repository_key`（零数据库 Schema/Alembic 迁移）；新增 `RepositoryKeyResolver` 端口（`src/conflua/application/rooms/ports.py`）并通过 `src/conflua/application/persistence.py`、`src/conflua/application/rooms/queries.py`、`src/conflua/application/rooms/service.py`、`src/conflua/application/members/service.py`、`src/conflua/application/members/sessions.py`、`src/conflua/interfaces/http/dto.py`、`src/conflua/bootstrap/dependencies.py`、`src/conflua/interfaces/http/rooms/dependencies.py`、`src/conflua/interfaces/http/members/dependencies.py` 统一在 `RoomReader.rooms()`、`metadata()`、`snapshot()`、`RoomService.create_room()`/`update_room()`/`clear_room()` 及成员变更返回的 `RoomMetadata` 中注入 `repository_key`。
  4. **远端项目聚合索引（`GET /local/remote-peers/projects`）**：
     - 在 `src/conflua/application/dto/remote_peers.py` 新增与总计划 §2 严格对齐的 camelCase DTO（`PeerProjectRoomView`、`LocalDeviceProjectsView`、`PeerDeviceProjectsView`、`PeerProjectsResponse`）；
     - 在 `src/conflua/infrastructure/remote_access/peer_client.py` 新增 `fetch_rooms`，复用 `peer_url` / `credential_cookie` / `is_grant_error`（LAN `3.0s` 超时 + `Cookie: conflua_lan_grant=<token>`，Gate `8.0s` 超时 + `Cookie: conflua_grant_<id>=<token>` + `X-Conflua-Device: <id>`），兼容旧版 peer 缺失 `repositoryKey` 字段，仅对 401 `grant_missing`/`grant_revoked` 抛出吊销信号，严禁泄露 `grant_token`；
     - 新增 `src/conflua/application/remote_access/peer_projects.py`（`RemotePeerProjectsService`），按 `device:<serverDeviceId>`（无则 `target:<targetId>`）聚合设备、LAN 优先于 Gate 排序 `targetIds`、默认 `15s` TTL 缓存并支持 `?refresh=true`、并发探测已授权通道并按 `LAN(online) > Gate(online) > LAN(authorized) > Gate(authorized) > 首个目标` 计算 `preferredTargetId`，401 吊销联动 `peers.mark_revoked(target)` 且继续尝试同设备备选通道，离线/超时保留上次成功缓存的 `rooms` 与 `syncedAt` 并标 `liveStatus = "offline"`，通过 `RemotePeerService.add_delete_listener`（`src/conflua/application/remote_access/peer_service.py`）在删除 peer/设备或回收陈旧 LAN 通道时同步清理对应缓存；
     - 在 `src/conflua/bootstrap/remote_access.py`、`src/conflua/interfaces/http/dependencies.py`、`src/conflua/interfaces/http/local_remote_peers.py` 挂载 `GET /local/remote-peers/projects`（受 `LocalPeerGuard` loopback/Origin 保护、响应头 `Cache-Control: no-store`、经独立读事务加载本机项目列表且不触发 `RequestTransactionMiddleware` 写事务）。
  5. **单元与接口测试**：新增 `tests/unit/domain/test_room_repository.py`、`tests/unit/infrastructure/test_git_repository_resolver.py`、`tests/unit/application/remote_access/test_peer_projects.py`，并扩展 `tests/unit/application/test_room_reader.py`、`tests/unit/application/test_room_service.py`、`tests/unit/interfaces/http/test_local_remote_peers.py`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`（未自动 commit/push，所有变更位于 `src/conflua/`、`tests/` 与本任务文档；零 `web/`、`mobile/`、`gate/`、`docs/intent/`、`docs/plan/` 及 DB 迁移改动）。
- 检查和验收（覆盖 `A01`、`A02`、`A07` 后端门禁）：
  - `uv run pytest`：通过（`1293 passed in 39.83s`）
  - `uv run pytest tests/integration/test_repository_sql.py`：通过（`10 passed`）
  - `uv run mypy src`：通过（`Success: no issues found in 342 source files`）
  - `uv run ruff check src tests`：通过（`All checks passed!`）
  - `uv run ruff format --check src tests`：通过（`470 files already formatted`）
  - `git diff --check`：通过（退出码 `0`）
- 风险与未完成项：无阻塞项；按既定边界暂未执行 `git commit`/`git push`，待 `T04` 跨端集成联调验收后统一收口。
