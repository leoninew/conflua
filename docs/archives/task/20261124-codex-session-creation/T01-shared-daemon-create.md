# Task / 子任务 T01：共享 daemon 创建 Codex 会话

最后修改时间: 2026-11-25 00:41:29

## 审查状态

Accepted

## 父任务与权威记录

- 总意图：[20261124-codex-session-creation](../../intent/20261124-codex-session-creation.md)。
- 权威总计划：[20261124-codex-session-creation](../../plan/20261124-codex-session-creation.md)；任务 ID：T01。
- 方案修订：1。

## 交接依据

- 分配编号：`T01-20261124-main-01`。
- 执行者：主责会话（`0SAZC617G03KV`）。
- 接收时间：2026-11-24 23:34:54。
- 方案修订：1；工作基线：当前工作区（保留已有未跟踪 SpecFlow 文档）。
- 授权来源：Conflua 消息 `0SAZJ4VH000PZ`（seq 673），范围为本计划下的产品实现；本 task 不创建真实外部副手会话。

## 目标与验收

- 在现有 `ProxyRpc` 上实现共享 daemon `thread/start` 适配，返回可供 Conflua 绑定的已确认 `SessionInfo`；覆盖 A01、A02。
- 请求使用绝对工作目录和完整模型字符串，严格校验 daemon 响应身份、cwd、provider、model 和状态；不启动独立 TUI 或 daemon。

## 输入与可开始条件

- 无代码前置任务；需要当前 Codex app-server schema、现有 `CodexDriver` 和 `SessionDriver` 协议。
- 必须先获得总计划接受和 T01 的有效分配编号；当前未授权修改。

## 范围与文件

- 允许修改 `src/conflua/infrastructure/codex/driver.py`、`src/conflua/application/members/sessions.py`、相关 DTO 及 driver/session 单测。
- 不修改 HTTP 路由、CLI、MCP、聊天室持久化和消息投递。

## 局部技术设计

- 复用 `_launch_command`、`ProxyRpc` 和现有异常体系，通过 `thread/start` 传递 `cwd`、`model` 及必要的共享配置；provider 以 daemon 返回值为准，不从模型字符串的 `/` 自行拆分。
- 对成功响应只返回完整且一致的 thread 元数据；响应缺字段、模型被替换、目录不一致或状态不可绑定时拒绝。
- RPC 断开、超时和响应无法确认属于未知结果；不得在 driver 内重试 `thread/start`。

## 实施安排

1. 扩展 driver/session port 和中立 DTO/异常。
2. 实现 thread/start 请求与响应验证。
3. 补充 mock RPC 的成功、拒绝、字段不一致、断开/超时测试。
4. 在 task 交付记录中报告可供 T02 使用的接口和未验证边界。

## 检查与交付

- 运行相关 Codex driver/session 单测、Ruff/Mypy 定向检查；真实 daemon 仅在主责授权的最终集成阶段使用。
- 交付记录需包含实际 diff、接口签名、测试命令及结果、未知结果处理和对 T02 的输入版本。

## 风险

- 当前 schema 提供 `thread/start`，但不同 Codex 版本可能对 provider/model 解析或 thread 持久化有差异。
- 创建成功后 proxy 关闭不应误关共享 daemon；driver 必须保持现有 proxy 生命周期边界。

## 接收与进展

- 2026-11-24 23:34:54：已核对总计划、协作契约和现有 `ProxyRpc`/`SessionDriver`；开始实现共享 daemon 创建适配。

## 交付与审查

2026-11-25 00:22:14：当前分配 `T01-20261124-main-01` 提交并接受。

- 实际变更：`SessionDriver.create_session`、创建拒绝/未知异常、Codex `thread/start` 调用和 thread 元数据确认；新增 3 个 driver 协议测试。
- 接口：`create_session(working_path, model) -> SessionInfo`；请求传递 `cwd` 与完整 `model`，成功要求返回 ID、cwd、provider、model 和状态可解析。
- 验收：显式 RPC 拒绝映射 `session_create_rejected`；连接、超时、断开或坏回执映射 `session_create_unknown`；driver 不重试；模型响应支持 daemon 返回完整值或 `provider/model` 组合确认。
- 检查：`pytest tests/unit/infrastructure/codex/test_driver.py` 通过；全量 `pytest tests/unit` 515 passed；`mypy src tests`、`ruff check src tests`、`ruff format --check src tests`、`git diff --check` 通过。
- 未完成与风险：受控真实 E2E 已确认当前共享 daemon 的 `thread/start` provider/model/cwd 解析；不同 Codex 版本仍可能存在 schema 差异。无范围偏差。
