# 角色编排与会话管理

本参考说明主责统筹（Lead）如何快速组织角色、拉起会话、处理常见工具异常及任务后收尾。底层 MCP/CLI 参数见 [Conflua Skill](../../conflua/SKILL.md)。

## 1. 复用与按需补位

先调 `member_tree(channel_id=CH)` 摸清频道现有成员：

- **能复用直接派**：已有合适且空闲的成员直接派活；Antigravity / Grok / Claude Code 显示 `offline` 时先调 `member_resume(channel_id=CH, member_id=M)` 唤醒，原会话失效再考虑添加。
- **需要就加人**：出现可并行模块、需要独立测试/审查角色或现有成员正忙于长任务时，按需补齐角色即可，以推进效率为准，不设死板的人数上限。
- **小活不扩编**：1–2 个文件能直接闭环的改动，主责自己或单人完成更快。

## 2. 添加会话配置（Agent / Model / 推理强度）

调 `member_add` 添加会话（`session={"kind": "new", ...}`）时按以下规则处理：

- **Agent（`runtime`）与 `model`**：
  - 用户已同时说明 Agent（`codex` / `antigravity` / `grok` / `claude`）与 `model`：用 `session_models(runtime=RUNTIME)` 核对可用后直接 `member_add`。
  - 用户已说明 Agent 但未提及 `model`：先查 `session_models(runtime=RUNTIME)`，若返回项已有 `isDefault: true`（已配置默认模型或仅有 1 个可选模型），**直接采用该模型（或省略 `model` 由服务端自动解析），无需再次向用户确认模型**。
  - **仅在未提及 Agent，或目标 Agent 存在多个可选模型且未配置默认模型时**：先查 `session_models` 拿到实际可用选项，一次性向用户确认拟增角色与所选 Agent/模型，收到答复后立即创建。
  - 若已有可复用的历史会话（`member_sessions`）且用户希望复用，改用 `session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME}`（不传 `model` 与 `reasoningEffort`；仅限与目标频道同一 `workingPath` 的会话）。
- **推理强度（`reasoningEffort`）**：
  - 用户明确指定时，核对 `supportedReasoningEfforts` 后传入。
  - **用户未提及时，优先采用设置页为该模型配置的 `effectiveReasoningEffort`（或省略 `reasoningEffort` 由服务端自动套用；未自定义时默认 `"high"`）**：
    - `effectiveReasoningEffort` 非空时直接传该值（或省略交由服务端套用）。
    - 目标模型不支持推理强度（`supportedReasoningEfforts` 为空或无此字段）：省略 `reasoningEffort`。
    - 支持推理强度但不含 `"high"` 且未自定义时：服务端按模型自带 `defaultReasoningEffort` 或首个支持档位兜底，建完顺口告知用户。

## 3. 创建与启动一步到位

- 成员名按角色直白命名（如 `后端开发`、`前端开发`、`测试`），不含空白字符即可。
- 频道已有对应分组时直接传 `group_id` 归组，需要新分组再调 `member_group_create`。
- 会话建好后，直接发首条派发消息把角色、配置与任务一次说清，马上开工。
- 任务中途需要换档位或换模型时，直接调 `member_model_update`（核对 `session_id`，对后续轮次生效）。

## 4. 工具异常兜底

以下属于 Conflua 状态一致性处理，按接口返回走即可：

- **`member_add_failed` 且 `outcome: partial`**：会话已建但成员回滚；直接拿返回的 `sessionId` 改走 `session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME}` 补绑，不要重复添加孤儿会话。
- **调用超时状态不明**：先查 `member_tree` 和 `member_sessions` 确认是否已创建，再继续补绑或创建。
- **指定模型不在默认列表**：可用 `session_models(..., include_all=True)` 核实是否被全局偏好隐藏，告知用户即可。

## 5. 任务结束后的临时会话收尾

验收完成汇报结果时，顺带列出本次任务**临时添加**的成员/会话，问用户是留着继续用还是清理掉。用户说清理时执行 `member_remove(channel_id=CH, member_id=M, close_session=True)`（只移人不关会话传 `close_session=False`）。若遇 `outcome: partial`，成员已删，仅按 `error.sessionClose` 处理原 `sessionId`（`unknown` 先 `session_get` 核对）。
