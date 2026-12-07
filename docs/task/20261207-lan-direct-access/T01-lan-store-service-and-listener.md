# Task / 子任务 T01：lan-store-service-and-listener

最后修改日期 2026-12-07

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-lan-direct-access.md`、`docs/plan/20261207-lan-direct-access.md`（T01，方案修订 `r1`）
- 交付与验收：落地局域网配置持久化、`remote_device_grants.access_mode` 幂等迁移、活跃私网 IPv4 枚举、独立可热启停 `LanAccessListener`、根路径 `/` 重定向，以及桌面原生桥与 `/local/remote-access/lan/*` 本机管理接口（对应 `A01`、`A02`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置**：无（基线 `develop@16cedcc`）。
  - **可写范围**：
    - `src/conflua/application/dto/preferences.py`、`src/conflua/application/dto/remote_access.py`
    - `src/conflua/application/remote_access/ports.py`、`src/conflua/application/remote_access/service.py`
    - `src/conflua/infrastructure/remote_access/store.py`、`src/conflua/infrastructure/remote_access/lan_network.py`（新增）、`src/conflua/infrastructure/remote_access/lan_listener.py`（新增）、`src/conflua/infrastructure/remote_access/dependencies.py`
    - `src/conflua/bootstrap/remote_access.py`、`src/conflua/bootstrap/desktop.py`、`src/conflua/bootstrap/http.py`、`src/conflua/bootstrap/settings.py`
    - `src/conflua/interfaces/http/local_remote_access.py`、`src/conflua/interfaces/http/static_files.py`
    - 对应后端单元测试（`tests/unit/application/remote_access/**`、`tests/unit/infrastructure/remote_access/**`、`tests/unit/interfaces/http/test_local_remote_access.py`）
  - **禁止修改**：`web/**`、`mobile/**`、`gate/**`、`src/conflua/infrastructure/remote_access/lan_gate.py`（留给 T02）。
- 技术方案与检查：
  1. 在 `StoredRemoteAccessPreferences` 与 `RemoteInstanceConfig` 补充 `lan_enabled`、`lan_port`（默认 `9082`）、`lan_host`，保持旧配置向后兼容。
  2. `SqliteRemoteAccessStore._init_schema()` 幂等新增 `access_mode TEXT NOT NULL DEFAULT 'gate'` 列并更新索引与查询；`verify_grant_token` 按 `access_mode` 隔离校验；`RemoteAccessService` 支持在仅启用 LAN（无 `gate_url`）时自动生成并持久化 `instance_id`。
  3. 实现 `lan_network.py` 枚举本机活跃私网 IPv4（过滤 `127.0.0.0/8`、`169.254.0.0/16`，将虚拟网卡排序靠后），为设置页返回候选地址与推荐地址。
  4. 实现 `LanAccessListener`（独立 `uvicorn.Server` 绑定 `0.0.0.0:<lan_port>`，接收可插拔 ASGI 包装器，供 T02 注入 `LanAccessAsgiGate`），支持热启停、端口占用错误回报及应用退出优雅关闭；在 `static_files.py` / HTTP 入口补充 `GET /` → `307 /static/` 重定向。
  5. 扩展 `DesktopRemoteAccessBridge` 与 `/local/remote-access/lan/*` 严格遵循总计划锁定的 Snapshot 与控制接口契约。
  6. 运行相关 `pytest`、`mypy`、`ruff` 检查。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S1-T01-01`｜执行者：`后端开发（0SEZCBBCC01PR）`｜频道任务 `#4`｜授权依据：频道 `0SEYT29PW0113` `#9`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@16cedcc`
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 后端开发按频道消息 `#10` 接收 `C-S1-T01-01`，已核对 `develop@16cedcc` 与总计划共享契约。

## Progress and submission / 进展与交付

- `C-S1-T01-01` 已在 `develop@16cedcc` 工作区完成，交付版本为本次后端 diff。
- 旧偏好使用 LAN 默认值。SQLite 在事务内检查并补列，历史授权归入 Gate。保留现有 `(instance_id, token_hash)` 唯一索引，验证同时检查模式和撤销时间。同设备可分别授权，撤销任一授权后另一模式仍可用。仅启用 LAN 时，服务会生成、持久化并复用实例 ID。
- `LanAccessListener` 在独立线程监听 `0.0.0.0:<lan_port>`，复用 FastAPI 应用并关闭第二次 lifespan。支持运行时切换端口、关闭、占用报错和重试。桥与已有本机 HTTP 管理面均提供两个 LAN 控制方法及共享快照。LAN 地址取自启用中的 RFC 1918 IPv4 接口，用户选择的地址离线时回退到可用候选。
- T02 接入 `LanAccessListener(app, wrapper=...)` 即可取得已写入两个 LAN 标记的 scope。`service.set_on_lan_decision(callback)` 向 LAN 配对领取逻辑交付 `PairingApprovalResult`，`service.set_on_grant_revoked(callback)` 在持久化撤销后交付 `DeviceGrant`。当前兜底仅转发根路径和静态资源；管理面返回 403，业务 API 及 WebSocket 拒绝访问。
- 检查通过：`uv run ruff check`、`uv run ruff format --check`（841 个文件）、`uv run mypy src tests`（371 个文件）、`git diff --check`。`uv run pytest -q tests/unit tests/integration tests/thread/test_remote_access_thread.py` 为 **848 passed**。
- 测试覆盖历史库重复打开、令牌双向隔离、LAN 独立恢复、撤销回调时序、多网卡排序、真实 TCP 端口冲突与重试、热换端口、停用及退出释放、`307 /static/`、本机控制与 LAN `403`。跨设备防火墙放行由 T04 在目标网络复验，完整 LAN 配对、Origin 校验和 WS 即时踢断归属 T02。

### 2026-12-07 审查修订（频道 #25）

- Windows 通过 `GetAdaptersAddresses` 获取 IfType、描述与网关。Linux 使用 sysfs 设备信息和默认路由表。排序综合链路属性、默认出站源地址、网关、私网段和速率，最后按名称与 IP 稳定排序。
- 本机 `active_lan_interfaces()` 首项为 `WLAN 192.168.31.125`，Windows 报告 IfType 71、有网关，默认出站源地址也是该 IP。其后依次为 `et_10_vgi4 10.126.126.4`、`vEthernet (Default Switch) 172.30.208.1`、`vEthernet (WSL (Hyper-V firewall)) 172.25.208.1`。三者均判为虚拟，隧道的原生 IfType 为 53。
- 监听器串行化启停操作，用状态锁保护服务、线程与状态。停止最多等待 5 秒，超时保留原线程归属并返回错误。测试覆盖意外退出后重启、超时后重试以及中文网卡和未知隧道并存的排序。
- `SaveLanConfigRequest` 已改为不可变 dataclass，负责配置字段校验。HTTP 的严格 Pydantic 请求体位于路由层，原生桥直接构造应用请求。全量后端检查结果见同期 T02 补充记录。
