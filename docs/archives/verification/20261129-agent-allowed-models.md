# 验证记录：智能体可用模型白名单与消息框精简选择器
最后修改时间: 2026-11-29 14:20:30

## 验收状态

Accepted（`T04-20261129-qa-03` 最终工作区验收通过，`A01`–`A06` 及全部增量交互与合并迁移门禁全绿，架构审查登记 `T04` 为 `accepted`）。

## 范围与版本

- 第一轮按修订 2 验证 `d715459` 加 `T01-20261129-dev1-01`、`T02-20261129-dev2-01`、`T03-20261129-dev2-02` 的工作区差异。
- 第二轮按修订 4 与频道 `seq: 140`、`seq: 146` 验证 `d715459` 加已接受的 T01、T02（含 `T02-20261129-dev2-02`）、T03、T05、`T06-20261129-dev2-01`，以及应用菜单悬浮和设置页末次调整。频道 `seq: 148` 将会话模型快照与横向成员卡片纳入终验。[总计划](../plan/20261129-agent-allowed-models.md) · [意图](../intent/20261129-agent-allowed-models.md) · [T04 任务记录](../task/20261129-agent-allowed-models/T04-integration-and-verification.md)
- 终验基线为 `d715459` 加已接受的 T01、T02（含并发修复）、T03、T05、T06 与应用菜单，以及频道 `seq: 173`–`176` 确认的成员树显示条件、提及弹层宽度及同排模型小字。`migrations`、`src`、`tests` 和 `web` 的已跟踪差异与未跟踪文件内容在最终复验前后保持一致。

## 第一轮验收

| 项目 | 结果 | 证据 |
| --- | --- | --- |
| `A01` 偏好契约 | 通过 | `test_preferences.py` 验证逐运行时持久化、归一化、清空和非法列表拒绝。`test_runtime_interfaces.py` 验证 CLI/MCP 请求传递。省略更新字段保留原值，`[]` 恢复全部。 |
| `A02` 全量与过滤目录 | 通过 | `test_http_session_models_filter_and_full_catalog` 验证交集、顺序和 `all=true`。`test_member_model_filter_preserves_current_metadata_and_explicit_updates` 验证白名单外当前模型仍保留显示名、推理强度且可显式更新。 |
| `A03` 设置页 | 通过（组件代码审查及单测） | 设置卡独立加载本运行时的全量目录，加载错误有独立提示和重试。`agentModels.test.ts` 验证搜索、多选、清空和失效模型清理。`preferences.test.ts` 验证保存与常规订阅刷新。 |
| `A04` 新建会话 | 正常流程检查通过（组件代码审查及单测） | `RoomSetupDialog.vue` 默认请求过滤目录，响应后重新解析缓存项，交集为空时展示 `setup.noAllowedModels`。`useSessionModels.test.ts` 验证缓存选择回退。 |
| `A05` 消息框 | 未通过 | Chromium 中挂载实际 `RoomModelPicker.vue` 并模拟目录响应，两个 `...` 分别包含全部模型和档位，当前项保留 `aria-pressed="true"`。`room.css` 为该属性定义选中样式。旧预览和排除辅助符号扫描为零。并发保存下仍可出现过期目录，复现见下节。 |
| `A06` 质量门禁 | 已执行门禁全绿 | 合计 648 项后端单元/集成测试、297 项前端测试。并发复现独立于已有测试，返工需补交错时序回归。 |

## 并发缺陷复现

1. 在独立 Node/Vite 进程实例化实际 Pinia store，使用 Axios 测试替身。活跃成员首次读取的模型目录为 `[alpha, beta]`，当前模型为 `alpha`。
2. 发起成员模型 `PATCH` 切换到 `beta`，保留服务端按旧白名单生成的响应，暂不交付。
3. 让 `saveAgents` 保存新的 Codex 白名单 `[beta]`，再交付上一步的旧响应。
4. 断言最终目录应为 `[beta]`。实际仍为 `[alpha, beta]`，成员目录 `GET` 总计仅一次。`invalidateAll()` 跳过 `updating` 条目，`refresh()` 也提前返回，旧 `PATCH` 响应随后写回缓存。

复验需要确认旧响应被丢弃，活跃成员补发一次 `GET` 后显示 `[beta]`，并验证白名单变化时旧的在途 `GET` 无法覆盖新目录。

## 执行记录

