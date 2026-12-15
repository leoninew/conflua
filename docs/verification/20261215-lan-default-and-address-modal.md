# Verification / 验证：lan-default-and-address-modal

最后修改时间: 2026-12-15 16:54:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：对照 `docs/intent/20261215-lan-default-and-address-modal.md`（`Accepted`）与 `docs/plan/20261215-lan-default-and-address-modal.md`（`Accepted`，`r1`）完成全量真实 `git diff` 审查，所有变更严格落在规划范围之内，零越界修改，工作区原有无关改动 `RELEASE.md` 保持原样未触碰，未执行 `git commit`。
- **子任务交付与集成核对**（基线 `aae3fff`）：
  - **`T01`（`A01-T01`，频道 `T1` / `0SHMK8VG001YZ`，执行者 `后端开发` `0SHMM0JYR027J`）**：交付后端 3 个源码文件 + 3 个测试文件（`preferences.py`、`config_store.py`、`bootstrap/remote_access.py`、`test_preferences.py`、`test_store.py`、`test_remote_access.py`），主责审查真实 diff 并独立复跑全量后端检查通过，已验收（`accepted` / `done`）。
  - **`T02`（`A01-T02`，频道 `T2` / `0SHMK8X780256`，执行者 `前端开发` `0SHMM1QHG01EP`）**：交付前端 11 个修改文件 + 3 个新增文件（`AppIcon.vue`、`RemoteLanAccessCard.vue`、`DesktopPeerSwitcher.vue`、`desktopPeerSwitcher.ts`、`desktopPeerModals.ts`、`DesktopPeerModals.vue`、`localConnectionAddresses.ts`、`LocalConnectionAddressDialog.vue`、`zh-CN.ts`、`en.ts` 及 4 个前端单测文件），主责逐文件审查代码、确认无嵌套 `DropdownMenuItem`、确认 `.remote-text-link` 全局样式与 `#settings-remote-lan` 路由及 `AppSelect` 空占位兼容无误，并独立复跑全量前端门禁与构建通过，已验收（`accepted` / `done`）。
  - **界面精简与范本对齐（`seq: 14–24` 用户审阅反馈 + Ardot `design system` 与左下角多端点设备树范本对齐）**：主责直接收口弹窗视觉——保持 `AppDialog.vue` 与 `overlays.css` 零改动，去掉等宽字体与嵌套卡片/文本框，完全借鉴左下角同时存在局域网与网关的设备树结构（顶部 `monitor` 图标 + 本机设备名 + 左侧 `1px` 细树干），严格收敛到 14/12 字号与对应行高 token（设备名与地址正文用 `14px` `--font-size-body` / `--line-height-body`，不可用提示、全局 `.device-live-status` 实时在线状态、报错及底部「连接设置」链接用 `12px` `--font-size-caption` / `--line-height-caption`，图标对齐 `16px`），右侧固定 `28px` 槽位无框 `copy`/`check` 图标按钮，同步更新 `localConnectionAddresses.ts`（`liveState` 映射）与单测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/application/dto/preferences.py` 将 `lan_enabled` 改为 `bool | None = None`；`src/conflua/bootstrap/remote_access.py` 在 `create_desktop_remote_access()` 先读原始偏好再初始化 `lanEnabled=True, lanHost=""` 并移除旧强制关闭逻辑，`snapshot_to_bridge_dict()` 在 `lan_enabled=True` 时回退选中 `hosts[0]`。单测 `test_create_desktop_remote_access_enables_lan_by_default_and_listens_on_start`、`test_create_desktop_remote_access_enables_lan_when_gate_config_lacks_lan_enabled` 实测覆盖默认 9082、真实 `LanAccessListener` 监听及 `pairingUrl` 生成。 |
| A02 | 通过 | `test_lan_remembers_selected_adapter_falls_back_when_offline_and_recovers` 验证手选次优网卡持久记住、离线时自动回退最高优先级网卡且不覆写 `lanHost`、无活跃网卡时返回 `None`、原网卡恢复后重新命中；`test_lan_respects_explicit_disable_and_legacy_disabled_config_across_restarts` 验证存量 `lanEnabled: false`、清空 `host=""` 与 `set_lan_enabled(False)` 重启均保持停用；`test_stored_remote_access_preferences_distinguishes_unset_and_explicit_lan_enabled` 与 `test_config_store_maps_unset_and_explicit_lan_enabled_safely` 覆盖存储层映射。 |
| A03 | 通过 | `web/src/domains/settings/RemoteLanAccessCard.vue` 将 `NO_HOST` 文案更新为 `remoteAccess.lanDisabledOption`（「不启用」/ `Disabled`），禁用条件放宽为 `busy || (!lan.addresses.length && !lan.enabled)`，并在 `lan.enabled && !lan.selectedHost` 时传 `""` 保持占位且确保切回停用可触发回调；`web/tests/i18n.test.ts` 校验双语文案。 |
| A04 | 通过 | `web/src/components/AppIcon.vue` 注册 `link`（`Link2`）；`web/src/domains/remote/DesktopPeerSwitcher.vue` 以 `.peer-menu-local-row` 包裹两个同级 `DropdownMenuItem`，右侧入口在 `remoteAccess.available.value` 时展示，点击触发 `openAddresses()` 不触发 `chooseLocal`，展开侧栏与收起 rail 共用菜单；`web/tests/domains/remote/desktopPeerSwitcher.test.ts` 与 `DesktopPeerModals.test.ts` 验证开关与互斥流转。 |
| A05 | 通过 | `web/src/domains/remote/localConnectionAddresses.ts` 与 `LocalConnectionAddressDialog.vue` 复用左下角多端点设备树样式（本机设备根节点 + 左侧细树干 + `16px` 通道图标 + 常规无衬线 `14px` `--font-size-body` 单行省略地址 + `12px` `--font-size-caption` 全局 `.device-live-status` 实时在线/连接中/离线/异常状态与提示 + 右侧固定槽位无框 `copy`/`check` 图标按钮），打开时 `bridge.refresh(true)`、无缓存 loading，复制复用 `useTimedCopy` + Toast 降级，底部提供「连接设置」直达 `#settings-remote-lan`；`web/tests/domains/remote/localConnectionAddresses.test.ts`（5 项）覆盖 `liveState` 与全部通道分支。 |
| A06 | 通过 | 全量后端（`mypy`、`ruff check`、改动文件 `ruff format --check`、`pytest tests/unit tests/thread/test_lan_access_thread.py` 1104 passed）与全量前端（`format`、`lint`、`typecheck`、`test` 111 files / 820 passed、`build`）及 `git diff --check` 均独立实跑通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 449 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check <6 个后端改动文件>` | 通过（`6 files already formatted`；注：全仓 `ruff format --check .` 存在基线已有无关文件 `src/conflua/application/members/sessions.py:506` 未格式化，不在本任务范围未改动） |
| `uv run --locked --no-sync pytest tests/unit tests/thread/test_lan_access_thread.py` | 通过（`1104 passed in 27.29s`） |
| `web/`: `corepack.cmd pnpm format` | 通过（`All matched files use Prettier code style!`） |
| `web/`: `corepack.cmd pnpm lint` | 通过（0 errors / 0 warnings） |
| `web/`: `corepack.cmd pnpm typecheck` | 通过（`vue-tsc --build` 退出码 0） |
| `web/`: `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color` | 通过（`111 passed (111)`，`820 passed (820)`，零警告） |
| `web/`: `corepack.cmd pnpm build` | 通过（`vite build --mode prod`，8.10s） |
| `git diff --check` | 通过（退出码 0） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部验收标准 `A01`–`A06` 通过，前后端代码与单测及生产构建均已独立验证无回归，准予交付用户终审。
- **已知非阻断说明**：
  1. 桌面 GUI 真实窗口下点击左下角设备切换列表右侧图标、切换多网卡与剪贴板交互建议由用户在本地桌面端做一次轻量视觉与手感复核；
  2. 工作区存在与本任务无关的未提交改动 `RELEASE.md`，以及基线中已存在的 `src/conflua/application/members/sessions.py` 格式化差异，本轮均严格保持原样未修改。
- **后续动作**：待用户确认是否提交（建议提交信息：`feat(remote): restore default LAN adapter selection and add local address dialog`）以及是否保留或清理本次临时拉起的 `后端开发`、`前端开发` 会话。
