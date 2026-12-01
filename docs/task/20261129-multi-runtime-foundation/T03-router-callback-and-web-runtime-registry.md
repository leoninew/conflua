# 子任务 T03：后端 `RuntimeRouter` 回调收口与前端 Runtime 注册表化
最后修改时间: 2026-11-29 10:16:16

## 审查状态

Accepted（随总计划修订 1 一并接受；方案 Accepted 不表示交付已接受）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-multi-runtime-foundation.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-multi-runtime-foundation.md`；任务 ID：`T03`；方案修订：`1`。

## 目标与验收

- 后端：在 `RuntimeRouter` 上提供统一的活跃回调广播方法，消除 `bootstrap/http.py` 逐个驱动手写回调绑定的样板代码。
- 前端：建立集中式 Runtime 元数据注册表 `web/src/services/runtimeRegistry.ts`，重构设置页、添加成员弹窗与成员图标解析，消除散落的 `runtime === "codex" ? ... : ...` 二元三目硬编码。
- 验收归属：`A04`、`A05`
  - `ActivityCallbackSupport` 与 `RuntimeRouter.set_activity_callback` 正常工作且具备单测；
  - `bootstrap/http.py` 通过 `runtime_router.set_activity_callback(presence_runner.request_refresh)` 统一绑定；
  - 前端 `SettingsPage.vue`、`AgentSettingsCard.vue`、`RoomSetupDialog.vue`、`memberSessionName.ts` 均由 `runtimeRegistry.ts` 驱动，UI 展示与既有交互 100% 一致；
  - 后端单测与前端 `typecheck`/`lint`/`format:check`/`test` 全部通过。

## 范围与文件

- **独占可写文件**：
  - `src/conflua/application/runtimes/ports.py`
  - `src/conflua/infrastructure/runtimes/router.py`
  - `src/conflua/bootstrap/http.py`
  - `tests/unit/infrastructure/runtimes/test_router.py`
  - `web/src/services/runtimeRegistry.ts`（新建）
  - `web/src/domains/settings/SettingsPage.vue`
  - `web/src/domains/settings/AgentSettingsCard.vue`
  - `web/src/domains/room/RoomSetupDialog.vue`
  - `web/src/domains/room/memberSessionName.ts`
  - `web/tests/services/runtimeRegistry.test.ts`（新建）
  - `web/tests/domains/room/memberSessionName.test.ts`
- **非目标与隔离约束**：
  - 不新增 `grok`/`claude` 运行时选项、图标或文案；
  - 严禁修改 T01（迁移/持久化）或 T02（`infrastructure/acp`、`infrastructure/antigravity`）独占文件；
  - 禁止执行 `git commit`/`git push`。

## 输入

- 前置任务：无。
- 基线版本：`c47a099`（注意 `c47a099` 刚调整过 `web/src/domains/room/memberSessionName.ts`，实施前先读取最新版本）。

## 局部技术设计

1. **后端回调收口**：
   - `src/conflua/application/runtimes/ports.py`：
     ```python
     @runtime_checkable
     class ActivityCallbackSupport(Protocol):
         def set_activity_callback(self, callback: Callable[[str], None] | None) -> None: ...
     ```
   - `src/conflua/infrastructure/runtimes/router.py`：
     - 新增 `set_activity_callback(self, callback: Callable[[str], None] | None) -> None`，遍历 `self._adapters.values()`，对 `isinstance(adapter, ActivityCallbackSupport)` 的适配器调用 `adapter.set_activity_callback(callback)`。
   - `src/conflua/bootstrap/http.py`：
     - 移除 `codex_driver`/`antigravity_adapter` 外部局部变量及逐个判空绑定，保留 `runtime_router` 创建后直接调用 `runtime_router.set_activity_callback(presence_runner.request_refresh)`。
2. **前端 Runtime 元数据注册表（`web/src/services/runtimeRegistry.ts`）**：
   - 定义：
     - `RuntimePermissionOption`: `{ value: string; labelKey: string }`
     - `RuntimeDescriptor<R extends AgentRuntime = AgentRuntime>`:
       - `id: R`
       - `icon: R`（对应 `AppIcon` 品牌图标名）
       - `labelKey: string`（如 `setup.runtimeCodex` / `setup.runtimeAntigravity`）
       - `settingsSectionKey: string`（如 `settings.codexSection` / `settings.antigravitySection`）
       - `permissions: readonly RuntimePermissionOption[]`
   - 导出 `AGENT_RUNTIMES`（顺序：`codex`、`antigravity`）、`RUNTIME_REGISTRY`、`isAgentRuntime(value: unknown): value is AgentRuntime`。
   - 组件收口：
     - `SettingsPage.vue`：导航 `sections` 与右侧 `<AgentSettingsCard>` 由 `AGENT_RUNTIMES` 动态生成（`language` 保持第一项）；
     - `AgentSettingsCard.vue`：`props.runtime: AgentRuntime`，通过 `RUNTIME_REGISTRY[props.runtime]` 读取标题与权限选项，通过 `preferences.agents[props.runtime]` 与 `preferences.saveAgents({ [props.runtime]: patch })` 保存；
     - `RoomSetupDialog.vue`：`<RadioGroupItem v-for="item in AGENT_RUNTIMES" :key="item.id" :value="item.id">`；
     - `memberSessionName.ts`：用 `isAgentRuntime(...)` 替代硬编码枚举判断，保留 `c47a099` 刚合入的其他逻辑不变。

## 实施安排

1. 实施后端 `ports.py`、`router.py`、`bootstrap/http.py` 改动，并在 `test_router.py` 补充 `set_activity_callback` 广播单测（覆盖实现与未实现该协议的适配器共存）。
2. 建立 `web/src/services/runtimeRegistry.ts` 及 `web/tests/services/runtimeRegistry.test.ts`，并依次重构 `SettingsPage.vue`、`AgentSettingsCard.vue`、`RoomSetupDialog.vue`、`memberSessionName.ts`。
3. 运行后端与前端全套相关检查命令，填写交付记录后 `@架构` 汇报。

## 检查与风险

- 检查命令：
  - `uv run --locked mypy src tests`
  - `uv run --locked ruff check .`
  - `uv run --locked pytest tests/unit/infrastructure/runtimes`
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format:check && pnpm run test`
- 风险与注意：
  - TypeScript 严格模式下 `preferences.saveAgents({ [props.runtime]: patch })` 需做好类型收窄或辅助函数，确保 `pnpm run typecheck` 零告警零 `any`。
  - 检查 `SettingsPage.vue` 的 `SectionId` 类型与 URL hash 滚动逻辑保持不变。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-multi-runtime-foundation.md`（修订 1）；频道 `seq: 57` 用户授权；执行者：`开发1`（`0SCCFQ5M400X4`）；分配编号：`T03-20261129-dev1-01`；阶段：Implementation。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线 `c47a099`（无前置依赖）。
- 可写回报位置：`docs/task/20261129-multi-runtime-foundation/T03-router-callback-and-web-runtime-registry.md` 的「接收与进展」「交付与审查」章节。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）回报交付摘要。

## 接收与进展

产品修改前填写接收记录；关键进展、阻塞或方案变化时更新记录。

- 开发1已接收 `T03-20261129-dev1-01`，核对总计划修订 1、频道第 57 条授权和第 61 条任务派发消息，以及工作区基线 `c47a099`。无前置依赖。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 10:07:11 | `T03-20261129-dev1-01` / 开发1 | 接收运行时回调与 Web 注册表改造 | 当前工作区 `HEAD` 为 `c47a099` |
| 2026-11-29 10:16:16 | `T03-20261129-dev1-01` / 开发1 | 完成后端和前端检查，申请审查 | 本节下方交付记录 |

## 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- `ActivityCallbackSupport` 定义可选活动回调协议。`RuntimeRouter` 将回调注册与清除广播给支持此能力的适配器，HTTP 启动入口经路由器注册 `presence_runner.request_refresh`。
- `runtimeRegistry.ts` 集中定义设置分区、添加成员选项、成员标记和各运行时权限。设置导航沿用原分区 ID，权限值依所属运行时的注册表项校验，保存请求沿用现有 `agents` 结构。文件范围与分配一致。
- A04、A05 开发验证通过。新增测试覆盖支持与不支持回调的适配器混合注册、回调清除、运行时及权限选项顺序、中英文翻译键和未知运行时拒绝。成员名称与标记既有用例通过。
- 验证版本为基线 `c47a099` 加权威工作区内本任务文件差异。
- `pytest tests/unit/infrastructure/runtimes`（4 项）、`mypy src tests migrations`、`ruff check .`、改动文件的 Ruff 格式检查、`git diff --check` 和 Web 的 `pnpm typecheck`、`pnpm lint`、`pnpm format`、`pnpm test`（292 项）均通过。前端包的格式检查入口为 `pnpm format`，Python 检查使用现有虚拟环境的 `uv run --locked --no-sync`。
- 浏览器端手动交互与双运行时全仓集成验收待 T04 核验。
