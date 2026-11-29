# 验证：成员实时终端输出抽屉
最后修改时间: 2026-11-29 18:14:00

## 审查状态

Accepted（2026-11-29 18:14 架构终审通过，`A01`–`A04` 全部验收通过，隔离演练与工作区核对零残留；残余观察项已如实归档）。

## 意图与计划对齐

在 Windows 上用独立 Conflua 服务、真实 Codex/Antigravity 和无头 Chromium 验证成员级只读 ANSI 输出、回放、打断及生命周期。质量门禁和浏览器验收覆盖 `A01`–`A04`。依据频道 `seq: 50` 的仲裁，修订 `1` 的双运行时证据继续有效，修订 `2` 增量采用前端全量门禁和定向 Chromium 冒烟验证。[意图](../intent/20261129-member-session-terminal.md) · [计划](../plan/20261129-member-session-terminal.md)

## 子任务交付与集成

| 任务 | 工作区版本 | 核对结果 |
| --- | --- | --- |
| `T01` | `ef36cb9e811ff64e6d2a4ce1d895419351a484af`（18 个文件） | 与已接受版本一致。Hub、两种格式化器和服务单测通过。 |
| `T02` | `3ecdb6d0069e6610cda78a8ffcf0370c28472ba6`（8 个文件） | 与已接受版本一致。终端 WebSocket 13 项单测及运行时联调通过。 |
| `T03` 修订 `1` | `f76725caef6cb9ea538804e5592c23e8d37f0025`（15 个文件） | 两种成员入口与 xterm 交互在生产构建中验证。 |
| `T04` 双运行时快照 | `e061807` + `53850996e2e47e34a80acea0ebfc658d82f55fcc`（41 个文件） | 修订 `1` 全仓质量门禁、隔离双运行时场景和清理通过。 |
| `T04` 补验快照 | `e061807` + `8215dc8557e9a3a38d929ba926aa8e81dad8f941`（43 个文件），`web/` 指纹 `e2ce47588b171589320ab57237e2de937c0e8fcb`（17 个文件） | 修订 `2` 与并存 UX 改动共同构建。当前前端门禁和定向冒烟通过。后端 `T01`、`T02` 指纹与首轮一致。 |

指纹复算方式为按路径排序，将 `<git hash-object --no-filters PATH>  <PATH>` 各行输入 `git hash-object --stdin`。指纹覆盖对应快照的产品和测试文件。

## 修订 1 自动化门禁

| 目录 | 实际命令 | 结果 |
| --- | --- | --- |
| 仓库根 | `git diff --check` | 通过 |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 317 个源文件通过 |
| 仓库根 | `uv run --locked --no-sync ruff check .` | 通过 |
| 仓库根 | `uv run --locked --no-sync ruff format --check .` | 597 个文件通过 |
| 仓库根 | `uv run --locked --no-sync pytest` | 694 项单测通过 |
| 仓库根 | `uv run --locked --no-sync pytest tests/integration -m integration` | 15 项集成测试实际执行并通过 |
| `web/` | `pnpm run typecheck` | 通过 |
| `web/` | `pnpm run lint` | 通过 |
| `web/` | `pnpm run format` | Prettier 只读检查通过 |
| `web/` | `pnpm run test` | 45 个文件、330 项测试通过 |
| `web/` | `pnpm run build` | 通过。Vite 提示入口 JS 约 1,572 kB，超过默认 500 kB 的 chunk 提示阈值。 |

## 修订 1 真实双运行时验收

使用 Playwright 驱动 Chromium `148.0.7778.96`，访问真实 Uvicorn 挂载的 `/static/`（`web/dist`）。通过 HTTP 在隔离频道创建成员并投递测试消息，通过 Chromium 点击抽屉与操作按钮、检查 xterm DOM 和录取 WebSocket 帧。各轮使用独立临时工作目录、SQLite、偏好路径、运行时数据目录与 OS 分配的 `127.0.0.1` 端口。Codex 使用隔离 app-server daemon、`app-server proxy` 及安装在测试目录的 Conflua 插件。Antigravity 连接独立数据目录下的 `agy acp --stdio`。在验收进程内加日志观察历史查询返回与 Hub 退订。

