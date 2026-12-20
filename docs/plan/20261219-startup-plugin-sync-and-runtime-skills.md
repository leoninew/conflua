# Plan / 计划：startup-plugin-sync-and-runtime-skills

最后修改时间: 2026-12-20 12:12:00

## Review status / 审查状态

Accepted（`rev-2`，2026-12-19 `rev-1` 经频道 `0SJCC2WC403JX` `seq: 33` 授权实施；2026-12-20 频道 `0SK6ASA2M019W` `seq: 5` 用户授权追加 `T05` 修复 ACP 活会话插件裸名重复、工作区过滤与 AGY 内置项选项 A）

## Intent basis / 意图依据

- 意图文档：[20261219-startup-plugin-sync-and-runtime-skills.md](../intent/20261219-startup-plugin-sync-and-runtime-skills.md)（状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`
- 关键决策：
  - **D01**：`repo` 与 `global` 同名只保留 1 条；展示时保留条目严格按先 `repo` 后 `global` 排序。
  - **D02**：已锁定——开发态与 GUI 冻结态统一走 `plugin-stage` + `resolve_conflua_mcp_command()` 同时渲染 `command` 和 `args`（冻结态 `["<conflua>", "mcp"]`，开发态 `[sys.executable, "-m", "conflua.cli", "mcp"]`）。
  - **D03**：重复项版本对比仅在双方均可解析为语义化版本且大小不同时按版本判定；不可语义化比较、缺失或相等时退化为比较 `SKILL.md` `mtime`，平局按 `repo` > `global`。
  - **D04**：`GET /api/channel/{channel_id}/skills` 沿用参数名 `runtime` 并扩展为可重复查询参数 `list[AgentRuntime] | None`。
  - **D05**：`make install` 解耦为仅安装可编辑 `conflua` CLI，自带插件分发统一归口启动期与安装助手的 `plugin_sync`，`make uninstall` 保留全量清理（CLI + 插件 + 市场注册）。
  - **D06（`rev-2`）**：ACP 活会话无前缀插件别名归并到磁盘插件 `<plugin>:<skill>`；ACP 活会话命令默认 `scope="system"` / `source="system"`；Antigravity 磁盘扫描纳入 `<agy_home>/../antigravity-cli/builtin/skills/`（跳过 `disable-slash-command: true`）；`AcpRuntimeAdapter.list_skills()` 按 `workspace_path` 匹配存活 worker。

## Technical decisions / 技术设计与决策

### 1. 启动期全形态内置插件/Skill 分发（`T01`）
- **统一 MCP 渲染契约（`src/conflua/bootstrap/plugin_sync.py`）**：
  - 复用 `resolve_conflua_mcp_command()` 生成 `(mcp_command, mcp_args)`（冻结态 `(str(resolve_frozen_cli_executable(executable)), ["mcp"])`，开发态 `(str(executable), ["-m", "conflua.cli", "mcp"])`）。
  - `_stage()` 同时写入 `server["command"] = mcp_command` 与 `server["args"] = list(mcp_args)`，且 `stage` 目录哈希同时覆盖 `mcp_command` 与 `mcp_args`（如升级 stage 后缀或哈希输入），防止开发态与冻结态互相覆盖同一 stage 目录。
  - `_needs_same_version_mcp_repair()` 同步核验 `command` 路径存在性与 `args` 是否与预期一致（修复历史开发态可能写坏的 `["mcp"]` 或搬迁失效路径），同时维持裸命令名 `"conflua"` 的只读快路径不破坏。
- **全形态启动触发与隔离**：
  - `src/conflua/bootstrap/desktop.py`：移除 `start_plugin_sync()` 与 `on_agent_install_succeeded` 的 `_is_frozen()` 限制，开发态与冻结态桌面启动均触发异步分发；保持既有独立守护线程与异常隔离（单宿主不可用仅记 warning）。
  - `src/conflua/server.py`：在服务端入口（`main()` 非 reload 路径及 `run_development()` 父监控进程启动时触发一次，避免热重载子进程反复触发；`build_app()` 本身不自动启动后台线程，确保 `pytest` 隔离零副作用）触发 `start_plugin_sync()`，同时向 `build_app()` 注入 `on_agent_install_succeeded` 回调。
  - 若 `plugins/conflua` 校验通过（`resource_root()`）才触发，不阻塞 FastAPI/WebView 启动。

### 2. 后端单/多目标运行时技能发现、交集与新鲜度判定（`T02`）
- **冻结接口契约（`T02` ↔ `T03` 边界）**：
  - HTTP：`GET /api/channel/{channel_id}/skills`
    - Query：`force_reload: bool = False`，`runtime: list[AgentRuntime] | None = Query(default=None)`。
    - 示例：
      - 单类：`GET /api/channel/{id}/skills?runtime=antigravity`
      - 多类交集：`GET /api/channel/{id}/skills?runtime=antigravity&runtime=codex`
      - 省略 `runtime`：由服务端根据该频道活跃 Agent 成员的运行时集合自动推算（单类走单类、多类取交集、无 Agent 成员时走工作区 `repo` + Conflua 自带插件技能）。
    - 响应：`200 OK` `{ "skills": SkillOption[], "errors": CatalogIssue[] }`；任何 Agent 未安装或故障均不返回 503，仅传入非法未知 `runtime` 名称时由 FastAPI 参数校验拒绝（`422`）或 `SessionUnavailableError`。
  - CLI / MCP：`ConfluaClient.channel_skills`、`conflua channel skills` 与 MCP `channel_skills` 保持 `runtime: AgentRuntime | None = None` 向后兼容，并可选支持 `runtimes: list[AgentRuntime] | None = None`（单/多均可传）。
- **新鲜度与去重模型（`src/conflua/infrastructure/runtimes/skills.py`）**：
  - 引入内部候选结构 `DiscoveredSkill(option: SkillOption, version_raw: str | None, mtime: float | None, is_bundled: bool = False)`。
  - **严格语义化版本解析**：仅当字符串满足语义化版本（如 `^v?(\d+)\.(\d+)\.(\d+)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$`，按 `major/minor/patch` 及预发布标识可严格比较）时返回可比元组；否则返回 `None`。
  - **重复项比较规则 `is_newer(candidate, current)`**：
    1. 若 `candidate` 与 `current` 均解析出合法语义化版本且不相等 → 版本号更高者胜出；
    2. 否则（任一方无版本、任一方不可语义化比较、或版本相等）→ 若双方均有 `mtime` 且不等，`mtime` 更大者胜出；若仅一方有 `mtime` 且另一方为无版本/无 `mtime` 的非权威源，优先有更明确元数据的最新文件；
    3. 仍平局 → `scope == "repo"` 优于非 `repo`；仍平局则保留先到者。
  - **单端发现 `discover_runtime_skills(workspace_path, runtime)`**：
    - `codex`：优先调 `CodexDriver.list_skills()`；成功时作为 Codex 权威集合（按 `name.casefold()` 结合 Codex 磁盘文件补充 `mtime`/插件版本，或直接使用其条目并去重 `repo`/`global` 同名）；失败时静默降级为 Codex 本地磁盘扫描（工作区 + `~/.codex` + `~/.agents`），零报错。
    - `claude`：单端显式查或目标集合查时，优先读活会话 `list_live_skills()`（不冷启子进程导致 `/` 卡顿或因损坏 CLI 失败），并与 Claude 本地磁盘扫描（工作区 + `~/.claude` + `~/.agents`）按新鲜度合并去重。
    - `antigravity` / `grok`：合并内存活会话 `available_commands` + 对应端本地磁盘扫描（工作区 + 该端插件/独立技能 + `~/.agents`），零报错。
    - **兜底自带技能**：当频道无任何 Agent 成员（目标运行时集合为空）时，扫描工作区 `.agents/skills/` + `resource_root()/plugins/conflua/skills/`（按新鲜度去重），保证零 Agent 时仍有可用技能或干净空列表，永不报错。
  - **多端交集（`len(runtimes) >= 2`）**：
    1. 逐一为每个目标 `rt` 获取其已去重、仅含 `enabled=True` 技能映射 `dict[str, DiscoveredSkill]`（键为 `name.casefold()`）。
    2. 求所有目标运行时键集合的交集 `common_keys = set.intersection(*[set(m) for m in per_runtime])`。
    3. 对每个 `key in common_keys`，从各目标端候选中按「版本 → `mtime` → `repo` 优先」选出最新展示内容（`display_name`、`description`、`scope`、`source`、`plugin_id`）；**若 `"codex"` 在目标运行时中且 Codex RPC 返回了该技能的权威 `id`，必须将结果 `id` 保持为 Codex 的原生 `id`**，确保混合投递时 Codex 与 ACP/Claude 均可执行。
  - **统一展示排序**：最终列表严格按 **`(0 if skill.scope == "repo" else 1, skill.name.casefold())`** 排序（先 `repo` 后 `global`，组内按名称稳定升序）。

### 3. 前端按目标运行时联动与缓存隔离（`T03`）
- **目标运行时推导纯函数**（如 `resolveSkillTargetRuntimes`）：
  - 输入：`members: Member[]`、`sessions: Session[]`、`recipientIds: readonly string[]`。
  - 若 `recipientIds` 非空：提取其中活跃 Agent 成员经 `memberSessionRuntime(...)` 解析出的运行时去重并按字典序排序（如 `["antigravity"]` 或 `["antigravity", "codex"]`）。
  - 若 `recipientIds` 为空（用户尚未 `@` 具体成员）：回退提取频道内所有活跃 Agent 成员的运行时去重排序。
  - 若仍为空（频道尚无 Agent 成员）：返回 `[]`（前端仍可正常请求 `/skills` 不带 `runtime`，拿到工作区/自带兜底技能或空列表）。
- **API 与缓存（`web/src/services/roomApi.ts`、`web/src/domains/room/useRoomCapabilities.ts`）**：
  - `fetchRoomSkills(roomId, forceReload, signal, channelId, runtimes?: readonly AgentRuntime[])`：当 `runtimes?.length` 非空时通过 `URLSearchParams`（或 axios params serializer）发送重复 `runtime` 参数（`runtime=antigravity&runtime=codex`）。
  - `useRoomCapabilities` 接收 `targetRuntimes: () => readonly AgentRuntime[]`：
    - 缓存键扩展为 `channelCacheKey(roomId, channelId, "skills", runtimesKey)`，确保切换 `@` 收件人（单端 ↔ 另一单端 ↔ 多端交集）时命中各自独立缓存、互不污染；
    - `watch` 监听 `[roomId, workspacePath, channelId, runtimesKey]`，目标运行时集合切换时自动同步缓存，若当前已打开 `/` 或已加载则平滑刷新。
  - `RoomPage.vue` 基于当前草稿与 `createComposerRouting` 解析出当前 `targetRuntimes` 传给 `useRoomCapabilities`。

### 4. ACP 活会话插件裸名归并、工作区隔离与 AGY 内置项 `system` 分类（`T05`，`rev-2`）
- **ACP 活命令元数据正名（`src/conflua/infrastructure/acp/_helpers.py`）**：
  - `build_skill_catalog(runtime, commands)` 生成的 `SkillOption` 改为 `scope="system"`、`source="system"`、`plugin_id=None`。当命令命中磁盘的 `repo`/`user`/`plugin` 技能时由磁盘条目覆盖（或别名归并）；未命中磁盘的运行时内置斜杠命令（如 `compact`、`usage`、`plan`、`swarm`）自然以 `system` 呈现。
- **ACP 活会话按工作区过滤（`src/conflua/infrastructure/acp/adapter.py`）**：
  - `AcpRuntimeAdapter.list_skills(workspace_path)` 使用 `normalize_workspace_identity(workspace_path)` 规范化目标路径，仅读取 `worker.is_alive`、`worker.available_commands` 非空且 `normalize_workspace_identity(worker.cwd) == expected_workspace` 的 worker；若路径无法规范化则静默返回空目录，不跨项目串台、不报错。
- **插件裸名别名过滤与 AGY 内置 Skill 磁盘发现（`src/conflua/infrastructure/runtimes/{skills,router}.py`）**：
  - `_parse_frontmatter()` 解析 `disable-slash-command: true`（YAML 与正则兜底均支持），`_scan_skills_dir()` 跳过声明 `disable-slash-command: true` 的 Skill（避免 `swarm_monitor`、`swarm_pane`、`conversations`、`ui-plugin-navigation` 等内部技能泄漏到 `/`）。
  - `discover_runtime_skills()` 在 `runtime == "antigravity"` 分支补充扫描 `rt_home.parent / "antigravity-cli" / "builtin" / "skills"`（`scope="system"`、`source="system"`），在自定义 `home` / `AGY_CONFIG_DIR` 下天然隔离，不触碰真实宿主目录。
  - 新增 `filter_live_skill_aliases(live_skills, disk_skills)`：对 `live_skills` 中不含 `:` 的裸名条目，若其 `casefold()` 不在磁盘独立裸名集合中、但命中任一磁盘 `source == "plugin"` 条目的 `<plugin>:<skill>` 后缀，则视为该插件 Skill 的无前缀别名予以过滤；保留独立同名 `repo`/`user` 技能与所有非插件活命令。`RuntimeRouter._discover_runtime_skills()` 在合并去重前调用该函数。

### 5. 回退与恢复
- `plugin_sync` 不删除历史 `~/.conflua/plugin-stage/` 目录，仅新建带完整 `command+args` 哈希的目录，出错时可安全回滚代码且不破坏已有宿主配置。
- `/skills` 查询参数向后兼容，旧版 Web/CLI/MCP 客户端无需同步升级即可正常工作。

## Implementation steps / 实施步骤

1. **Wave A（方案获批后并行执行，零文件重叠）**：
   - `T01`：开发态与 GUI 冻结态启动期 `plugin_sync` 改造与单测。
   - `T02`：后端按目标运行时发现、多端交集、版本/mtime 去重及 HTTP/CLI/MCP 契约改造与单测（重构当前工作区初稿）。
   - `T03`：前端按收件人/频道运行时集合请求 `/skills` 与缓存隔离及前端单测。
2. **Wave B（依赖 `T01`、`T02`、`T03` 全部 `accepted`）**：
   - `T04`：真实 diff 审查、全量 `make check` / `make test` 与本机实测验收，产出 `docs/verification/20261219-startup-plugin-sync-and-runtime-skills.md`。
3. **Wave C（`rev-2` 缺陷修复，基于 `develop@d7892f8`）**：
   - `T05`：完成 ACP 活会话插件裸名归并、工作区过滤、AGY `builtin/skills` 扫描与 `system` 分类，补齐单元测试并复跑全量门禁与本机隔离验证，更新验证文档。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev-1`、`/Users/hui/Documents/SourceCodes/conflua`、Conflua 频道 `0SJCC2WC403JX`（当前会话 `开发 (0SJCC5K8800XR)`，用户 `用户 (0SJCC2WD403B3)`）
