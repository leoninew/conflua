# 子任务 T04：全仓集成回归与质量门禁验收
最后修改时间: 2026-11-29 13:58:51

## 审查状态

Accepted（方案修订 2；前置 T01、T02、T03 全部 accepted，现正式派发 `T04-20261129-qa-01` 给测试组验收）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T04`；方案修订：`2`。

## 目标与验收

- 在 `T01`、`T02`、`T03` 全部经架构审查 `accepted` 后，对照 `A01`–`A06` 开展全仓独立集成回归与门禁验证，产出 `docs/verification/20261129-agent-allowed-models.md`。
- 验收归属：`A06`（交叉复核 `A01`–`A05`）。

## 范围与文件

- **可写文件**：
  - `docs/verification/20261129-agent-allowed-models.md`（新建）
  - 本文「接收与进展」「交付与审查」章节
- **隔离约束**：只读验收，发现缺陷立即回报 `@架构` 安排返工；不修改业务代码，不执行 `git commit`/`git push`。

## 输入

- 直接前置任务：`T01`、`T02`、`T03` 全部达到 `accepted`。

## 局部技术设计

- 逐项核验 `A01`–`A06`：
  1. `A01`/`A02`：核验 `preferences.json` 兼容读写、`models: []` 语义、`/api/session/models?all=true` vs 默认过滤、`member_models` 过滤且保留不在白名单的当前模型显示名与推理强度；
  2. `A03`：核验设置页异步拉取、独立错误隔离、搜索、多选、恢复全部可用与保存后房间缓存失效；
  3. `A04`/`A05`：核验新建会话白名单过滤与空态提示，以及消息框上方模型与推理强度对称精简逻辑（主行显示当前值，`...` 展示设置页完整可用模型列表与完整推理强度列表、不再排除当前使用项且保留选中样式）；
  4. `A06`：前后端全套质量门禁与单元/集成测试全绿。

## 实施安排

1. 收到 `@架构` 正式派发后写入接收记录。
2. 执行全部后端与前端门禁及单元/集成测试。
3. 核对 diff 与 `A01`–`A06` 对齐情况，写入验证记录并 `@架构`、`@用户` 汇报结论。

## 检查与风险

- 后端：`uv run --locked --no-sync mypy src tests migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest`、`uv run --locked --no-sync pytest tests/integration`
- 前端：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 4）；执行者：`测试`（`0SCDT9N4803SA`）；分配编号：`T04-20261129-qa-03`（最终全仓终验）；阶段：Verification。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `d715459` + 全部已接受差异（`T01`、`T02` 含竞态返工、`T03`、`T05` 含 `seq: 144`、`T06` 含合并 `0002` + 左侧成员树单行小字模型 + `@` 单列成员图标、`AppMenu.vue` 悬浮展开）；**本轮全部业务代码已锁定**。
- 命令提示（Windows 环境避坑）：
  - 后端命令统一使用 `uv run --locked --no-sync ...`；
  - 前端格式检查使用 `pnpm run format`（对应 `prettier --check .`）。
- 最终终验重点：
  1. 确认合并版 `0002_relax_session_runtime` 单 head（`relax_session_runtime_20261129`）、空库与 `baseline_20261128` 升级至 `head`、以及本机开发库 `data/conflua.db` 状态（已确认外部无原版 `0002` 发布库）；
  2. 核验 `T02` 竞态修复、`T05` 设置页（1440px 宽幅、上下结构、无勾选框行式点击卡片、无全部可用/刷新按钮、搜索右对齐）、`T06`（左侧成员树单行小字模型不换行不截断成员名、`@` 单列纵向成员图标列表、`$` 技能列表）与 `AppMenu.vue` 悬浮展开；
  3. 完整复跑全仓后端（`alembic heads`、`mypy src tests migrations`、`ruff check .`、`ruff format --check .`、`pytest` 全量单测与集成测试）及前端（`typecheck`、`lint`、`format`、`vitest`）全套门禁。
- 可写回报位置：`docs/verification/20261129-agent-allowed-models.md`（写入最终终验结论）与本文「接收与进展」「交付与审查」章节；**禁止修改业务代码，禁止执行 `git commit`/`git push`**。
- 回报渠道：写入最终结论后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）与 `@用户`（`0SCCF2HY4022D`）汇报终验结果。

## 接收与进展

- 已按频道 `seq: 110` 接收 `T04-20261129-qa-01`，确认修订 2、基线 `d715459`，以及 `T01`–`T03` 均已 `accepted`。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 12:09 | `T04-20261129-qa-01` / 测试 | 接收并开始全仓验证 | 频道 `seq: 110`–`111` |
| 2026-11-29 12:13 | `T04-20261129-qa-01` / 测试 | 门禁全绿，独立复现 `A05` 白名单缓存竞态 | 频道 `seq: 116` 及[验证记录](../../verification/20261129-agent-allowed-models.md) |
| 2026-11-29 12:15 | `T04-20261129-qa-01` / 测试 | 架构暂挂 T04，派发 T02 返工 | 频道 `seq: 117` |
| 2026-11-29 12:34 | `T04-20261129-qa-01` / 测试 | T02 返工与 T06 已接受。T05 布局仍在实施，等待统一复验。 | 频道 `seq: 124`、总计划执行登记表 |
| 2026-11-29 12:36 | `T04-20261129-qa-02` / 测试 | 按修订 4 接收第二轮终验，确认已接受交付及应用菜单扩展。 | 频道 `seq: 140`、总计划执行登记表 |
| 2026-11-29 12:43 | `T04-20261129-qa-02` / 测试 | 纳入设置页末次调整，完成并发复现、浏览器核对与全仓门禁复跑。 | 频道 `seq: 146` 与[第二轮验收记录](../../verification/20261129-agent-allowed-models.md#第二轮验收) |
| 2026-11-29 12:47 | `T04-20261129-qa-02` / 测试 | 按最新范围暂缓终验收口，待 `T06-20261129-dev2-02` 经架构审查通过。 | 频道 `seq: 147`–`148` |
| 2026-11-29 13:07 | `T04-20261129-qa-02` / 测试 | 临时 SQLite 库迁移预验通过，已同步架构确认方案 B 的交付状态。 | 频道 `seq: 152` 与[方案 B 预验](../../verification/20261129-agent-allowed-models.md#方案-b-预验) |
| 2026-11-29 13:15 | `T04-20261129-qa-02` / 测试 | 续跑后的会话模型快照、空模型观察和事件预验通过。等待成员卡片交付和架构复审。 | 频道 `seq: 153` 与[方案 B 预验](../../verification/20261129-agent-allowed-models.md#方案-b-预验) |
| 2026-11-29 13:19 | `T04-20261129-qa-02` / 测试 | 后端预跑发现两处旧断言失败，已同步架构与开发2。 | 频道 `seq: 154` 与[方案 B 预验](../../verification/20261129-agent-allowed-models.md#方案-b-预验) |
| 2026-11-29 13:28 | `T04-20261129-qa-02` / 测试 | 跨频道快照和事件预验通过，已向架构同步剩余交付依赖。 | 频道 `seq: 155` 与[方案 B 预验](../../verification/20261129-agent-allowed-models.md#方案-b-预验) |
| 2026-11-29 13:58 | `T04-20261129-qa-02` / 测试 | 开发1接手后，两处失败断言、成员卡片和全量门禁复验通过。合并迁移跳过已在原版 `0002` 的库，等待架构核对升级范围。 | 频道 `seq: 158`、`seq: 160` 与[方案 B 交付复验](../../verification/20261129-agent-allowed-models.md#方案-b-交付复验) |
| 2026-11-29 14:11 | `T04-20261129-qa-03` / 测试 | 接收最终终验。T06 已接受，架构已明确合并版 `0002` 的发布范围。 | 频道 `seq: 167`、`seq: 171` |
| 2026-11-29 14:18 | `T04-20261129-qa-03` / 测试 | 最终工作区复跑前后端门禁并通过浏览器复验，纳入成员树悬浮与聚焦、`@` 弹层 240 像素上限和同行模型。 | 频道 `seq: 173`–`176` 与[第三轮终验](../../verification/20261129-agent-allowed-models.md#第三轮终验) |

## 交付与审查

- `T04-20261129-qa-03` 终验通过，`A01`–`A06` 全部达成，待架构登记审查结论。[验证记录](../../verification/20261129-agent-allowed-models.md#第三轮终验)
- 最终基线为 `d715459` 加全部已接受交付，并纳入频道 `seq: 173`–`176` 的界面调整。设置页布局、应用菜单、左侧成员树、`@` 单列弹层及 `$` 技能交互均有 Chromium 验证记录。
- `A05` 原竞态独立复现确认修复，三个新增交错用例均通过。最终后端质量门禁通过，648 项单元及集成测试全绿。前端类型、Lint、格式及 42 个文件的 304 项测试均通过。
- 合并版 `0002` 为唯一迁移 head，支持空库初始化与 `baseline_20261128` 升级。开发库已核对模型列和外键完整性，发布范围经频道 `seq: 167` 确认。HTTP/SQLite 冒烟验证模型快照和跨频道事件。
- 设置页换版后仍有两个无调用翻译键，界面行为验证通过。
