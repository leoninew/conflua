# Intent / 意图：lan-default-and-address-modal

最后修改时间: 2026-12-15 15:56:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：
  1. 在提交 `7f6d951c` 中，局域网访问改为默认不选中任何网卡且默认停用监听，导致新装或未配置过的桌面端必须进入「设置 → 连接」手动挑网卡才能开启局域网直连，而原本用于评选最佳物理私网网卡的 `active_lan_interfaces()` 排序算法仅停留在下拉排序上未被自动采用。
  2. 用户日常需要把本机设备的局域网（LAN）或网关（Gate）连接地址发给手机或其他 PC 添加连接，目前必须切到「设置 → 连接」分别在「局域网」与「网关」两张卡片里复制，路径较深。
- **目标**：
  1. **恢复默认推荐与自动监听，并记住用户选择**：对未配置过局域网的新状态默认开启局域网监听，并默认展示与生成最高优先级活跃网卡的连接地址；用户手动切换网卡后持久化记住该选择，用户显式停用后亦持久记住停用状态。
  2. **本机连接地址快捷入口**：在左下角设备切换列表顶部的**本机设备**行右侧新增图标入口，点击打开轻量模态窗，集中展示本机在局域网（LAN）和网关（Gate）上的当前连接地址与状态，并支持一键复制。
- **约束**：
  - 底层 LAN Listener 沿用现有 `0.0.0.0:<lan_port>` 监听机制，不改为单网卡 IP socket 绑定，选中网卡决定展示与复制用的首选 LAN 地址；
  - 存量老配置（已落盘 `lanEnabled: false`）保持尊重，**仅对未配置过 `lanEnabled` 的新状态**默认开启局域网监听；
  - 连接地址模态窗保持轻量化只读展示（不内置二维码、网卡切换或网关管理表单），通过「连接设置」快捷跳转承接配置修改；
  - 遵守 `docs/design/terminology.md` 统一术语（设备 / 网关 / 局域网）。

## Scope / 范围

### 包含
1. **后端（局域网默认态、自动选卡与持久化语义）**：
   - `StoredRemoteAccessPreferences.lan_enabled` 区分「未设置（`None`）」与「显式停用/启用（`False` / `True`）」；
   - `create_desktop_remote_access` 仅在 `preferences.json` 尚未显式记录 `lanEnabled` 时默认初始化并持久化 `lanEnabled: true, lanHost: ""`，同时移除旧的“启动时将 `lanEnabled && !lanHost` 强制置为 `false`”逻辑；
   - `snapshot_to_bridge_dict` 在 `config.lan_enabled` 为 `True` 时恢复回退选中逻辑：优先匹配用户已记住的 `config.lan_host`，若为空或该 IP 当前不在线，自动回退选中 `active_lan_interfaces()` 排序首项（最高优先级网卡）；当 `config.lan_enabled` 为 `False` 时 `selectedHost` 与 `pairingUrl` 均为 `None`；
   - 补齐并更新单元测试（全新默认开启、记住用户选卡、已选网卡离线回退、显式停用持久保留、存量 `lanEnabled: false` 不被强制打开）。
2. **前端（设置页适配 + 设备切换列表本机右侧入口与连接地址模态窗）**：
   - 审视并微调 `RemoteLanAccessCard.vue`：默认展示已选中的最高优先级网卡；明确停用选项文案（如「不启用」/ `Disabled`），且在已启用但当前无活跃网卡时仍允许切回停用；
   - 在 `DesktopPeerSwitcher.vue` 下拉菜单顶部的**本机设备**行右侧添加快捷图标入口（在 `remoteAccessBridge.available` 可用时展示），点击不触发切换本机、关闭菜单并打开连接地址模态窗（无论当前工作区停留在「本机」还是已切换到远端设备均可用）；
   - 新增轻量模态窗 `LocalConnectionAddressDialog.vue`（经 `desktopPeerSwitcher.ts` 与 `DesktopPeerModals.vue` 统一管理），打开时主动刷新本机连接状态，展示当前生效的**局域网**与**网关**连接地址、运行状态、一键复制按钮（支持非安全上下文剪贴板降级与反馈）及「连接设置」跳转入口；
   - 补齐中英文 i18n 文案与前端单元测试（纯地址解析逻辑与弹窗控制器状态）。

### 不包含
- 不修改 `active_lan_interfaces()` 网卡过滤与优先级排序算法本身；
- 不改变 `LanAccessListener` 的 `0.0.0.0:<lan_port>` 监听绑定方式与 LAN 配对鉴权协议；
- 连接地址模态窗不展示二维码、未启用的其他网关列表或多张备选网卡列表，不在弹窗内提供网卡/网关写操作；
- 不改动移动端 Android 壳或远程（非本机）Web 客户端的 `RemoteInstanceButton` 菜单。

## Acceptance criteria / 验收标准

