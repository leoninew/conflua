# Verification / 验证：lan-direct-access

最后修改时间: 2026-12-07 10:40:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 关联意图与计划：`docs/intent/20261207-lan-direct-access.md`、`docs/plan/20261207-lan-direct-access.md`（方案修订 `r1`，基线 `develop@16cedcc`）。
- `C-S1-T04-01` 独立验收。09:57–10:14 在 Windows 工作区 `develop@16cedcc` 上核验 T01/T02/T03 的未提交实现。`git diff HEAD` 涉及 36 个已跟踪文件。另有 8 个新增产品/测试文件、20 个三阶段计划相关文档。核对了入口包装、配对和撤销、静态挂载、前端路由与设置组件，新增文件也计入验收。
- 使用生产 `LocalApiServer` 和 `build_app(enable_local_remote_access=True)` 挂载本次生成的 `web/dist`。独立临时根 `conflua-t04-1ax_60mv` 内放置两套 Chrome profile、应用数据库、授权库、偏好、`runtime.json` 和房间目录。后端 PID `3088`，回环 `127.0.0.1:10743`，由回环控制面热开 `0.0.0.0:10746`。Playwright 驱动 Chrome `158.0.8127.108` 通过真实 WLAN `192.168.31.125:10746` 访问。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过（双端口） | 初始 `disabled`，回环 `PUT /local/remote-access/lan/config` 后 `listening`。WLAN `/` 返回 `307 Location: /static/`，落点 `200`。回环 `POST /local/remote-access/lan/enabled` 关闭耗时 202 ms，响应后首轮 WLAN、回环对 10746 的 TCP 连接均失败。相同进程内再次开启和关闭成功。 |
| A02 | LAN 浏览器通过，Gate 隔离通过服务层实测 | 空 profile 自动进入 `/static/remote/pair?redirect=/`，显示目标主机，仅提供配对操作。浏览器与回环 `state.pendingPairings` 的 6 位码相同，来源 `lan`。回环工作台在设置页外显示第二个设备的审批提醒和确认码。批准后原浏览器收到 `conflua_lan_grant`，`HttpOnly=true`、`SameSite=Lax`、`Secure=false`，有效期约 365 天。刷新、新标签、以同一 profile 重启 Chrome 均直接进入工作台。 |
| A03 | 通过（功能与边界实测） | LAN 授权浏览器新建、改名、读取房间与频道，成功状态分别为 `201/200/200`。另一标签页通过 `event/stream` 收到新消息。设置页显示常规与 Agent 设置，本机连接卡和路径选择按钮均隐藏，`/api/app` 的可见性标记为假。无 Grant 为 `401 grant_missing`、WS `4401 grant_missing`。有无 Grant 访问 LAN 管理状态均 `403`。带有效 Cookie 的跨源 PATCH 和 WS 分别返回 `403 origin_forbidden` 和 `4403 origin_forbidden`。 |
| A04 | 通过（双设备及活动终端） | 撤销前同时打开目标设备的真实事件、终端 WS 和另一设备的事件 WS，终端收到 `ready` 及 ping 对应的 `pong`。从发出回环 revoke 起，173 ms 内收到 HTTP 200 和两条 `4401 grant_revoked` 关闭帧，182 ms 内工作台自动回到配对页。旧 Cookie 的 HTTP 重试 `401 grant_revoked`，WS 重连 `4401 grant_revoked`。另一设备原事件流继续收帧，页面留在频道，业务 GET 返回 `200`。Gate Grant 仍可验证。 |
| A05 | 复验通过 | 空偏好首次开启即选择物理 WLAN，虚拟隧道排第二。4 个私网地址均可见，手选后链接与二维码更新。首轮已验证消息发布与剪贴板降级。 |

### 实测范围与证据

- 回环 `/api/room` 在热开前、撤销后和热关后均为 `200`，回环 `/lan/access` 为 `404`。临时 `runtime.json` 在热关前后逐字节一致，`read_runtime_endpoint` 解析为同一回环 URL。源代码 CLI 使用该 URL 读到测试房间，携带测试会话身份的 `member catalog` 返回预期成员。真实 stdio MCP 使用同一绑定身份，在 `disabled → listening → disabled` 三个状态连续 `room_list` 成功。实测使用浏览器和生产后端，桌面原生窗口未单独启动。
- 房间 `0SEZNR318010Q`、频道 `0SEZNR3E801ZR`。已授权设备创建群组、成员和两条有依赖的任务均为 `201`，返回的依赖 ID 正确。成员树、任务、技能与队列读取均为 `200`。上传 3×2 PNG 为 `201`，随后读图为 `200`。终端使用临时库中专设的离线会话绑定，走真实终端路由和订阅。隔离用户配置下的部分外部 Agent 模型目录返回 `503 session_model_unavailable`，本轮未用个人账号运行 Agent 推理。
- Gate 粒度使用同一真实授权库。测试通过 `RemoteAccessService.register_pair_request`、`approve_pairing` 为同实例、同指纹生成独立 Gate Grant。回环快照同时显示两个 LAN Grant 与一个 Gate Grant。撤销目标 LAN 后三条记录分别为 `lan/revoked`、`lan/active`、`gate/active`。Gate 服务层验令牌在撤销前后都成功。覆盖到 Gate 服务与存储，公网 Gate 浏览器配对链路未实跑。
- WLAN HTTP 下浏览器报告 `isSecureContext=false`，`crypto.randomUUID` 和 `navigator.clipboard` 均为 `undefined`。工作台提交消息返回 `201`，请求带有效 v4 UUID，第二个标签页从 WS 收到该消息。点击复制消息后，真实 `execCommand('copy')` 收到相同正文并返回 `true`。分享链接位于回环管理页，在此禁用 Clipboard API 后点击复制，同一降级路径返回 `true`，文字与当前链接匹配。
- 设置选择器包含自动及 4 个地址。手选 `192.168.31.125`、随后选 `172.30.208.1`，链接逐次更新。重新打开设置页保留选择，两次悬浮显示的二维码 SVG `path` 不同。

