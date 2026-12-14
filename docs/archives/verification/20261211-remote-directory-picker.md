# Verification / 验证：移动端及非本机桌面端项目目录浏览与选取能力

最后修改时间: 2026-12-11 08:38:00

## Review status / 审查状态

Accepted。主责 `产品`（`0SG83E1QR02CH`）在工作区 `D:/SourceCodes/mywork/conflua`（基线 `develop@62c56cf` 之上增量）完成全量 diff 审查、集成微调、质量门禁、生产构建与本机真实宿主机 HTTP 冒烟验证。

## Scope and integration / 范围与集成

- **意图与计划对齐**：与 [意图](../intent/20261211-remote-directory-picker.md)（A01–A06）及 [总计划](../plan/20261211-remote-directory-picker.md)（修订 `r1`）完全对齐，无范围漂移。改动仅覆盖后端只读目录浏览接口与前端内嵌目录选择器及 `RoomSetupDialog.vue` 集成，未修改 `gate/`、`mobile/`、`AgentSettingsCard.vue` 或 `src/conflua/bootstrap/desktop.py`。
- **子任务交付与合流审查**：
  - **T01（`T2`，`A01-20261211-T01`，执行者 `开发`）**：已审查真实 diff 并验收通过；主责在 T03 联调阶段顺手补齐了引号包裹路径剥离（如 `"D:/..."`）与 `~` / `~/...` 主目录展开并补充对应单测，使服务端与桌面端初始定位体验完全对齐。
  - **T02（`T3`，`A02-20261211-T02`，执行者 `开发2`）**：已审查真实 diff 并验收通过；`filesystemApi.ts` Query 参数（`path`、`include_hidden`、`limit`）、camelCase 响应契约（`currentPath`、`parentPath`、`homePath`、`roots`、`entries`、`truncated`、`fallbackFrom`）及错误码（`directory_permission_denied`、`directory_path_unsupported`、`directory_unreadable`）与 T01 后端 100% 一致；未触碰任何无关或避让文件。
  - **T03（`T4`，`A03-20261211-T03`，执行者 `产品`）**：完成合流门禁、全量单测、生产构建与真实宿主机接口冒烟验证。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_filesystem_service.py`、`test_filesystem_routes.py` 全部通过，且实测本机 Windows 宿主机 HTTP 冒烟验证 `homePath`、盘符根（`C:`/`D:`/`E:`/`Z:`）、隐藏目录过滤、引号/`~` 展开、不存在路径回溯 `fallbackFrom`、盘符根 `parentPath=None`、UNC 422 `directory_path_unsupported`、NUL 422、无权限 403 `directory_permission_denied`、截断 `truncated` 及零 DB 事务 |
| A02 | 通过 | `filesystemApi.test.ts`（15 项）、`directoryPicker.test.ts`（5 项）、`DirectoryPickerDialog.test.ts`（3 项）与 `RoomSetupDialog.test.ts`（3 项）验证移动端/纯 Web/远端 Peer 统一展示「浏览」按钮，支持快捷入口、面包屑、上级、搜索过滤、隐藏开关、刷新、占用徽标、错误重试与确认回填，取消不覆盖原值 |
| A03 | 通过 | `RoomSetupDialog.test.ts` 与 `desktopPathPicker.test.ts`（5 项）验证桌面 WebView 连本机仍走 `pickDesktopDirectory` 原生对话框；`AgentSettingsCard.vue` 未变更 |
| A04 | 通过 | 后端 `service.py` 定位与回溯逻辑 + 前端 `RoomSetupDialog.vue` / `directoryPicker.ts` 单测验证编辑定位回溯提示、新建项目名称为空时自动预填末级目录名（上限 80 字符，根目录与已有输入/编辑态不覆盖） |
| A05 | 通过 | `DirectoryPickerDialog.vue` 与 `DirectoryPickerDialog.test.ts`、`mobileBack.test.ts` 验证窄屏（`<= 720px`）渲染 `AppSheet`、宽屏渲染 `AppDialog`、嵌套浮层 `z-index`（54/55）、`useBackHandler` 返回栈优先关选择器不误关外层表单，以及切远端实例时中止请求并自动关闭 |
| A06 | 通过 | 全量 `mypy`、`ruff`、`vue-tsc`、`eslint`、`prettier`、`pytest tests/unit`（979 passed）、`vitest`（104 files / 758 passed）、`vite build`（3138 modules）及 `git diff --check` 全部通过 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 400 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 8 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`896 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit` | 通过（`979 passed in 21.67s`） |
| `web`: `corepack pnpm run typecheck` | 通过（`vue-tsc --build` 0 错误） |
| `web`: `corepack pnpm run lint` | 通过（`eslint .` 0 错误 0 警告） |
| `web`: `corepack pnpm run format` | 通过（`prettier --check .` 全部匹配） |
| `web`: `corepack pnpm run test` | 通过（`104 passed (104)`, `758 passed (758)`） |
| `web`: `corepack pnpm run build` | 通过（`3138 modules transformed`, `built in 17.46s`） |
| 真实宿主机 HTTP 冒烟（FastAPI `TestClient` + 真实 Windows 盘符与目录） | 通过（`LIVE_HOST_SMOKE_OK`，核对 7 类真实路径场景及零 DB 事务） |
| `git diff --check` | 通过（无空白/冲突标记错误） |
| Android 真机 / 移动端远程 Gate 视觉手势实测 | 未在本机 CLI 自动化运行（无真机交互环境），建议发版或同步前在手机端现场点选确认 `AppSheet` 抽屉与返回手势 |

## Risks and conclusion / 风险与结论

- **验收结论**：全部核心实现与 A01–A06 自动化门禁、单测、构建及本机宿主机接口联调均已通过，可交付收口。
- **残留风险与后续建议**：
  - 本次仅构建了 `web/dist`（未修改 Android 原生壳，未重新打包 APK）；如需在 Android 离线壳中验证新前端，可按需运行 `make android-sync` / `make android-build`。
  - 建议提交信息（供用户确认后执行）：`feat: support remote host directory browsing for project creation`