| 目录 | 命令 | 第一轮 | 第二轮 |
| --- | --- | --- | --- |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 通过，296 个文件 | 通过，296 个文件 |
| 仓库根 | `uv run --locked --no-sync ruff check .` | 通过 | 通过 |
| 仓库根 | `uv run --locked --no-sync ruff format --check .` | 通过，560 个文件 | 通过，563 个文件 |
| 仓库根 | `uv run --locked --no-sync pytest -q tests/unit tests/integration` | 通过，648 项 | 通过，648 项 |
| `web` | `pnpm run typecheck` | 通过 | 通过 |
| `web` | `pnpm run lint` | 通过 | 通过 |
| `web` | `pnpm run format` | 通过 | 通过 |
| `web` | `pnpm run test` | 通过，42 个文件、297 项 | 通过，42 个文件、300 项 |
| `web` | `pnpm exec vitest run tests/stores/preferences.test.ts --reporter=verbose` | 见全量测试 | 通过，14 项 |
| 仓库根 | `git diff --check` | 通过 | 通过 |

## 第二轮验收

| 项目 | 结果 | 证据 |
| --- | --- | --- |
| `A01`、`A02`、`A04` | 通过 | 复跑持久化、HTTP/CLI/MCP 契约、过滤与顺序、白名单外当前模型元数据、新建会话缓存选项回退相关测试。 |
| `A03`、T05 与设置页末次调整 | 通过 | 在隔离 Chromium 中挂载实际 `SettingsPage.vue`，模拟目录与偏好接口。1440 像素宽视口保留左侧锚点，基础设置在模型网格上方，卡片同行多列。390 像素宽视口纵向换行，页面无横向溢出。点击卡片保存 `[alpha]`，键盘取消最后一项保存 `[]`。Antigravity 加载失败时路径仍可编辑，重试可恢复。已确认「全部可用」「刷新模型」按钮移除，搜索框右边缘与网格对齐，输入 `beta` 后仅显示对应卡片。 |
| `A05` 并发缓存及完整目录 | 通过 | 独立重放第一轮时序，旧成员 `PATCH` 返回后总计发出两次目录 `GET`，最终白名单及目录均为 `[beta]`。新增三个用例覆盖迟到 `PATCH` 后补读、迟到 `GET` 不覆盖新目录、`PATCH` 结束时无订阅则清空旧目录。第一轮浏览器已验证完整模型和推理强度目录与当前项选中属性，第二轮扫描确认旧预览和排除辅助函数已移除。 |
| T06 成员图标 | 通过 | 隔离 Chromium 中在实际 `RoomComposer.vue` 输入 `@` 后出现三个成员图标，当前项保持高亮，选项内不显示 `@` 字符。输入 `$` 后技能项仍显示 `$` 及技能名称。 |
| 应用菜单 | 通过 | 隔离 Chromium 验证悬浮展开三个菜单项、移出关闭、键盘 Enter/Escape，以及触屏轻触展开。 |
| `A06` | 通过 | 在纳入设置页末次调整后的工作区重跑全套门禁，648 项 Python 单元及集成测试、300 项前端单元测试均通过。 |

界面验证使用隔离浏览器与模拟后端响应。设置页末次调整后，中英文资源中仍有 `agentModelsResetAll`、`agentModelsRefresh` 两个无调用的翻译键，界面行为验证通过。

## 方案 B 预验

- 临时 SQLite 库从 `0002` 升至 `session_model_20261129`，保留原有会话、成员关联及运行时标识。新增 `model` 列为可空 `TEXT`，旧记录读出 `NULL`，并可写入模型值。
- 重跑升级及空库直升均通过。`PRAGMA foreign_key_check` 无违规，旧库升级后 `PRAGMA integrity_check` 返回 `ok`。
- 使用 FastAPI `TestClient`、临时 SQLite 库及 Antigravity 测试替身验证新建会话的模型进入房间快照，运行时回报 `model=None` 时保留已存值。成员模型 `PATCH` 和目录 `GET` 能将变更写入快照并发出 `session` 事件。再次读取同一模型时没有新事件。
- 同一会话绑定两个活跃频道时，经其中一个频道切换模型后，两边的房间快照均更新，每个频道各收到一条 `session` 事件。
- 当前开发工作区通过 `alembic heads`、mypy（297 个文件）及 Ruff。后端全量测试 646 项通过、2 项失败。成员模型测试仍断言无写事务，迁移测试将 `baseline_20261128` 的历史结构与当前 ORM 比对。已通过频道 `seq: 154` 将失败位置和修正方向交给架构与开发2。
- 成员模型断言修订后，`uv run --locked --no-sync pytest -q tests/unit/application/test_member_models.py` 通过 7 项。等待迁移断言与前端卡片交付后复跑全量门禁。

## 方案 B 交付复验

