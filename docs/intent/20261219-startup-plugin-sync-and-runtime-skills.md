# Intent / 意图：startup-plugin-sync-and-runtime-skills

最后修改时间: 2026-12-20 12:06:00

## Review status / 审查状态

Accepted（2026-12-19 Conflua 频道 `0SJCC2WC403JX` 消息 `seq: 33` 用户授权实施 `rev-1`；2026-12-20 Conflua 频道 `0SK6ASA2M019W` 消息 `seq: 5` 用户授权采纳缺陷修复方案并选定内置项选项 A，修订为 `rev-2`）

## Background and goals / 背景与目标

- **触发问题**：
  1. **输入框 `/` 技能目录强绑定 Codex 导致报错**：前端 `fetchRoomSkills()` 请求 `GET /api/channel/{channel_id}/skills` 时未传运行时参数，后端 `RuntimeRouter` 默认路由到 `codex`；只要本机 Codex 未安装或 CLI 损坏（如缺失平台可选包 `@openai/codex-darwin-arm64`），即便当前频道成员是 Antigravity / Claude / Grok，或本机尚未安装任何 Agent，`/` 都会直接返回 `503 capability_metadata_unavailable`（「能力目录不可用」）。
  2. **缺乏目标运行时作用域与多端去重规则**：若盲目聚合四端全部目录并按固定顺序覆盖，会出现跨端串台（在纯 Codex 频道展示 AGY 独有技能导致投递被拒）、同名多版本取旧值等问题。
  3. **开发态启动不分发自带插件/Skill**：当前 `start_plugin_sync()` 与安装助手回调仅在冻结态（`sys.frozen`）桌面端触发，源码开发态（`make desktop`、`make webapi`）启动时不会自动分发 Conflua 自带插件（`plugins/conflua`）；且现有 `plugin_sync._stage()` 仅覆写 `mcp.json` 的 `command = sys.executable` 而未同步更新 `args`，在开发态下会拼出失效的 `python mcp`。
  4. **（2026-12-20 实机复测暴露）Antigravity 活会话 ACP 命令与磁盘插件 Skill 命名不一致导致双份重复与跨工作区串台**：`agy` 活跃会话通过 ACP `available_commands_update` 上报插件 Skill 为无前缀裸名（如 `specflow`）且统一标为 `source="user"`，与本地磁盘扫描拼装的 `<plugin>:<skill>`（如 `conflua:specflow`，`source="plugin"`）无法按完整名去重，导致本机 Antigravity 47 组插件 Skill 全部成对重复；同时 `AcpRuntimeAdapter.list_skills()` 忽略 `workspace_path`，可能跨项目读取其他存活 ACP worker 的命令列表，且 AGY 内置命令/内置 Skill 被误标为 `user`、无活会话时缺失内置 Skill 磁盘兜底。
- **目标**：
  1. **全形态启动分发**：Conflua 在开发态与 GUI 冻结分发态启动时，均自动将自带 `conflua` 插件/Skill 分发至本机可用宿主，不依赖手工先跑 `make install`，单宿主不可用时静默隔离不阻塞启动。
  2. **单类 Agent 按运行时展示（先 `repo` 后 `global`）**：向单个类别 Agent 发消息并使用 `/` 时，仅读取并展示该类别相关的 plugin/skill，排序先 `repo` 后 `global`，任何 Agent 未安装或故障均不报错。
  3. **多类 Agent 取交集**：向多个类别 Agent 同时发消息时，仅展示各类目标 Agent 共同支持的 plugin/skill 交集，并保证发给 Codex 的条目保留原生投递 `id`。
  4. **重复项只保留一条并取最新**：同名 plugin/skill（包括 `repo` 与 `global` 同名）只保留 1 条；优先按可语义化比较的版本号取最新，版本号不可语义化比较或缺失时退化为 `SKILL.md` 更新时间（`mtime`）对比。

## Scope / 范围

