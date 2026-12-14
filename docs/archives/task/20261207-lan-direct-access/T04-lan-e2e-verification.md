# Task / 子任务 T04：lan-e2e-verification

最后修改时间: 2026-12-07 10:40:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-lan-direct-access.md`、`docs/plan/20261207-lan-direct-access.md`（T04，方案修订 `r1`）
- 交付与验收：对阶段 1（T01/T02/T03）合流代码执行独立审查、全量质量门禁与真实局域网直连端到端复验，回填 `docs/verification/20261207-lan-direct-access.md`（对应 `A01`–`A05`）。
- 工作范围与直接依赖：
  - **直接前置**：`T01`、`T02`、`T03` 全部审查接受。
  - **可写范围**：`docs/verification/20261207-lan-direct-access.md` 与本任务文档（发现缺陷时回报主责协调修复，不私自大改业务代码）。
  - **禁止修改**：`mobile/**`、`gate/**`、`.env.dev`。
- 技术方案与检查：
  1. 静态与单测全量门禁：
     - 后端：`uv run ruff check`、`uv run ruff format --check`、`uv run mypy src tests`、`uv run pytest tests/unit tests/integration tests/thread`。
     - 前端：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
     - `git diff --check`。
  2. 端到端场景实测（本机启动桌面/服务端 + 开启 LAN 监听，用独立浏览器上下文或手机局域网访问 `http://<LAN_IP>:<lan_port>`）：
     - 验证 `/` 跳转至 `/static/`、未授权进配对页、6 位确认码一致、桌面批准后持久免重批、全功能可用且管理入口隐藏；
     - 验证直接请求 LAN `/local/remote-access/state` 返回 `403`、伪造跨源 `Origin` 写请求与 WS 握手返回 `403/4403`；
     - 验证打开 `event/stream` 与 `terminal` WS 时桌面点击撤销，WS 立即断流且页面退回配对页，且同设备 Gate 授权不受影响；
     - 验证关闭 LAN 开关后端口立刻关闭、本机 `127.0.0.1` 窗口与 CLI/MCP 零回归。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S1-T04-01`｜执行者：`测试（0SEZM448C01S0）`｜频道任务 `#11`｜授权依据：频道 `0SEYT29PW0113` `#9`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，前置依赖 T01、T02、T03
- 回报位置与渠道：更新本文件与 `docs/verification/20261207-lan-direct-access.md` 并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 接收记录：2026-12-07 09:57，测试接收频道消息 `#17` 的分配，任务 `#11` 登记为 `in_progress`。实际工作区 HEAD 为 `16cedcc`，验收对象包含未提交与未跟踪的实施文件。

## Progress and submission / 进展与交付

- 首轮实测已结束。A05 自动选择虚拟隧道，`#11` 标为 `blocked`。频道 `#21` 已给出步骤与定位，`#22` 确认由架构协调修复。
- 完整证据见 `docs/verification/20261207-lan-direct-access.md`。覆盖 `develop@16cedcc` 上的待提交变更及新增文件，`git diff --check` 通过。后端四项门禁通过（861 测试），前端五项通过（590 测试）。
- 独立实例挂载本次 `web/dist`，Chrome 从物理 WLAN 访问 `192.168.31.125:10746`，控制面为 `127.0.0.1:10743`。记录了配对和免重批、功能读写、跨源拒绝、两设备撤销与热启停。事件及终端 WS 在 173 ms 内收到 `4401 grant_revoked`，浏览器在 182 ms 内退回配对页。临时实例及数据已清理。
- 首轮 Gate 独立授权覆盖真实服务和授权库，浏览器工作台覆盖真实 WLAN。
- `#30` 修复复验通过。空偏好默认选中物理 WLAN，手选链接及二维码随网卡切换。全新 Chrome 首访配对页的 `/api/app` 请求数为 0。跨源写和 WS 拒绝后，两项授权使用时间均保持 `NULL`，合法请求可写入。刷新和重启后免重批，撤销 41 ms 内收 `4401 grant_revoked`，44 ms 内回到配对页，关闭后端口拒绝连接。
- 最终门禁通过（后端 869 项、前端 599 项），临时进程与测试目录已清理。频道 `#32`、`#34` 授权随本任务创建阶段 1 本地提交，由架构核对提交后关闭 `#11` 和父任务 `#1`，以该提交为阶段 2 基线。
