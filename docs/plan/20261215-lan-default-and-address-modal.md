# Plan / 计划：lan-default-and-address-modal

最后修改时间: 2026-12-15 16:13:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261215-lan-default-and-address-modal.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`
- 仓库基线：`aae3fff`（注：工作区当前存在与本任务无关的未暂存修改 `RELEASE.md`，实施与验收均不得改动或回滚）

## Technical decisions / 技术设计与决策

1. **区分「未配置过的新状态」与「已显式保存过的状态」（对应 A01、A02）**：
   - `src/conflua/application/dto/preferences.py`：
     - 将 `StoredRemoteAccessPreferences.lan_enabled` 从 `bool = Field(default=False, alias="lanEnabled")` 调整为 `bool | None = Field(default=None, alias="lanEnabled")`（与同模型 `enabled: bool | None = None` 保持一致）。
     - 这样读取 `preferences.json` 时：
       - 文件不存在 / 无 `remoteAccess` / `remoteAccess` 缺少 `lanEnabled` 键 → `stored.lan_enabled is None`（未配置过的新状态）；
       - 存量老配置已写 `"lanEnabled": false` 或用户主动停用过 → `stored.lan_enabled is False`（显式关闭）；
       - 已开启过 → `stored.lan_enabled is True`。
   - `src/conflua/infrastructure/remote_access/config_store.py`：
     - `RemoteConfigStore.get_config()` 保持兼容：`lan_enabled=bool(stored.lan_enabled) if stored is not None and stored.lan_enabled is not None else False`（保持 `RemoteInstanceConfig()` 纯构造和底层 `SqliteRemoteAccessStore` 单元测试的既有默认行为不变）。
   - `src/conflua/bootstrap/remote_access.py`（`create_desktop_remote_access`）：
     - 在调用 `store.save_config(...)` 之前，先读取 `stored_remote = resolved_prefs.get_remote_access()`，判定 `has_explicit_lan_enabled = stored_remote is not None and stored_remote.lan_enabled is not None`。
     - **移除** L569–L576 的旧清理块（`if existing.lan_enabled and not existing.lan_host: store.save_lan_config(enabled=False, ...)`）。
     - 当 `not has_explicit_lan_enabled`（未配置过的新状态）时，持久化初始化 `store.save_lan_config(enabled=True, port=existing.lan_port, host=existing.lan_host, server_device_id=server_device_id, updated_at=datetime.now(UTC))`。
     - 当 `has_explicit_lan_enabled` 为 `True` 时，无论其为 `True` 还是 `False`（含 `lanEnabled: true, lanHost: ""` 或存量 `lanEnabled: false, lanHost: ""`），一律原样保留。

2. **恢复最高优先级网卡自动选择与记住用户选择（对应 A01、A02）**：
   - `src/conflua/bootstrap/remote_access.py`（`snapshot_to_bridge_dict`）：
     - 将 `selected` 的解析逻辑调整为：
       ```python
       selected = (
           (config.lan_host if config.lan_host in hosts else next(iter(hosts), None))
           if config.lan_enabled
           else None
       )
       ```
     - 4 种状态语义明确且无歧义：
       1. `lan_enabled=True, lan_host=""`（首次默认或显式自动模式）：选中 `hosts[0]`（`active_lan_interfaces()` 最高优先级网卡），无活跃私网网卡时为 `None`；
       2. `lan_enabled=True, lan_host="<ip>"` 且 `<ip> in hosts`：命中用户记住的网卡；
       3. `lan_enabled=True, lan_host="<ip>"` 但 `<ip> not in hosts`（如切网/DHCP 漂移）：运行时自动回退展示 `hosts[0]`，不覆盖持久化中的 `lan_host`，原 IP 恢复后可自动重新命中；
       4. `lan_enabled=False`（任意 `lan_host`）：`selected=None`、`pairingUrl=None`、全部 `addresses[].preferred=False`。
   - `LanAccessListener` 维持绑定 `0.0.0.0:<lan_port>` 不变；`RemoteAccessService.save_lan_config` 维持既有规则（传 `host=""` 且 `enabled=None` 时自动设 `enabled=False`，传 `host="<ip>", enabled=True` 时开启并记住该 IP）。
   - **前后端契约锁定**：`RemoteAccessStateSnapshot` / `LanAccessState` JSON 结构**零破坏性变更**，字段集合与类型完全沿用 `web/src/services/remoteAccessBridge.ts`。

3. **设置页局域网卡片边界与文案微调（对应 A03）**：
   - `web/src/domains/settings/RemoteLanAccessCard.vue`：
     - 将 `NO_HOST` 选项的展示标签由占位提示「选择网卡」升级为清晰的停用语义（如 `remoteAccess.lanDisabledOption`：`不启用` / `Disabled`），保留 `AppSelect` 的 `placeholder` 为 `selectHost` 或统一为 `lanDisabledOption`；
     - 禁用条件由 `:disabled="busy || !lan.addresses.length"` 放宽为 `:disabled="busy || (!lan.addresses.length && !lan.enabled)"`，避免在已启用但当前无活跃网卡时无法手动停用；
     - 当默认开启且后端返回最高优先级 `selectedHost` 时，`model-value` 自动命中对应选项并可一键复制地址。

4. **左下角设备切换列表本机右侧入口与连接地址模态窗（对应 A04、A05）**：
   - **图标与状态管理**：
     - `web/src/components/AppIcon.vue` 新增 `link`（`@lucide/vue` 的 `Link2`）图标。
     - `web/src/domains/remote/desktopPeerSwitcher.ts` 在 `DesktopPeerSwitcherState` 中新增 `localAddressesOpen: Ref<boolean>`、`openLocalAddresses: () => void`、`closeLocalAddresses: () => void`；调用 `openLocalAddresses()` 时互斥关闭 `managing` / `pairing`，调用 `openAddDialog` / `openPairing` / `select` 时同步关闭 `localAddressesOpen`。
     - `web/src/domains/remote/desktopPeerModals.ts` 与 `DesktopPeerModals.vue` 接入 `LocalConnectionAddressDialog`，避免菜单关闭时模态窗随 `DropdownMenuContent` 卸载。
   - **本机设备行右侧入口（`web/src/domains/remote/DesktopPeerSwitcher.vue`）**：
     - 用 `.peer-menu-local-row` flex 容器承载两个**同级** `DropdownMenuItem`（严禁在 `DropdownMenuItem` 内嵌套 `<button>`）：
       - 左侧主体（`flex: 1 1 auto; min-width: 0`）：沿用 `peer-menu-local` 展示本机图标与名称，`@select="chooseLocal"`；
       - 右侧图标按钮（`v-if="remoteAccessBridge.available.value"`，`flex: none`）：使用 `AppIcon name="link"`，配清晰 `aria-label` 与 `title`（如「本机连接地址」/ `Local connection addresses`），`@select="openLocalAddresses"`（关闭菜单并打开模态窗，不触发 `chooseLocal`）。
     - 无论展开侧栏还是收起 rail 形态均共用同一份 `DropdownMenuContent`，因此两种形态自动一致生效；处于远端设备视角时点击本机右侧入口依然读取并展示**本机设备**的 `remoteAccessBridge` 状态。
   - **连接地址视图模型与模态窗（`localConnectionAddresses.ts` + `LocalConnectionAddressDialog.vue`）**：
     - 新增纯逻辑模块 `web/src/domains/remote/localConnectionAddresses.ts`：
       - 输入 `RemoteAccessStateSnapshot | null`，输出 `{ lan, gate }` 两个结构化通道视图：
         - **LAN**：`status`、`tone`（复用 `accessStatusTone`）、`adapterLabel`（匹配 `selectedHost` 的网卡标签，去除与 `host` 重复）、`url`（`lan.enabled && lan.selectedHost && lan.pairingUrl` 去尾斜杠）、`error`（`lan.lastError`）、`unavailableReason`（`"disabled" | "no_adapter" | "not_listening" | "error"`）；
         - **Gate**：`status`（`connectionStatus`）、`tone`（复用 `accessStatusTone`）、`gatewayLabel`（匹配 `gateways` 中当前 `gateUrl` 的 `label`，回退到规范化 host）、`url`（`config.enabled` 时取 `config.pairingUrl` 或按 `normalizeEndpointOrigin(config.gateUrl)` + `serverDeviceId` 构造，与 `RemoteGatewaysCard.vue` 保持同一口径）、`error`（`snapshot.lastError`）、`unavailableReason`（`"disabled" | "unconfigured"`）。
     - 新增 `web/src/domains/remote/LocalConnectionAddressDialog.vue`（基于 `AppDialog`）：
       - 标题展示「连接地址」（或带上本机名，如 `{localDisplayName}` 副标题/标识）；
       - 监听 `open` 为 `true` 时触发 `void bridge.refresh(true)`（仅在 `bridge.snapshot.value === null` 时展示 loading，已有缓存则立即渲染并静默刷新）；
       - 局域网 / 网关两块分别展示通道图标（`network` / `globe`）、标题、状态徽标、补充名称（网卡 / 网关）、等宽可选中完整 URL 与一键复制按钮（复用 `useTimedCopy()`，复制成功/失败带即时按钮态与 Toast 反馈）；不可用时显示清晰原因与错误信息；
       - 底部操作栏左侧提供「前往连接设置」（关闭模态窗并跳转 `{ name: "preferences", hash: "#settings-remote-lan" }`），右侧提供「关闭」按钮。
   - **双语 i18n**：同步补充 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 的全部文案键。

## Implementation steps / 实施步骤

1. **执行 `T01`（后端，可与 `T02` 并行）**：
   - 修改 `src/conflua/application/dto/preferences.py`、`src/conflua/infrastructure/remote_access/config_store.py`、`src/conflua/bootstrap/remote_access.py`；
   - 更新/补充 `tests/unit/bootstrap/test_remote_access.py`、`tests/unit/bootstrap/test_preferences.py`、`tests/unit/infrastructure/remote_access/test_store.py`（及必要时的 `test_service.py` / `test_local_remote_access.py`）；
   - 运行后端检查与单测。
2. **执行 `T02`（前端，可与 `T01` 并行）**：
   - 修改 `web/src/components/AppIcon.vue`、`web/src/domains/settings/RemoteLanAccessCard.vue`、`web/src/domains/remote/desktopPeerSwitcher.ts`、`web/src/domains/remote/desktopPeerModals.ts`、`web/src/domains/remote/DesktopPeerModals.vue`、`web/src/domains/remote/DesktopPeerSwitcher.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`；
   - 新增 `web/src/domains/remote/localConnectionAddresses.ts` 与 `web/src/domains/remote/LocalConnectionAddressDialog.vue`；
   - 新增/更新 `web/tests/domains/remote/localConnectionAddresses.test.ts`、`web/tests/domains/remote/desktopPeerSwitcher.test.ts`、`web/tests/domains/remote/DesktopPeerModals.test.ts`；
   - 运行前端质量门禁与构建。
3. **主责集成与整体验证**：
   - 审查 `T01` 与 `T02` 真实 diff，核对范围边界、零越界修改（保留无关的 `RELEASE.md` 改动）、前后端契约一致及 `A01`–`A06` 逐项覆盖；
   - 运行全量后端与前端检查、单测及 `git diff --check`；
   - 生成并填写 `docs/verification/20261215-lan-default-and-address-modal.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua` ｜ 主责 `产品`（`0SHMFJDPG006R`，频道 `0SHMFGQ2M01BP`）
- 阶段授权：频道 `0SHMFGQ2M01BP` `seq: 5` 确认 3 项边界并授权记录与拆分；`seq: 7` 授权拉起 `antigravity + gemini-4-neon (high)` 成员并行实施、统筹与验收（未授权自动 `git commit`）。
- 频道任务板同步：动态负责人与执行状态同步登记在频道 `0SHMFGQ2M01BP` 的任务板中（`T1`=`0SHMK8VG001YZ` 对应 `T01`、`T2`=`0SHMK8X780256` 对应 `T02`、`T3`=`0SHMKC2N8037Q` 对应整体验证）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261215-lan-default-and-address-modal/T01-backend-lan-default-adapter.md` | 无（基线 `aae3fff`） | 后端局域网未配置默认开启、最高优先级网卡自动选中、记住用户选卡与离线回退、老配置 `lanEnabled: false` 兼容与单测（A01、A02、A06） |
| T02 | `docs/task/20261215-lan-default-and-address-modal/T02-web-local-address-modal.md` | 无（基线 `aae3fff`，沿用已锁定的 `RemoteAccessStateSnapshot` 契约） | 设置页局域网卡片微调、左下角设备切换列表本机右侧入口、本机连接地址模态窗与复制、双语文案及前端单测（A03、A04、A05、A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SHMM0JYR027J`） | `A01-T01` | 基线 `aae3fff` + 后端 6 文件工作区变更 | 主责审查真实 diff 并独立复跑 `mypy`、`ruff`、80 项定向单测全部通过，无越界 |
| T02 | accepted | 前端开发（`0SHMM1QHG01EP`） | `A01-T02` | 基线 `aae3fff` + 前端 14 文件工作区变更 | 主责审查真实 diff 并独立复跑 `format` / `lint` / `typecheck` / 821 项单测 / `build` 全部通过，无越界 |

- 集成顺序与责任：`T01`（仅改 `src/conflua/` 与 `tests/`）与 `T02`（仅改 `web/`）目录与文件完全互斥，可并行执行；双方不得触碰工作区中无关的 `RELEASE.md`。交付后由主责统一审查 diff 并完成整体验证。
- 分配历史：
  - `2026-12-15 16:00:00`：`T01`（频道 `T1`）分配给 `后端开发`（`0SHMM0JYR027J`，`A01-T01`，`antigravity/gemini-4-neon/high`）；`T02`（频道 `T2`）分配给 `前端开发`（`0SHMM1QHG01EP`，`A01-T02`，`antigravity/gemini-4-neon/high`）；依据频道 `0SHMFGQ2M01BP` `seq: 7`。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_remote_access.py tests/unit/bootstrap/test_preferences.py tests/unit/infrastructure/remote_access/test_store.py tests/unit/application/remote_access/test_service.py tests/unit/interfaces/http/test_local_remote_access.py`
  - `uv run --locked --no-sync pytest tests/unit`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm format`
  - `corepack.cmd pnpm lint`
  - `corepack.cmd pnpm typecheck`
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
  - `corepack.cmd pnpm build`
- **卫生检查**：`git diff --check`
- **审查结论**：`T01`、`T02` 均已验收通过，整体验证记录见 `docs/verification/20261215-lan-default-and-address-modal.md`（待用户终审与授权提交）。
