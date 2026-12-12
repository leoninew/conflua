# Verification / 验证：codebase-entropy-reduction

最后修改时间: 2026-12-12 12:50:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261212-codebase-entropy-reduction.md`（`Accepted`）
- 计划文档：`docs/plan/20261212-codebase-entropy-reduction.md`（`Accepted`）
- 代码基线：`eb46daf`（`develop` 分支）
- 交付核对：
  - **Web（E01-Web + E02-Web）**：严格限定在 `web/` 内完成；删除 1 个孤儿文件、新增 15 个拆解文件、修改 32 个文件（含 9 个测试文件同步精简已失效废弃导出用例）。
  - **后端（E01-Python + E03-Python + E04-Dependencies）**：
    - `E01/E03`：清理 7 处零引用符号，新增 10 个拆解模块（`codex/{parsing,sessions,resume,delivery}`、`interfaces/_client_*`、`bootstrap/desktop_{server,bridge,startup}`）；
    - `E04`：新增 8 个基础设施 `dependencies.py` 与 `interfaces/http/filesystem/dependencies.py`，补齐全部 13/13 基础设施能力工厂；移除 `AcpRuntimeAdapter`/`AntigravityRuntimeAdapter`/`create_antigravity_adapter` 中硬编码的 `"http://127.0.0.1:9081"` 默认值并改为托管会话缺少 `conflua_url` 时显式报错；重构 `bootstrap/*` 统一走 `dependencies.py`；将 HTTP 路由直读 `.state` 归零、将 `interfaces/http/**` 对 `infrastructure`/`bootstrap` 的直接导入归零；同步更新强耦合测试文件。
  - **范围对齐**：完全符合已确认的 Q1、Q2 与 Q3，未触碰 `mobile/` 与 `gate/`。

### 核心体量与边界对比

| 维度 / 模块 | 重构前 | 重构后 | 变化 |
| --- | ---: | ---: | --- |
| `web/src/domains/room/RoomPage.vue` | 3,048 行 | 1,188 行 | -61%（拆出 6 个组合函数/子组件并去重桌面/移动端导航绑定） |
| `web/src/domains/room/room.css` | 2,415 行 | 6 行入口 | 删除 14 个死类（~210 行），拆为 6 个域样式文件 + 1 个远端样式文件 + 提升全局类，产物 CSS `184.13 kB → 180.06 kB` |
| `web/src/domains/room/TaskDagView.vue` | 1,447 行 | 937 行 | -35%（拆出 `useTaskDagViewport.ts` + SVG `<marker>` `v-for` 去重） |
| `web/src/domains/room/RoomComposer.vue` | 1,081 行 | 817 行 | -24%（拆出 `ComposerAutocompletePopup.vue`） |
| `web/src/i18n/{en,zh-CN}.ts` | 1,176 / 1,100 行 | 1,094 / 1,021 行 | 中英文同步删除 78 个死 Key（1:1 对齐） |
| `src/conflua/infrastructure/codex/driver.py` | 1,925 行 | 494 行 | -74%（拆出 `parsing`/`sessions`/`resume`/`delivery` 4 模块并消除 5 处重复） |
| `src/conflua/interfaces/client.py` | 1,543 行 | 398 行 | -74%（拆出 3 个真继承领域 Mixin，消除 3 处重复，`mcp.py` 52 个工具 Schema 反射完整通过） |
| `src/conflua/bootstrap/desktop.py` | 977 行 | 448 行 | -54%（拆出 `desktop_server`/`desktop_bridge`/`desktop_startup`；`getattr` 反射 **25 → 0 / 全桌面组 3 处平台探针**） |
| `infrastructure/*` 具备 `dependencies.py` | 5 / 13 | 13 / 13 | 补齐 `acp`/`claude`/`git`/`grok`/`images`/`preferences`/`runtimes`/`terminal` 及完善已有 5 个能力工厂 |
| `interfaces/http/**` 直接导入 `infrastructure`/`bootstrap` | 2 处（10 个符号） | 0 | `local_remote_proxy.py` 改走 `RemotePeerProxyPort`；`exception_handlers.py` 改走 `ExpectedRuntimeUnavailableError` |
| HTTP 路由模块直读 `app.state` / `request.state` | 5 个路由文件 | 0 | 统一收口到 `interfaces/http/dependencies.py`、`filesystem/dependencies.py` 与 `persistence.py` |

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 孤儿文件 `mobileNavigation.ts` 已删除；78 个死 i18n Key 已在 `en.ts`/`zh-CN.ts` 同步清理且 `i18n.test.ts` 通过；6 处零引用前端导出 + 9 处零生产调用废弃导出 + 14 个 `room.css` 死类 + 7 处 Python 死符号均已移除且无残留引用。 |
| A02 | 通过 | `RoomPage.vue` 降至 1,188 行（≤ 1,200），`room.css` 拆为 6 个按原级联顺序导入的域样式文件并保持 Portal/Skeleton/跨组件样式兼容；`TaskDagView.vue`（937 行）与 `RoomComposer.vue`（817 行）按 Q2 同步完成拆解。 |
| A03 | 通过 | `codex/driver.py`（494 行 ≤ 500）、`interfaces/client.py`（398 行 ≤ 400）、`bootstrap/desktop.py`（448 行 ≤ 450 且全桌面组 `getattr` 仅 3 处平台探针）；`mcp.py` 52 个工具 Schema 反射及全部后端单测通过。 |
| A04 | 通过 | 全量 `make check`、`make test`、`tests/thread/test_peer_proxy_thread.py`、前端无警告 `vitest`、`cd web && corepack pnpm build` 与 `git diff --check` 全部通过。 |
| A05 | 通过 | AST 边界巡检确认：13/13 基础设施能力均具备 `dependencies.py`；`bootstrap` 装配入口全部经由 `dependencies.py` 接线（仅 `desktop_update.py` TLS 辅助与 `plugin_sync.py` CLI 配置辅助直调无状态工具函数）；`interfaces/http/**` 对 `infrastructure`/`bootstrap` 直接导入为 0，HTTP 路由模块直读 `.state` 为 0。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（无空白或冲突标记错误） |
| `uv run --locked --no-sync mypy src tests` | 通过：`Success: no issues found in 425 source files` |
| `uv run --locked --no-sync mypy migrations` | 通过：`Success: no issues found in 8 source files` |
| `uv run --locked --no-sync ruff check .` | 通过：`All checks passed!` |
| `uv run --locked --no-sync ruff format --check .` | 通过：`953 files already formatted` |
| `uv run --locked --no-sync pytest tests/unit` | 通过：`1019 passed` |
| `uv run --locked pytest tests/thread/test_acp_thread.py tests/thread/test_peer_proxy_thread.py` | 通过：`3 passed` |
| 后端 AST 依赖边界巡检 | 通过：13/13 能力具备 `dependencies.py`；`interfaces/http/**` 0 处 `infrastructure`/`bootstrap` 导入；HTTP 路由 0 处直读 `.state` |
| `cd web && corepack pnpm run typecheck` | 通过：`vue-tsc --build` 0 错误 |
| `cd web && corepack pnpm run lint` | 通过：`eslint .` 0 错误 0 警告 |
| `cd web && corepack pnpm run format` | 通过：`prettier --check .` 全通过 |
| `cd web && corepack pnpm exec vitest run --reporter=default --silent=false --no-color` | 通过：`97 passed (97)`, `748 passed (748)`, 0 警告 |
| `cd web && corepack pnpm build` | 通过：`dist/assets/index-OVPLu1nf.css` 180.06 kB、`dist/assets/index-CPtyQCu8.js` 2,040.95 kB（5.25s） |
| 桌面端 PyInstaller 打包与界面人工点击回归 | 未运行：本轮为纯结构熵减与依赖边界收敛，如需验收桌面安装包可执行 `make binary` 后手测房间页/任务 DAG/输入框/弹窗 |

## Risks and conclusion / 风险与结论

- `A01`–`A05` 全部满足，Web 与 Python 核心上帝文件体量缩减 54%–74%，死代码/死文案/死样式与 `desktop.py` 反射兜底收口完毕，后端 `dependencies.py` 依赖组织与 HTTP 分层边界全面对齐 [backend-architecture.md](../design/backend-architecture.md)。
- 剩余建议：
  1. 建议本地快速手测一次房间主界面与远端访问/设置页，复核视觉与交互无偏差；
  2. 提交时建议按 `dev-commit` 拆为 2–3 个清晰提交（前端熵减、后端模块拆解、后端 `dependencies.py` 与分层边界治理），或按需合并提交。