- 基线为 `d715459` 加 `T06-20261129-dev1-03` 收尾和已交付工作区差异。根据 T06 文档记录的 `seq: 160`，`sessions.model` 合并进 `0002_relax_session_runtime`，Alembic 单一 head 为 `relax_session_runtime_20261129`。
- Chromium 使用模拟接口验证宽屏多列、窄屏单列、选中高亮、成员图标、空模型无占位、快照更新与 `ArrowUp`、`ArrowDown`、`Enter`、`Tab`、`Escape`。`$` 技能保留纵向列表。打开 `@` 列表和浏览候选期间未产生 API 请求。
- 合并后的工作区通过 `uv run --locked --no-sync alembic heads`、`mypy src tests migrations`（296 个文件）、`ruff check .`、`ruff format --check .`（563 个文件）和 `pytest -q tests/unit tests/integration`（648 项）。`web` 的 `pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、`pnpm run test`（42 个文件、304 项）均通过。`git diff --check` 通过。
- 以 `d715459` 中原版 `0002` SQL 建立临时库，沿用该版本生成的 `relax_session_runtime_20261129` 标记。合并版迁移报告成功，但仍无 `sessions.model`，执行查询报 `no such column: model`。当前配置的本地库已有该列。若原版 `0002` 数据库属于支持范围，需补升级路径并复验。

## 第三轮终验

| 验收项 | 结果 | 证据 |
| --- | --- | --- |
| `A01` 偏好契约 | 通过 | 全量复跑覆盖旧配置读取、分运行时持久化、清空恢复全部、非法值拒绝及 HTTP、CLI、MCP 契约。 |
| `A02` 模型目录 | 通过 | 全量复跑覆盖 `all=true`、默认交集与白名单顺序，以及白名单外当前模型和推理强度元数据的保留。 |
| `A03` 设置页 | 通过 | 第二轮 Chromium 已验证 1440/390 像素布局、左侧锚点、右对齐搜索、无勾选框的多列模型卡片、清空和独立错误重试。终验全量复跑模型设置相关单测。 |
| `A04` 新建会话 | 通过 | 复核默认过滤目录和交集为空时的提示，缓存选择失效回退的单测通过。 |
| `A05` 消息框 | 通过 | 两个 `...` 均展示完整列表，当前项保留选中态。独立重放旧 `PATCH` 竞态时补发第 2 次 `GET`，最终目录为 `[beta]`。最终全量测试通过全部 3 项竞态回归。 |
| `A06` 质量门禁 | 通过 | 后端及前端门禁全绿，数量与命令见下表。 |

- `@` 成员弹层以单列展示现有图标和成员名，模型在同一行右侧以小字显示。隔离 Chromium 测得桌面宽度为 240 像素，280 像素视口下缩至 114 像素。长模型单行省略，`title` 保留完整值，空模型项不渲染模型文字。快照变化后弹层和侧栏均展示新值。
- Chromium 验证 `ArrowUp`、`ArrowDown` 切换高亮，`Enter` 和 `Tab` 选择，`Escape` 关闭。`$` 技能列表保持纵向，浏览 `@` 候选时没有 API 请求。
- 左侧成员树默认隐藏模型，悬浮或聚焦对应行后同排显示，移出且失焦后恢复隐藏。长模型单行省略，保留完整提示。应用菜单沿用第二轮浏览器通过的悬浮、键盘与触屏验证。
- 按频道 `seq: 167`，发布路径覆盖空库初始化与 `baseline_20261128` 升至合并版 `0002`。原版 `0002` 仅存在于未发布的本地开发提交。迁移测试覆盖列、数据、成员外键及旧记录模型缺省值。本机开发库只读检查确认单 head、`sessions.model` 列存在、完整性检查为 `ok`，外键违规为零。
- FastAPI/SQLite 冒烟验证模型快照写入、运行时返回 `None` 时保留已存值、模型 `PATCH` 和目录 `GET` 后同步元数据，同一会话绑定的每个活跃频道收到一条变更事件。界面和运行时集成使用隔离夹具及测试替身。

| 目录 | 命令 | 终验结果 |
| --- | --- | --- |
| 仓库根 | `uv run --locked --no-sync alembic heads` | 唯一 head 为 `relax_session_runtime_20261129` |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 通过，296 个文件 |
| 仓库根 | `uv run --locked --no-sync ruff check .` / `uv run --locked --no-sync ruff format --check .` | 通过，563 个文件格式合格 |
| 仓库根 | `uv run --locked --no-sync pytest -q tests/unit tests/integration` | 通过，648 项 |
| `web` | `pnpm run typecheck` / `pnpm run lint` / `pnpm run format` | 通过 |
| `web` | `pnpm run test` | 通过，42 个文件、304 项 |
| 仓库根 | `git diff --check` | 通过 |
