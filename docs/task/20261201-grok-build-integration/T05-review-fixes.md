# T05｜修复 Grok 接入审查问题
最后修改时间: 2026-12-01 19:12:00

## 审查状态

Accepted（方案修订 2）。有效分配 `T05-20261201-01`。开发1 按频道 `#69` 完成首轮修复，架构按 `#80` 接手模型查询提示并完成验收。以[总计划](../../plan/20261201-grok-build-integration.md)为准。

## 工作区与范围

共用工作区 `D:/SourceCodes/mywork/conflua`。基线为 `07dc33a` 加当前工作区已验收的 Grok 接入差异，包括未跟踪的 `src/conflua/infrastructure/grok/driver.py`。审查时 `acp/session.py` 的 Git blob 为 `8f005009`，`acp/adapter.py` 为 `a31aaf97`，`plugin_sync.py` 为 `27d028d0`。交付以共享工作区中的文件和差异为准。范围限下表所列问题、对应测试及本文的执行记录。已有并行改动按原工作分工保留，Git 暂存、提交和发布由用户另行安排。

| 优先级 | 修复范围 | 验收标准 |
| --- | --- | --- |
| P1，发布阻塞 | `src/conflua/infrastructure/acp/session.py`，按需调整同目录 `rpc.py`、`adapter.py`，补 `tests/unit/infrastructure/acp/` 回归 | 会话状态锁覆盖状态检查与登记，传输写入和可能阻塞的回调在锁外。真实 stdio 替身在大提示写入期间发送带锁更新，回归能区分修复前后的行为并有超时保护。Grok 在发送中或轮次活跃时延后下一条，Antigravity 仍支持轮次内追加。发送异常、立即完成和取消/断线后状态可恢复，可能已提交的提示沿用未知结果语义。 |
| P2，插件同步 | `src/conflua/bootstrap/plugin_sync.py`、运行时配置接口 `src/conflua/application/runtimes/ports.py` 与 `tests/unit/bootstrap/test_plugin_sync.py` | 桌面启动同步使用 Grok 已配置的可执行文件和代理。默认安装位置、缺失客户端跳过和其他宿主行为沿用现有规则。用替身覆盖自定义路径及代理进入实际同步命令。 |
| P2，模型报错和说明 | `src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/grok/driver.py`、`src/conflua/interfaces/mcp.py` 的工具说明、`plugins/conflua/skills/conflua/SKILL.md` 及对应测试 | 模型枚举遇到不存在或不可执行的 CLI 时提示检查 CLI 路径或权限。认证失败时提示核对登录。沿用 API 错误响应结构，面向用户的报错使用可公开的固定文案。协作 Skill 明示 `grok` 的会话、绑定、偏好、技能查询和忙碌投递行为，与 CLI/MCP 实际参数一致。 |

本轮实机验收优先复查 Windows 文本投递及绑定身份回帖。Grok 图片理解与 macOS 的实机覆盖保持为已有待验证项。

## P1 复现和设计约束

`ManagedAcpSession.submit_prompt()` 持会话锁执行 `AcpRpcClient.send_request()`，请求会同步写入并刷新 stdin。stdout 读线程处理 `session_info_update` 或 `available_commands_update` 时也要进入会话锁。两侧管道同时有背压时，写方等对端读 stdin，对端等 stdout 被持续读取。

1. 用 `sys.executable -u` 启动本地 ACP 替身。正常响应 `initialize` 和 `session/resume`，返回空对象即可。
2. 调用 `submit_prompt()` 发送约 2 MiB 的合成文本。替身从 stdin 读取一个字符后，先向 stdout 写入并刷新一条有效的 `session/update`，使用当前 `sessionId`，并在 `update` 中设置 `sessionUpdate: "session_info_update"` 和非空 `title`。
3. 替身再向 stdout 刷新约 256 KiB 的 `agent_message_chunk` 通知，随后才读完 stdin 上的请求行并返回 `stopReason: end_turn`。复现用的子进程设 3 秒退出看门狗。Windows 上 `HEAD` 的旧共享实现约 0.02 秒完成写入，审查工作区版本到 3 秒时因替身退出报 `AcpDisconnectedError`。
4. 回归用例应检查提示成功完成、标题更新生效并回到空闲。`tests/unit/infrastructure/acp/test_rpc_and_session.py` 的忙碌延后和追加投递用例可复用。两者的内存替身只能验证状态和策略，管道互锁用实际 stdio 子进程覆盖。

可先在状态锁内登记发送中的占位，再在锁外执行写入，随后在锁内将该占位转换为对应请求的跟踪状态。发送异常和轮次结束需要释放对应占位。考虑取消或连接关闭与写入重叠，以及 Future 在注册完成回调之前已经完成的情况。

## 接收、进展与交付

开发1 在本文记录接收、改动路径、交付差异位置、运行命令与结果、未验证项和风险。通过当前 Conflua 频道定向回报架构，引用任务派发消息并带上分配编号。