- **范围内**：
  - 启动期自带插件分发：`src/conflua/bootstrap/plugin_sync.py`、`src/conflua/bootstrap/desktop.py`、`src/conflua/server.py` 及对应单测。
  - 后端按目标运行时发现技能、多端交集、版本号/更新时间去重及 HTTP/CLI/MCP 能力接口：`src/conflua/infrastructure/runtimes/{skills,router}.py`、`src/conflua/infrastructure/acp/{_helpers,adapter}.py`、`src/conflua/application/{runtimes/ports,capabilities/*}.py`、`src/conflua/infrastructure/claude/driver.py`、`src/conflua/interfaces/{http/capabilities/routes,_client_rooms,cmds/channel,mcp}.py` 及对应单测。
  - 前端 `/` 技能选择器按当前收件人/频道成员运行时传参及缓存隔离：`web/src/services/roomApi.ts`、`web/src/domains/room/{useRoomCapabilities,RoomPage,RoomComposer}.*` 及对应前端单测。
  - 本变更 SpecFlow 文档（`docs/intent/`、`docs/plan/`、`docs/task/`、`docs/verification/`）。
- **范围外（Non-goals）**：
  - 不改变现有 `/` 触发边界、键盘交互、空目录自动收起（无错不弹空框）及消息持久化/投递队列协议。
  - 不修改 `scripts/agent.py`（已随 `2.4.0` 完成独立同步）或公网 Go Gate、Android 壳、数据库迁移。
  - 不在 `/` 展示 MCP 服务器目录，不新增外部 CLI 安装引导流程。
  - 单元测试严禁污染用户真实 `~/.codex`、`~/.claude`、`~/.grok`、`~/.gemini` 目录；未经授权不执行 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- **A01（全形态启动自动分发自带插件/Skill）**：
  - GUI 冻结态与源码开发态（`make desktop`、`make webapi` / `conflua.server`）启动时均异步触发 `start_plugin_sync()` 分发 `plugins/conflua`，并在安装助手安装 Agent 成功后触发 `sync_host_plugin_async()`；`pytest` 直接调用 `build_app()` 与开发态 `--reload` 不会重复或意外触碰真实宿主目录。
  - `plugin_sync._stage()` 统一通过 `resolve_conflua_mcp_command()` 写入 MCP `command` 与 `args`（冻结态 `conflua mcp`，开发态 `python -m conflua.cli mcp`），同版本路径自愈同时核验 `command` 与 `args`；任一宿主缺失或损坏（含 `Exec format error`）仅记告警跳过，不影响启动与其他宿主。
- **A02（无 Agent 依赖，永不因 Agent 缺失/损坏报错）**：
  - 无论本机是否安装或能运行 Codex、Antigravity、Claude、Grok（含全部未安装或全部损坏场景），`GET /api/channel/{channel_id}/skills`（零个、单个或多个 `runtime` 参数）均返回 `200 OK` 与 `errors: []`，绝不因 Agent CLI 不可用返回 `503 capability_metadata_unavailable`；仅非法未注册的 `runtime` 参数仍返回错误。
- **A03（单类 Agent 作用域与「先 `repo` 后 `global`」排序）**：
  - 当消息目标属于单个 Agent 类别（单个或多个同运行时收件人，或未显式选人时频道仅含单一运行时 Agent 成员）时，`/` 仅返回该类别相关的技能（该端原生接口优先、不可用或 ACP 无插件列表时由该端本地目录兜底 + 工作区技能）。
  - 返回列表严格满足所有 `repo` 作用域技能排在 `global`（`user`/`plugin`/`system`）技能之前；当频道无任何 Agent 成员时，降级返回工作区通用技能与 Conflua 自带插件技能（无则空列表）。
- **A04（多类 Agent 交集与 Codex 原生 `id` 保留）**：
  - 当消息目标跨多个 Agent 类别（如同时 `@开发[antigravity]` 与 `@架构[codex]`，或未显式选人时频道含多种运行时成员）时，`/` 仅返回所有目标类别共有的技能交集（按规范技能名 `name.casefold()` 匹配，插件技能统一 `<plugin>:<skill>`）。
  - 当目标类别包含 `codex` 且 Codex RPC 可用时，交集结果保留 Codex 返回的权威 `id` 与 `enabled` 约束，确保发往 Codex 与其他端的混合消息均可正常投递；Claude 在无活会话时不因聚合查询冷启动 CLI 子进程。