- **A01（全新状态默认监听与最高优先级网卡）**：在无 `preferences.json` 或 `remoteAccess` 未配置 `lanEnabled` 的新状态下启动 `create_desktop_remote_access` 并运行 `runtime.start()`，局域网默认开启并监听 `0.0.0.0:<lan_port>`；`remote_access_get_state()` 返回 `lan.enabled === true`、`lan.selectedHost` 为 `active_lan_interfaces()` 排第一的网卡 IP、对应项 `preferred === true` 且 `lan.pairingUrl` 为 `http://<selectedHost>:<port>`。
- **A02（记住用户选择、失效回退与老配置尊重）**：
  - 用户手动选择某张网卡（如次优网卡）后，持久化 `lanHost` 与 `lanEnabled: true`，重启后只要该网卡活跃仍选中该网卡；
  - 若已记住的 `lanHost` 当前不在活跃网卡列表中且 `lanEnabled === true`，界面与接口自动回退展示当前最高优先级网卡，同时不抹掉已保存的 `lanHost`（该 IP 恢复在线后可重新命中）；
  - 用户主动切回停用或存量配置已落盘 `lanEnabled: false` 时，重启后保持 `lan.enabled === false`、`selectedHost === null`、`pairingUrl === null`，不被自动重新开启。
- **A03（设置页局域网卡片体验一致）**：设置页「局域网」卡片默认选中并显示最高优先级网卡及可复制地址；下拉框首项清晰表达停用语义，切换任意网卡可保存记住，切换停用可关闭监听；即使当前无活跃私网网卡但局域网处于开启状态，仍可将其停用。
- **A04（本机设备右侧快捷入口）**：PC 本地/桌面端打开左下角设备切换菜单（含展开侧栏与收起 rail 两种形态），在顶部本机设备行右侧显示连接地址入口按钮（当 `remoteAccessBridge.available` 为 `true` 时）；点击该入口不会触发切回本机，自动关闭下拉菜单并打开连接地址模态窗；当前处于远端设备上下文时点击同样展示**本机设备**的连接地址。
- **A05（连接地址模态窗展示与复制）**：模态窗打开时刷新本机状态，分区展示「局域网」与「网关」当前状态徽标、补充名称（网卡名 / 网关名）、完整可复制地址及一键复制按钮（复制成功有状态切换/提示，失败有降级错误反馈）；任一通道未启用、无可用网卡或报错时展示清晰不可用原因；底部提供直达本机连接设置页的快捷入口。
- **A06（质量门禁与测试）**：后端 `mypy`、`ruff check`、`ruff format --check`、`pytest tests/unit` 与前端 `format`、`lint`、`typecheck`、`test`、`build` 全部通过，且覆盖上述新增与变更路径的单元测试。

## Workload and decomposition / 工作量与拆分

- 本变更横跨**后端局域网配置持久化/快照逻辑**（`src/conflua/` + `tests/`）与**前端设备切换入口/模态窗/设置页**（`web/`），目录完全隔离、接口契约仅复用既有 `RemoteAccessStateSnapshot` 结构（无破坏性字段变更），拆为 **2 个可并行实施的子任务**，交付后由主责统一集成与整体验证：
  - `T01`：`backend-lan-default-adapter`（后端默认态、自动选卡、回退与老配置兼容 + 后端单测，覆盖 A01、A02、A06）
  - `T02`：`web-local-address-modal`（设置页停用文案与边界微调、设备切换列表本机右侧入口、连接地址模态窗、中英文文案与前端单测，覆盖 A03、A04、A05、A06）

## Questions and decisions / 未决问题与决定

已在频道 `0SHMFGQ2M01BP`（`seq: 4` → `seq: 5`）全部确认：
1. **底层 Socket 监听方式**：沿用现有 `0.0.0.0:<port>` 监听，由选中网卡决定展示与复制地址（`seq: 5` 确认采纳推荐方式）。
2. **存量老配置迁移**：仅对未配置过 `lanEnabled` 的新状态默认开启，已显式落盘 `lanEnabled: false` 的存量配置保持尊重不被强制开启（`seq: 5` 确认）。
3. **连接地址弹窗内容**：保持轻量化，仅展示当前生效的局域网地址 + 当前启用的网关地址 + 状态 + 一键复制 + 前往连接设置，不包含二维码、未启用网关列表或多网卡列表（`seq: 5` 确认采纳推荐方式）。

## Risks and review / 风险与审查记录

- **风险 1（Reka UI 下拉菜单内嵌套交互）**：在 `DesktopPeerSwitcher.vue` 中不能把 `<button>` 嵌套进 `<DropdownMenuItem>`，否则破坏无障碍语义且点击会冒泡触发 `chooseLocal`；需使用同级容器包裹两个独立的 `DropdownMenuItem`（或明确隔离触发元素与关闭行为），并将模态窗挂载在 `DesktopPeerModals.vue` 中以免菜单关闭卸载弹窗。
- **风险 2（单测与 `preferences.json` 写入顺序）**：`create_desktop_remote_access` 中必须先读取原始 `stored_remote` 判断 `lan_enabled is None`，再执行 `store.save_config(...)`，防止 `save_config` 先把 `lanEnabled: false` 落盘冲掉「未配置」信号；同时需复核既有 `test_remote_access.py`、`test_local_remote_access.py` 对新默认态的断言。
- **用户确认与授权**：频道 `0SHMFGQ2M01BP` `seq: 3` 提出需求，`seq: 5` 确认全部 3 项边界并授权按 SpecFlow 记录意图、制定计划与拆分任务（尚未授权直接派发实施或 `git commit`）。