- 开发1 已接收 `T05-20261201-01` 修订 2（频道 `#72`）。基线为 `07dc33a` 与共享工作区现有 Grok 差异，先复现和修复 P1，再处理两项 P2。
- **P1**。`src/conflua/infrastructure/acp/session.py` 在状态锁内登记发送占位，释放锁后执行终端回调和 stdin 写入。占位和已登记的请求共同决定忙碌状态。Grok 在两种状态下延后后续提示，Antigravity 仍可追加。取消在确认超时预算内等待写入登记，发送失败及断线释放占位，尝试写入后失去确认仍保留未知投递语义。
- **P2**。`src/conflua/bootstrap/plugin_sync.py` 从运行时配置读取 Grok CLI 和代理。替身执行列表、校验、安装和复查命令，并断言每条命令收到自定义路径和代理。`src/conflua/infrastructure/grok/driver.py` 与共享 ACP adapter 对启动失败和识别到的认证失败保留固定提示及 `session_model_unavailable` 错误码。更新 `src/conflua/interfaces/mcp.py` 和 `plugins/conflua/skills/conflua/SKILL.md` 的用法。
- **差异位置**。共享工作区 `D:/SourceCodes/mywork/conflua`。实现和测试仍在工作区，Grok driver 和本文沿用原先的未跟踪状态。未暂存或提交。

| 检查命令（仓库根目录） | 结果 |
| --- | --- |
| `uv run --locked pytest tests/unit/infrastructure/acp/test_rpc_and_session.py -k drains_updates -q` | 修复前失败。Windows 子进程在 3 秒看门狗到期后退出，写入报 `AcpDisconnectedError`。同一用例在修复后通过，标题更新正常，会话回到空闲。 |
| `uv run --locked pytest tests/unit/infrastructure/acp tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_preferences.py tests/unit/interfaces/test_preferences.py tests/unit/interfaces/test_runtime_interfaces.py tests/integration/test_multi_runtime_coexistence.py -q` | 132 项通过，含 stdio 回归、写入与取消重叠、立即完成、发送异常、断线及未知投递、缺失宿主跳过和三运行时共存。 |
| `uv run --locked mypy src tests` | 331 个源文件通过。 |
| `uv run --locked ruff check` 与 `uv run --locked ruff format --check`（本次改动的 9 个 Python 文件） | 全部通过。 |
| `git diff --check` | 通过。 |

待验证项包括真实 Windows Grok 文本投递及绑定身份回帖、桌面打包产物启动后的实际插件同步、Grok 图片理解和 macOS。现有 stdio、CLI 启动错误与插件安装验证均使用本地替身。认证提示依赖 CLI 输出中的可识别标记，其他失败继续显示通用模型查询提示。

## 验收

- 架构审查频道 `#75` 的交付，独立复跑 132 项定向测试和 1150 项全量后端单元及集成测试。Mypy 331 个文件和 9 个 Python 文件的 Ruff 检查全部通过。P1 stdio 回归通过，Grok 串行投递和 Antigravity 轮次内追加行为符合计划。
- Windows Grok Build `1.0.97` 使用临时数据库和频道试跑。本机默认模型 `magpie/group/ds` 在 6.6 秒内完成 ACP 投递和绑定成员 MCP 回帖。`grok-4.6` 在提示送达后返回 `Internal error`，未见回帖。
- 使用独立 `GROK_HOME` 和临时分发目录，通过桌面同步的 `_sync_host` 调用真实 Grok CLI 安装 `0.91.4`，核对了插件版本及来源。自定义 CLI 路径和代理由单测覆盖。打包 GUI 启动、真实图片和 macOS 待验证。
- 模型查询错误退回修正，见频道 `#76`。隔离服务配置不存在的 Grok CLI 后，`GET /api/session/models?runtime=grok` 返回 `503/session_model_unavailable`，响应摘要仍为 `Service Unavailable`。验收需在 HTTP 和调用方核对固定的路径及登录提示。
- 频道 `#80` 授权架构自行修复。`GET /api/session/models?runtime=grok` 的两类已知故障均返回 `503/session_model_unavailable`、请求 ID 和固定公开文案。可选 `recovery` 为 `check_grok_cli`（检查可执行文件路径与执行权限）或 `check_grok_login`（检查 CLI 登录状态）。其他模型枚举失败使用通用摘要。
- HTTP 回归使用真实缺失路径，并用带私有标记的 CLI 输出模拟认证和网络失败，逐项核对完整响应。隔离服务上的 `conflua session models --runtime grok` 和 MCP `session_models` 均收到对应提示和请求 ID。前端回归覆盖新建会话及智能体设置使用的请求与错误展示函数，验证中文、英文以及未知恢复动作的回退文案。
- `uv run --locked pytest tests/unit tests/integration -q` 通过 1153 项，`corepack pnpm test`（`web/`）通过 364 项。Mypy 通过 331 个源文件，本轮 4 个 Python 文件的 Ruff 检查通过。
- 审查收口（`seq: 84`）：去掉 `GrokModelUnavailableError` 及 `session_unavailable_handler` 对 HTTP 503 `error` 的中文覆盖，统一保留 `"Service Unavailable"` 与可选 `recovery`；`ConfluaClient._raise_http_error`（供 CLI/MCP）与 Web `describeApiError` 分别映射可读提示。修复 `AcpRuntimeAdapter._load_models()` 缓存未按 `(base_command, env)` 失效的问题，补充对应回归用例。复验 `ruff check .`、`ruff format --check .`（666 文件）、`mypy src tests`（331 文件）、`web` `typecheck`/`lint`/`format`（364 项单测）与 `uv run --locked --no-sync pytest tests/unit tests/integration -q`（1154 项）全部通过；剩余 4 项实机验证仍按上文保留为已知待验证项。
