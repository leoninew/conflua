# Verification / 验证：desktop-remote-peer-proxy

最后修改时间: 2026-12-07 13:07:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 关联意图与计划：`docs/intent/20261207-desktop-remote-peer-proxy.md`、`docs/plan/20261207-desktop-remote-peer-proxy.md`（方案修订 `r1`，前置阶段 `20261207-lan-direct-access`）。
- `#14` / `C-S3-T04-01` 于 2026-12-07 在 Windows 工作区 `develop@0b95dc4` 核验 T01、T02、T03 的未提交变更。独立测试通过，本报告交主责审定。
- PC-A 使用回环 `127.0.0.1:12706` 和 LAN 端口 `12731`。PC-B 使用回环 `127.0.0.1:12652` 和 WLAN `192.168.31.125:12730`。两进程各有独立数据目录，分别挂载本轮构建的 `web/dist`。在测试库中复制初始房间后，两边的房间和默认频道 ID 相同。
- PC-B 同时作为 PC-C，通过仓库原版 Go Gate 的真实 TLS 隧道上线。Gate 地址为 `https://127.0.0.1:14069`，测试 CA 仅供测试进程使用，TLS 证书校验开启。Chrome 使用独立 profile。目录选择、待审批回调及退出回调使用模拟 `window.pywebview.api`，审批状态来自真实 PC-A。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 本机与 LAN 往返捕获的 9 次主框架导航均在 PC-A 回环 Origin。Gate 工作台和渲染图片也保留该 Origin。经 PC-A 的真实 LAN 入口，已配对客户端读取普通房间为 `200`，访问 `/local/remote-peers` 和 `/local/remote-proxy/{targetId}/api/room` 均为 `403 local_only`。非 `/api/*` 的本机代理路径为 `404`。路径穿越、非法 LAN 目标与远端 scope 由现有自动化守卫用例核验。 |
| A02 | 通过 | Chrome 添加 `B-LAN` 并显示六位码，与 B 的 `accessMode=lan` 待审批记录一致。批准后页面自动切入 B。通过 LAN 代理创建房间和频道均为 `201`，B 有新房间，A 没有。Chrome 上传并发布图片，事件流收到消息，只读终端收到 `ready` 和 `pong`。打开远端设置成功。新建房间时目录按钮由本机可见且可调用，变为 B 隐藏，切回本机后恢复。 |
| A03 | 通过 | Chrome 添加 `C-Gate` 的 HTTPS 地址和 `instanceId`，再次显示与 B 的 `accessMode=gate` 记录匹配的六位码。批准后自动切入，PC-A 的 Gate 客户端按实例名领取 `conflua_grant_<instanceId>`。两条目标各有独立授权。经 Gate 改名的频道经 LAN 可读，Gate 图片解码为 `7×9`，队列返回 `200`，事件和终端 WS 均可用。撤销 LAN 后，原 Gate 终端保持连接。 |
| A04 | 通过 | 同房间同频道的草稿、未读点和已读序号按目标隔离，任务面板在 LAN、Gate、本机间分别恢复。本机配对通知和退出确认在 B 工作台仍可用。B 撤销 LAN 后，两条活跃 LAN WS 均以 `4401 grant_revoked` 关闭，页面自动提示重配对，一次点击即可回本机。详见下方观测数据。 |
| A05 | 通过 | 后端四项、前端五项、Git 卫生检查及上述双进程场景通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run ruff check`、`uv run ruff format --check` | 均退出 0。格式检查覆盖 857 个文件。 |
| `uv run mypy src tests` | 387 个源文件，零错误。 |
| `uv run pytest -q tests/unit tests/integration tests/thread` | 928 项通过，26.68 秒。另复跑 `test_guard_paths_credentials_and_transport_errors` 与 `test_peer_service.py`，39 项通过，0.97 秒。前者覆盖拒绝路径，后者覆盖公网明文等非法地址。 |
| `web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` | 五项均退出 0。Vitest 80 个文件、623 项通过。Vite 转换 3,073 个模块，产物含 `index-D6LpOpKR.js`，有主 JS 分块体积提示。 |
| `git diff --check` 与范围 | 差异检查通过。`git diff HEAD --name-only -- mobile gate .env.dev` 与上述路径的未跟踪文件列表均为空。`.env.dev` 前后 SHA-256 均为 `C4F3C270336A5798EFA7C1B075D8FFC2A5E2435A781C80B1802073D8248CC3C5`。 |

### 双进程观测数据

1. **图片与事件**。浏览器经 LAN 上传 76 字节 PNG 并发布消息，两次 POST 均为 `201`。消息原文为 `S3 LAN image ![image](/api/channel/0SF0TVCK401VX/image/img-8946e8a6419f4e93af8c40d4bdb60ea7)`。浏览器的 `img.src` 使用当前目标的 `/local/remote-proxy/{targetId}/api/channel/.../image/...`，LAN 与 Gate 下均解码为宽 7、高 9 像素。LAN 事件流首批 `nextEventId=12`，随后收到事件 14。LAN 创建任务，Gate 创建依赖它的任务，LAN 列表可见两项。
2. **同 ID 隔离**。房间 `0SF0TVCK401VW`、频道 `0SF0TVCK401VX` 在 A、B 相同。A 填入 `A draft T04`，切到 B 时编辑框为空，填入 `B draft T04` 再切回 A，恢复 A 的草稿。浏览器停在辅助频道时，B 的测试成员向默认频道发布第 3 条消息。B 显示未读点，A 的同 ID 频道没有，切回 B 仍显示。阅读后未读点消失，LAN 的 `seen-seq` 从 2 推进到 3，本机同频道的键仍为空，Gate 读后另存为其目标前缀下的 3。LAN 任务面板改为 DAG 后，Gate 和本机仍显示列表，切回 LAN 恢复 DAG。
3. **本机提醒与退出**。停留在 `B-LAN` 时，通过 A 的真实 LAN 入口发起新配对，再触发桌面通知回调。页面显示 A 的申请设备名及匹配的确认码。模拟原生退出事件（1 个活动会话）返回 `true` 并弹出本机确认框，取消后 `cancel_exit` 调用一次，仍停留在 B。测试申请经 A 拒绝后返回 `200`。
4. **撤销与恢复**。并发保持 LAN 事件、LAN 终端和 Gate 终端连接。从 B 发出撤销请求起计，LAN 事件在 2.8 ms、LAN 终端在 16.6 ms 收到 `4401 grant_revoked`，26.6 ms 时已观察到 `Pair with B-LAN` 对话框。原 Gate 终端仍回复 `pong`，Gate 房间接口为 `200`，LAN 房间接口为 `401`。B 的两个授权分别显示 `gate=active`、`lan=revoked`。点击一次 `Return to this PC` 即恢复 `PC-A workspace` 和频道编辑框。

## Risks and conclusion / 风险与结论

- 按 `#63` 分配的测试范围，A01–A05 通过。桌面窗口行为验证到 Chrome 调用桌面桥的边界。只读终端使用 B 临时库的离线测试会话，通过生产订阅验证 `ready`、`ping/pong` 与撤销断流。
- 清理后复查了 PC-A、PC-B 和 Gate 的 PID，残留数为 0。五个测试端口均无监听，测试根目录及 Chrome profile 已移除，使用该 profile 的 Chrome 进程数为 0。
- 独立深度审查（`#17` `S3-R01`，`#64`）一次通过（0 Blocker / 0 Major），所记录的 3 项不阻塞 Minor（`PeerError` 错误码双语文案补全、WS 401 `content-encoding` 透传、非撤销类错误代际过期转 `canceled`）及 2 项可选优化留作后续小打磨按需处理。