- 阶段授权：2026-12-19 频道 `0SJCC2WC403JX` `seq: 33` 用户授权按需拉起 `agy + neon` 成员实施，主会话（`开发 0SJCC5K8800XR`）统筹协调与验收。

### 依赖图

```text
T01 (开发/GUI 启动自带插件分发) ──────────┐
T02 (后端单/多端技能交集与版本/mtime去重) ─┼──▶ T04 (集成审查与全量验证) ──▶ T05 (rev-2: ACP 裸名去重、工作区过滤与 AGY 内置 system)
T03 (前端按收件人运行时联动与缓存隔离) ────┘
    (T01/T02/T03 写入文件无重叠，按冻结契约可并行)
```

### 任务定义表

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01-startup-plugin-sync-dev-and-gui.md](../task/20261219-startup-plugin-sync-and-runtime-skills/T01-startup-plugin-sync-dev-and-gui.md) | 无 | 开发态与 GUI 冻结态启动分发 `plugins/conflua`、修复开发态 `command+args` 暂存与自愈、补齐单测（`A01`） |
| T02 | [T02-backend-runtime-skill-intersection-and-freshness.md](../task/20261219-startup-plugin-sync-and-runtime-skills/T02-backend-runtime-skill-intersection-and-freshness.md) | 无 | 后端按单/多目标运行时发现技能、先 repo 后 global、多端交集、Codex `id` 保留、版本/mtime 取最新与全套单测（`A02`、`A03`、`A04`、`A05`） |
| T03 | [T03-web-recipient-runtime-skill-picker.md](../task/20261219-startup-plugin-sync-and-runtime-skills/T03-web-recipient-runtime-skill-picker.md) | 无（按冻结契约可与 `T02` 并行；端到端联调依赖 `T02`） | 前端按收件人/频道运行时集合传参 `runtime`、缓存按运行时隔离及前端单测（`A03`、`A04`、`A06`） |
| T04 | [T04-integration-review-and-verification.md](../task/20261219-startup-plugin-sync-and-runtime-skills/T04-integration-review-and-verification.md) | `T01`、`T02`、`T03`（均 `accepted`） | 独立 diff 审查、`make check` / `make test` 全量门禁、本机单端/多端/开发态同步实测及验证报告（`A01`–`A06`） |
| T05 | [T05-acp-live-skill-dedup-and-builtin-system.md](../task/20261219-startup-plugin-sync-and-runtime-skills/T05-acp-live-skill-dedup-and-builtin-system.md) | `T02`、`T04`（`rev-1` 已合入 `develop@13152e8`） | 消除 ACP 活会话无前缀插件别名重复、补齐 ACP `list_skills` 工作区过滤、将未命中磁盘 ACP 活命令与 AGY `builtin/skills` 归类为 `system` 并补齐单测与复验（`A03`、`A05`、`A06`） |