- **A05（重复项唯一且按版本/mtime 取最新）**：
  - 同名技能（包含 `repo` 与 `global` 同名、同端多目录同名、多端交集同名）最终只保留 1 条。
  - **ACP 活会话插件裸名归并与工作区隔离（2026-12-20 增补）**：当 ACP 活会话上报无前缀裸名（如 `specflow`）而同运行时本地磁盘已发现对应插件技能（如 `conflua:specflow`）且本地无独立同名裸技能时，归并至带插件前缀与 `plugin` 来源的规范条目，禁止同一插件技能以 `/<plugin>:<skill>` 与 `/<skill>` 双份并存；`AcpRuntimeAdapter.list_skills(workspace_path)` 仅读取 `cwd` 匹配 `workspace_path` 的存活 worker，避免跨项目串台；ACP 活会话未命中磁盘的内置命令统一标记为 `scope="system"` / `source="system"`，且 Antigravity 本地磁盘扫描纳入 `<agy_home>/../antigravity-cli/builtin/skills/`（`scope="system"` / `source="system"`，遵循 `disable-slash-command: true` 过滤）。
  - 重复项选取规则确定可复现：若双方均有可语义化比较的版本号且不等，取高版本；若任一方无版本号、版本号不可语义化比较（如非 semver 字符串、commit hash、日期标签等）或版本相等，则退化为比较 `SKILL.md` 文件修改时间（`mtime`）取最新；仍无法区分时按 `repo` 优先于 `global`。
- **A06（前端按目标运行时联动与全量验证）**：
  - 前端 `RoomComposer` / `RoomPage` / `useRoomCapabilities` 根据当前已解析收件人（无显式收件人时回退为频道内活跃 Agent 成员）的去重排序运行时集合调用 `/skills`，缓存键包含运行时集合并在目标切换时自动刷新。
  - `make check`、`make test`（后端 `mypy`/`ruff`/`pytest` + 前端 `typecheck`/`lint`/`format`/`vitest`）全绿，并在本机实测验证后交付 `docs/verification/20261219-startup-plugin-sync-and-runtime-skills.md`。

## Workload and decomposition / 工作量与拆分

- 本变更横跨「启动期插件同步（bootstrap）」「后端能力发现/路由/接口（infrastructure + application + interfaces）」「前端 `/` 技能选择器与缓存（web）」三个职责清晰、写入文件互不重叠的模块，拆分为 4 个子任务：
  - `T01`：开发态与 GUI 冻结态启动插件分发与 MCP 命令/参数暂存修复（独立，与 `T02`/`T03` 零文件冲突）。
  - `T02`：后端按单/多目标运行时发现技能、交集计算、版本/mtime 去重及 HTTP/CLI/MCP 契约扩展（基于当前工作区已有初稿重构收口）。
  - `T03`：前端按收件人/频道运行时集合请求 `/skills` 与缓存隔离（基于冻结 API 契约可与 `T01`/`T02` 并行）。
  - `T04`：依赖 `T01`–`T03` 全部完成后的独立 diff 审查、全量门禁与实机验证。
  - `T05`（2026-12-20 增补修复）：ACP 活会话插件裸名去重、工作区匹配过滤及 AGY 内置命令/内置 Skill `system` 分类与磁盘兜底。

## Questions and decisions / 未决问题与决定