## Check results / 检查结果

下表为首轮结果。修复后的全量门禁见次节。

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run ruff check` | 通过，`All checks passed!` |
| `uv run ruff format --check` | 通过，844 个文件格式正确 |
| `uv run mypy src tests` | 通过，374 个源文件无类型问题 |
| `uv run pytest -q tests/unit tests/integration tests/thread` | 861 passed，24.21 s |
| `web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck` | 三项分别退出 0 |
| `web/` 下 `corepack.cmd pnpm run test` | 73 个测试文件，590 passed |
| `web/` 下 `corepack.cmd pnpm run build` | 退出 0。Vite 转换 3062 个模块，产出 `index-GyFKELiv.js`，报告分块体积提示 |
| `git diff --check`，工作区边界 | 通过。未跟踪清单中均为计划文档、实现或测试文件。`mobile/`、`gate/` 无 Git 变更。`.env.dev` 验收前后 SHA-256 一致 |
| 临时环境清理 | 后端进程正常退出（退出码 0）。复查两个端口监听数为 0，临时目录已删除，按本次 profile 检查无残留浏览器进程 |

## 修复复验（频道 `#30`）

- 全新临时根 `conflua-t04-retest-z9tznv5y`，后端 PID `3888`。回环 `127.0.0.1:9279` 的 `PUT /local/remote-access/lan/config` 只提交 `enabled=true`、`port=9288`。首次返回 `selectedHost=192.168.31.125`，`pairingUrl=http://192.168.31.125:9288/`。列表首项是 `WLAN`（`preferred=true`），第二项是 `et_10_vgi4`（`10.126.126.4`，`preferred=false`），随后是两个 vEthernet 地址。设置页手选隧道后链接随之更新，刷新后二维码 SVG 路径与 WLAN 的不同。
- 新 Chrome profile 从物理 WLAN 打开根路径并加载本轮 `index-L98AJ1RO.js`。从导航开始直到配对表单出现后再观察 4.1 秒，根路径返回 `307`，`/lan/access` 返回 `200`，`/api/app` 的请求数与 HTTP 401 响应数均为 0。六位码与本机待审记录一致。批准后收到 `HttpOnly`、`SameSite=Lax`、期限 365 天的 LAN Cookie。刷新、重启 Chrome 并打开新标签后均进入同一频道，待审批列表为空。
- 另以独立 Cookie Jar 完成配对领取，使用只读 SQLite 连接逐次读取该 Grant 的 `first_used_at` 和 `last_seen_at`。初值均为 `NULL`。使用同一有效 Cookie，跨源 POST 返回 `403 origin_forbidden` 后两列仍为 `NULL`，跨源事件 WS 返回 `4403 origin_forbidden` 后也均为 `NULL`。随后合法 GET 返回 `200`，两列均首次写入 `2026-12-07T02:35:29.718722+00:00`。
- 浏览器频道处于活动状态，另一事件 WS 已收到首帧。回环撤销后 41 ms 收到 `4401 grant_revoked`，44 ms 时 Chrome 已返回配对页。回环关闭监听返回 `disabled`，WLAN 与回环访问 9288 均收到 `WSAECONNREFUSED (10061)`，回环业务端口仍返回 `200`。
- 后端 `uv run ruff check` 通过，`uv run ruff format --check` 通过（845 个文件），`uv run mypy src tests` 通过（375 个源文件），`uv run pytest -q tests/unit tests/integration tests/thread` 为 **869 passed**，26.36 s。
- 前端 `web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` 均退出 0。Vitest **75 个文件、599 passed**。Vite 构建成功，保留分块体积提示。`git diff --check` 通过，`.env.dev` 的 SHA-256 与首轮一致。
- 收尾确认两个端口的监听数均为 0，测试后端与 Chrome 已退出。首次临时目录清理遇到 `update.lock`，核实持锁更新器的用户目录属于本轮实例后终止该进程，已删除测试数据库、Chrome profile 和临时根。

## Risks and conclusion / 风险与结论

- 首轮 `#21` 报告虚拟隧道被选作默认地址，`#22` 确认为必改。本轮在同机空偏好下验证了 `#27`、`#28` 交付后的行为，原 A05 阻塞已解除。结合首轮端到端与本轮回归证据，阶段 1 独立验收通过。