### 执行登记表

> 动态负责人与状态同步维护在 Conflua 频道 `0SJCC2WC403JX` 任务板（`T1`–`T4`），下表保留基线与审查证据锚点。

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | `启动同步开发` (`0SJZS388403QT`, `antigravity/gemini-4-neon/high`) | `T01-A1` | `develop@2f392839` 工作区（7 files in `bootstrap/`、`server.py`、`tests/`） | 已审真实 diff，162+8 tests 及 ruff/mypy 全绿，验收通过 |
| T02 | accepted | `后端开发` (`0SJZS4B8M03DP`, `antigravity/gemini-4-neon/high`) | `T02-A1` | `develop@2f392839` 工作区（14 files in `infrastructure/`、`application/`、`interfaces/`、`tests/`） | 已审真实 diff 并完成本机目录实测，55+28 tests 及 ruff/mypy 全绿，验收通过 |
| T03 | accepted | `前端开发` (`0SJZS5KCW02BM`, `antigravity/gemini-4-neon/high`) | `T03-A1` | `develop@2f392839` 工作区（6 files in `web/`） | 已审真实 diff，178 files / 1154 tests 及 typecheck/lint/format 全绿，验收通过 |
| T04 | accepted | `开发` (`0SJCC5K8800XR`, Lead) | `T04-A1` | [verification](../verification/20261219-startup-plugin-sync-and-runtime-skills.md) | 独立审查全部 diff、`make check` / `make test` 与本机实测全通过 |
| T05 | accepted | `产品` (`0SK6AV8FR034R`) | `T05-A1` | `develop@d7892f8` 工作区（4 src + 3 test files + SpecFlow docs） | 47 组 AGY 重复归零，`mypy`/`ruff`/1506 pytest 全绿并完成本机只读实测 |

