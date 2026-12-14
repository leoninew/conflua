# 子任务 T05：跨运行时集成验证与整体验收
最后修改时间: 2026-11-28 14:15:00

## 审查状态

Accepted（随总计划修订 2 一并接受；待 T02、T03、T04 完成及后续授权后派发）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T05`；方案修订：`2`。

## 目标与验收

- 贯通 T00–T04 的全部变更，核查单一基线迁移、多运行时抽象边界、前后端契约一致性，验证 `agy ↔ agy`、`agy ↔ codex`、`codex ↔ agy` 通信闭环、忙碌 steering、打断、切模型、重启懒恢复与设置生效，并确保全仓静态检查与测试通过。
- 验收归属：`A05`、`A09` 及全量 `A01`–`A09` 整体场景回归。
- 完成条件：全仓 `make check`、`make test` 与 `mypy migrations` 通过；隔离临时目录完成真实 `agy ↔ agy` 与 `agy ↔ codex` 通信闭环演练且无残留进程与会话；输出完整验证文档。

## 范围与文件

- 修改范围：
  - 集成验证用例与跨层缺陷收敛修复；
  - 验证报告：`docs/verification/20261128-antigravity-cli-integration.md`（在 Verification 阶段交付）。
- 非目标：不操作用户现用生产数据库或现用工作会话；演练均在隔离临时目录与临时库中进行并在结束后彻底清理。

## 输入

- 依赖 T02、T03、T04 全部 accepted 且工作区版本一致。

## 局部技术设计

1. **架构与基线核查**：
   - 核对 `migrations/sqlite/` 仅存单一 `0001_baseline` 且与 ORM 元数据一致；
   - 核对无空壳队列补丁、无跨层泄漏、无重复 `if runtime == ...` 分发。
2. **隔离环境真实通信闭环演练**：
   - 在临时目录启动隔离 Conflua HTTP 服务（临时 DB 与独立端口）：
     - **`agy ↔ agy`**：创建 2 个 Agy 成员（A、B），验证人类派发任务 → A 调用 MCP `message_publish` `@B` → B 接收并回复，核验零双份 MCP 工具冲突与精准身份绑定；
     - **`agy ↔ codex`**（本机 Codex 共享 daemon 可达时）：同频道创建 Agy 与 Codex 成员，验证 `agy → codex` 与 `codex → agy` 双向路由与回复；
     - **控制与恢复**：验证 Agy 忙碌时再投递（ACP steering 不中断运行中工具且状态保持 `busy` 直至最新轮次完成）、`member_interrupt`、`member_model_update`、重启后懒恢复继续对话、`member_remove` 关闭会话并回收子进程；
     - **设置生效**：验证 `PATCH /api/preferences` 修改双 Agent 路径与权限持久化并对新会话生效。
   - 结束后彻底关闭并清理全部临时会话、进程与临时目录。
3. **全仓质量门禁**：运行 `make check`、`make test`、`uv run --locked mypy migrations` 与定向集成测试。

## 实施安排

1. 核对 T00–T04 交付与跨层契约。
2. 运行后端/前端单元测试与定向集成测试，修复集成接缝问题。
3. 执行隔离环境真实 `agy ↔ agy` 与 `agy ↔ codex` 端到端演练并清理现场。
4. 运行全仓质量门禁，准备整体验收记录。

## 检查与风险

- 检查命令：`make check`、`make test`、`uv run --locked mypy migrations`、`uv run --locked pytest -m integration tests/integration`。
- 风险：真实 `agy ↔ codex` 联调依赖本机 Codex 共享 daemon 可用；若演练时不可达则如实记录边界，不伪造结果。

## 交接依据

未分配（待总计划修订 2 接受及 T02、T03、T04 accepted 后填写）。

## 接收与进展

- 接收：未分配。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |

## 交付与审查

- 交付：无。
- 实际变更与范围偏差：无。
- 验收：无。
- 版本：无。
- 检查与修复：无。
- 未完成项与风险：无。
