# 验收记录：Antigravity 离线状态与单成员恢复
最后修改时间: 2026-11-29 15:58:00

## 验收状态

Accepted（`MR02-20261129-qa-01` 终验通过，`A01`–`A05` 均达成，成员行键盘焦点缺陷已修复并通过 Chromium 复验；架构已于 2026-11-29 15:58 登记终验结论）。

## 范围与基线

- 按方案修订 1 验证提交 `ecd0040` 加 T01 交付差异。终验版本纳入频道 `seq: 218` 的 `room.css` 修复，架构于 `seq: 219` 重新接受。最终已跟踪的 `src`、`tests`、`web` 差异哈希为 `48f693787faffbf1c2439aef405fe60935c21874`，验证还包含 T01 新增的五个源代码及测试文件。
- 后端使用 FastAPI、临时 SQLite 数据库及运行时测试替身。前端使用隔离 Chromium、实际 Vue 组件与组合函数，并模拟 API 响应。恢复入口范围另经静态核对。

## 验收结果

| 验收项 | 结果 | 证据 |
| --- | --- | --- |
| `A01` 离线与活动回调 | 通过 | Antigravity 驱动单测覆盖未托管离线和显式恢复。ACP 单测验证首次提交与所有在途请求退出时各触发一次回调。浏览器显示「离线」。 |
| `A02` 绑定与懒加载 | 通过 | 接口冒烟证实离线候选仍可用并可绑定到两个频道。Chromium 中已有会话显示「离线」且提交正确的 Antigravity 绑定参数。模型选择组件在离线时未请求成员目录，恢复成功后发出 `GET`。Antigravity 单测覆盖直接投递时懒加载 worker。 |
| `A03` 单成员恢复契约 | 通过 | FastAPI/SQLite 冒烟中单次恢复将两个频道的成员状态更新为 `available`，同步模型快照并各发出成员事件。已归档返回 `409 session_archived`。全量测试覆盖双运行时幂等、缺失及不可用错误、事务边界与 HTTP/CLI/MCP 契约。 |
| `A04` 恢复操作与提示 | 通过 | 已绑定的离线及未知成员行在悬浮或聚焦时显示恢复与删除，可用键盘触发单成员恢复。未绑定成员无恢复按钮。成功和失败分别发出对应 Toast，延迟响应期间按钮禁用并拦截重复请求。静态核对恢复入口仅在成员树。 |
| `A05` 全仓门禁与终验 | 通过 | 最终工作区的自动化门禁、接口冒烟与 Chromium 复验均通过。 |

## 键盘焦点缺陷与复验

1. 在 Chromium 挂载实际 `MemberPanel.vue`，传入已绑定且 `presence` 为 `offline` 的 Antigravity 成员，加载 `room.css`。
2. 将鼠标移出成员树，再将焦点移至该成员的 `treeitem`，断言该行持有焦点。
3. 读取 `.sidebar-member-actions` 的计算样式。预期操作区可见，实际 `opacity` 为 `0`。鼠标悬浮同一行时 `opacity` 为 `1`。

首轮样式的显示规则覆盖成员行 `:hover` 及操作区自身 `:focus-within`，遗漏了成员行本身取得焦点的情形。QA 在 `seq: 216` 上报，架构在 `seq: 217` 仲裁，开发2 在 `seq: 218` 补齐成员行 `:focus-within` 及对应的状态文字隐藏规则。

返工后在隔离 Chromium 中移开指针并聚焦离线成员行，确认操作区 `opacity` 为 `1` 且状态文字隐藏。按下方向键切到未知成员行，原行恢复状态显示，当前行显示恢复和删除。用 Tab 将焦点移到恢复按钮时，操作区保持可见，按 Enter 只发出当前成员的恢复事件。聚焦未绑定成员行时无恢复按钮，鼠标悬浮行为复验通过。

## 质量门禁

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 299 个文件，零问题 |
| 仓库根 | `uv run --locked --no-sync ruff check .` | 通过 |
| 仓库根 | `uv run --locked --no-sync ruff format --check .` | 终验 580 个文件符合格式 |
| 仓库根 | `uv run --locked --no-sync pytest -q tests/unit tests/integration` | 终验 679 项通过。首轮分别跑通 664 项单测、15 项集成测试 |
| `web` | `pnpm run typecheck`、`pnpm run lint`、`pnpm run format` | 通过 |
| `web` | `pnpm run test` | 43 个文件，318 项测试通过 |
| 仓库根 | `git diff --check` | 通过 |