- 集成顺序与责任：`T01`、`T02`、`T03` 各自拥有互斥文件范围，并行实施；全部审查接受后由主责 `开发` 执行 `T04` 端到端联调与 `make check` / `make test` 总验收。
- 分配历史：
  - `2026-12-19 20:34`：创建并分配 `T01-A1` → `启动同步开发 (0SJZS388403QT)`、`T02-A1` → `后端开发 (0SJZS4B8M03DP)`、`T03-A1` → `前端开发 (0SJZS5KCW02BM)`、`T04-A1` → `开发 (0SJCC5K8800XR)`（依据 `0SJCC2WC403JX seq: 33`）。
  - `2026-12-20 12:06`：创建并接收 `T05-A1` → `产品 (0SK6AV8FR034R)`（依据 `0SK6ASA2M019W seq: 5`）。

## Checks and review / 检查与审查记录

- 后端门禁：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
- 前端门禁：`cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`
- 审查记录：
  - 2026-12-19 20:34：用户于 `0SJCC2WC403JX seq: 33` 授权进入实施并按需拉起角色并行开发。
  - 2026-12-19 20:52：`T01`–`T04` 全部审查验收完成，`make check`、`make test`（1500 passed, 2 skipped / 1154 passed）与本机隔离实测通过，验证报告已写入 [20261219-startup-plugin-sync-and-runtime-skills.md](../verification/20261219-startup-plugin-sync-and-runtime-skills.md)。
  - 2026-12-20 12:06：用户于 `0SK6ASA2M019W seq: 5` 批准 `rev-2`（`D06` + `T05`），授权直接推进实施与验证。
  - 2026-12-20 12:12：`T05` 实施与验证全部通过（`mypy`/`ruff`/后端 1506 passed/本机只读实测 47 组重复归零），已同步更新 [20261219-startup-plugin-sync-and-runtime-skills.md](../verification/20261219-startup-plugin-sync-and-runtime-skills.md)。