- **D01（`repo` 与 `global` 同名去重）**：已确认（`seq: 31`）——`repo` 与 `global` 出现同名技能时只保留 1 条，统一遵循“取最新”与平局 `repo` 优先规则；保留下来的所有条目在展示顺序上仍按先 `repo` 后 `global` 排列。
- **D02（开发态启动 `plugin_sync` 的写入形式）**：已确认按 Lead 推荐方案落地（`seq: 33` 授权实施）——采用**统一 `plugin-stage` + `resolve_conflua_mcp_command()` 写入 `command` 与 `args`**（开发态渲染为 `[sys.executable, "-m", "conflua.cli", "mcp"]`，冻结态渲染为 `[resolved_conflua_cli, "mcp"]`，stage 目录哈希同时纳入 `command` 与 `args`），保证开发态与打包态走同一条经过验证的同步代码路径、且不改写源码仓文件。
- **D03（版本比较退化策略）**：已确认（`seq: 31`）——仅当两个候选都具备可解析的语义化版本（如 `X.Y.Z` / PEP 440 / SemVer 主次修订号）且大小不同时按版本判定；任一方缺失或不可语义化比较时，直接退化为比较对应 `SKILL.md` 的 `mtime` 取最新。
- **D04（API 向后兼容）**：`GET /api/channel/{channel_id}/skills` 沿用查询参数名 `runtime`，类型升级为可重复列表 `list[AgentRuntime] | None`（单端 `?runtime=codex` 保持 100% 兼容，多端 `?runtime=antigravity&runtime=codex` 取交集，省略时按频道现有成员或无成员兜底）。
- **D05（`make install` 与启动期 `plugin_sync` 职责解耦）**：已确认（`seq: 44` 选择方案 1）——`make install` 聚焦为安装全局可编辑 `conflua` CLI（`scripts/install_cli.py` + `conflua --version`），不再调用 `scripts/agent.py check/apply` 分发插件；自带插件分发统一由 Conflua 启动与安装助手的 `plugin_sync` 负责；`scripts/agent.py` 保留用于 `sync` 清单派生与校验，`make uninstall` 保留完整卸载（CLI + 插件 + 市场注册）。同步更新 `Makefile`、`scripts/refresh_plugin.py`、`src/conflua/infrastructure/codex/delivery.py`、`README*.md` 与 `help/content/` 说明。
- **D06（ACP 活会话插件裸名归并与内置项选项 A）**：已确认（2026-12-20 频道 `0SK6ASA2M019W` `seq: 5`）——ACP 活会话上报的无前缀插件别名在同端已存在磁盘插件规范项且无独立裸技能时自动归并；未命中磁盘的 ACP 活命令保留并标为 `system`（而非 `user`）；Antigravity 本地磁盘发现补充扫描 `<agy_home>/../antigravity-cli/builtin/skills/`（`scope="system"`、`source="system"`，跳过 `disable-slash-command: true`）；`AcpRuntimeAdapter.list_skills()` 严格按 `workspace_path` 匹配存活 worker。

## Risks and review / 风险与审查记录

- **风险 1（开发态 `plugin_sync` 与 `make install` 市场源冲突）**：已通过 **D05** 解除——`make install` 不再执行 `scripts/agent.py check/apply`，不再与开发态 `plugin_sync` 争抢 `conflua-local` 市场源。
- **风险 2（当前工作区已有未提交初稿）**：`src/conflua/infrastructure/runtimes/{skills,router}.py`、`src/conflua/application/runtimes/ports.py`、`src/conflua/infrastructure/claude/driver.py` 及对应单测已有上一轮“并集全扫”初稿，进入 `T02` 实施时需基于该工作区按新方案直接重构覆盖，避免旧并集语义残留。
- **风险 3（历史测试 `test_desktop_starts_plugin_sync_only_when_frozen` 契约变化）**：现有 `tests/unit/bootstrap/test_desktop.py` 与 `tests/unit/interfaces/test_agent_setup_routes.py` 断言“仅冻结态触发 `plugin_sync`”，实施 `T01` 时需同步更新为开发态与冻结态均触发，同时保证不污染真实用户宿主目录。
- **用户指令与审查记录**：
  - `0SJCC2WC403JX` `seq: 22`：明确 `/` 查看可用技能不管任何 Agent 是否安装都不应报错。
  - `0SJCC2WC403JX` `seq: 28`：确定 4 条核心规则（开发/GUI 启动分发、单类先 repo 后 global、多类取交集、重复取最新）。
  - `0SJCC2WC403JX` `seq: 31`：确认 `repo`/`global` 同名只留一条、版本号不可语义化比较时退化为 `mtime`，并要求用 SpecFlow 记录意图并拆分任务。
  - `0SK6ASA2M019W` `seq: 3` & `seq: 5`（2026-12-20）：用户截图反馈 `/` 弹窗中 `/conflua:specflow`（`plugin · conflua`）与 `/specflow`（`user`）重复；定位根因后用户采纳修复建议并确认内置项采用选项 A，授权更新早先 SpecFlow 文档并实施修复。