| 验收 | 实际操作和证据 | 结果 |
| --- | --- | --- |
| `A01` · Codex 空态 | 在端口 `11761` 创建 Codex CLI `0.172.0` / `group/gpt-6.1` 成员。从成员树打开终端，首帧为 `ready`、`runtime: codex`、`hasHistory: false`，页面显示等待新活动。试向 xterm 输入字符，录得 0 个客户端终端帧。 | 通过 |
| `A01`、`A02` · Codex 实时流与回放 | 向本频道成员投递执行 PowerShell 的消息，命令先输出 `CDX-STDOUT-FIRST`，等待约 10 秒，再输出 `CDX-STDOUT-LAST`。在命令标题出现后按 `Esc`，旧 WS 关闭且 Hub 释放订阅。重新打开收到 `hasHistory: true` 与 404 字节首个二进制快照，随后收到实时二进制帧。xterm 显示两条独立 stdout、`✓ (10391 ms)`、`CdxReplyOne` 和 `completed`。 | 通过 |
| `A01` · Codex 重启回填 | 等待上轮 `completed` 后依次发送 `Quartz`、`Jasper`、`Topaz` 三轮，逐轮等到完成。保留隔离 SQLite 和 daemon，重启 Conflua。首次打开查询 `thread/turns/list(limit=3, itemsView="full")`，返回 3 个完成轮次。683 字节快照按时间顺序含 `T04CdxQuartz`、`T04CdxJasper`、`T04CdxTopaz`，最早的 `CdxReplyOne` 已超出窗口。 | 通过 |
| `A01`、`A03` · Antigravity 实时流及两入口 | 在端口 `2881` 创建 Antigravity CLI `1.5.18` / `gemini-4-neon` 成员，投递含 5 秒等待的 PowerShell 命令。在忙碌时从成员树打开终端，捕获思考及 `●` 工具标题。点击关闭后 WS 断开、Hub 释放订阅。从成员详情打开同一会话，xterm 显示 `✓`、`AGY-QA-START`、`AGY-QA-DONE`、`AgyQaReply` 及 `completed`。同一轮在两次打开间继续执行。 | 通过 |
| `A02`、`A03` · 打断及切频道退订 | 投递 `Start-Sleep -Seconds 35`，在该命令标题出现且顶栏呈忙碌时点击打断。浏览器录得 `POST …/interrupt` HTTP 200、`{"status":"interrupted","turnId":"acp-4"}`，终端显示 `✗` 与 `cancelled`。保持抽屉开启，通过浏览器历史切换到已访问的另一频道，观察抽屉数 `0`、旧 WS 已关、服务端退订。回原频道可重新订阅同一会话。 | 通过 |
| `A03` · 抽屉交互 | Chromium 验证成员树和成员详情入口、只读输入、全屏及还原、`Esc`、显式关闭、清屏后 xterm 可见行为空、手动重连建立新 WS。中英文本、迟到事件隔离与背压使用前端单测及实现核对。 | 通过 |
| `A02`、`A04` · 开抽屉停机 | 对带活动终端 WS 的真实 Uvicorn 触发优雅停机。端口 `11761` 上浏览器在 0.188 秒内收到关闭事件，服务在 1.813 秒内退出。端口 `2881` 上分别为 0.171 秒和 0.500 秒。服务日志依次记录终端退订、`Application shutdown complete` 和进程退出，退出码均为 0。 | 通过 |

一轮打断预演在上一轮刚输出文本时发起下一轮，很快点击仍可见的忙碌按钮，收到 `not_running`。正式复验先等上一轮完成，再等本轮工具标题出现，取得上表的打断回执。刚创建的 Codex 线程还出现过 `thread ... is not materialized yet; thread/turns/list is unavailable before first user message` 警告，WebSocket 仍正常进入等待状态。该预期空态的日志级别可由 `T01` 复核。

## 修订 2 前端补验

- `T03-20261129-dev3-02` 覆盖终端外壳与画布的明暗主题联动（频道 `seq: 42`）、打开抽屉时的焦点修正（`seq: 35`）和停止图标（`seq: 38`）。`MemberTreeTooltip.vue`、`MemberIdentity.vue` 及 `MemberPanel.vue` 中的 hover 卡片属于频道 `seq: 47` 独立 UX 需求，随工作区一起参加门禁和构建。归属依据频道 `seq: 50`。
- 当前快照 `git diff --check` 通过。`web/` 的 `pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、`pnpm run test`（45 文件、332 项）与 `pnpm run build` 全部通过。生产构建产物 `index-DBjCzGe-.js` 约 1,576 kB，Vite 仍提示超过默认 500 kB 阈值。
- 在端口 `1420` 挂载当前 `web/dist`。Chromium 悬停成员树操作区并点击终端入口，成功打开抽屉，收到真实 Antigravity 回复 `T04ThemeOutput`。通过 DOM 主题属性驱动浅色 → 深色 → 浅色，实测抽屉背景与 xterm 绘制背景同步在 `#f5f7fa` 和 `#0f1115` 间切换。回复始终可见，全程同一条终端 WebSocket。当前成员树 hover 改动与被测终端入口兼容。
- 此冒烟只启动 Antigravity。浏览器的 Codex 能力目录查询因此返回 `503 capability_metadata_unavailable`，终端帧和主题断言通过。`finally` 收到会话关闭回执，服务退出码 `0`，端口关闭、进程尾扫为空、临时目录已删除。

## 清理与范围

- `finally` 按各自会话 ID 调用临时服务的 `member/remove`，验证正常演练两种运行时均返回 `sessionClose.status: closed`。预演中响应解析失败的一轮通过停止隔离运行时、回收其进程并删除独立数据目录兜底。核对真实 Antigravity 会话的 `.db` 位于隔离 `gemini/antigravity-cli/conversations/`，Codex rollout 位于隔离 `c/sessions/`。随后移除临时浏览器、SQLite、偏好目录和运行时存储。
- 进程收尾复验在端口 `2693` 仅创建两个绑定会话。删除成员后两次 ACP 受管进程关闭均返回退出码 `0`，服务退出码 `0`。Codex CLI `app-server daemon stop` 返回 `stopped` 后 4 秒，仍观察到隔离安装路径下的 `codex.exe app-server daemon` PID `73340`。复现步骤为独立短路径 `CODEX_HOME` 下启动真实 daemon，创建并移除临时 Codex 成员，停止临时 Conflua，再执行同一隔离环境下的 `daemon stop`，按临时绝对路径核对进程。建议 `T04` 保留按测试目录限定的进程收尾，并将该现象归到 Codex daemon 生命周期。终端 WS 与服务停机观测均通过。
- 最终进程扫描确认演练进程为零，所有临时监听端口均已关闭，预存运行时 PID 保持在线，所有本轮临时目录和探针脚本均已删除。
- `T04` 写入接收、交付和验收文档。工作区并行改动的归属与快照记录在修订 `2` 补验节。

## 结论

`A01`–`A04` 通过，提交 `T04` 给架构审查。修订 `1` 双运行时验收与修订 `2` 前端补验均有对应快照，隔离演练零残留。Vite 分块提示、Codex 空历史日志和独立 daemon 收尾观察见上文。
