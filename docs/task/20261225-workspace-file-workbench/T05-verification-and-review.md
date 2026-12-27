# Task / 子任务 T05：verification-and-review

最后修改时间: 2026-12-26 21:42:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261225-workspace-file-workbench.md](../../intent/20261225-workspace-file-workbench.md)
  - 总计划：[20261225-workspace-file-workbench.md](../../plan/20261225-workspace-file-workbench.md)（修订 5 · 全量只读工作台）
  - 频道任务：`T6`（ID `0SMXZ6D2805AS`，父任务 `T1` / `0SMXZ0Z4M05P7`）
- **交付目标与验收**：
  - 对照 `A01`–`A07` 独立审查 `T01`–`T04` 真实 diff，重点复核全量只读边界（无文件写接口、Monaco `readOnly: true`）、项目级多根注册校验（跨房间 `root_id` 拒斥）、路径沙箱与 symlink/junction 防逃逸、`.git` 拒读、DB 事务释放、远端代理穿透、左面板 `频道 | 文件` 切换与右侧纯文件 Tab 舞台、Monaco 离线 worker 懒加载分包及外部 IDE 进程参数安全性，运行全仓门禁并产出 `docs/verification/20261225-workspace-file-workbench.md`。
- **可写范围与前置依赖**：
  - 前置依赖：`T04`（`T5`）。
  - 可写文件边界：
    - 新增 `docs/verification/20261225-workspace-file-workbench.md`
    - 仅在发现明确范围内缺陷且经协调确认后做最小定向修复或退回对应实施任务处理
- **实施步骤与检查入口**：
  1. 逐项审查 `git diff` 对照 `A01`–`A08` 与文件边界：核对注册 `root_id` 白名单、路径穿越/symlink/junction 校验、`.git` 写禁止、`RequestTransactionMiddleware` 豁免、无 `shell=True`、无外部 CDN、Monaco 未打入聊天首屏主包、单侧栏布局无双侧栏挤压。
  2. 运行全仓门禁与构建产物核验：
     - `make check`
     - `make test`
     - `cd web && corepack pnpm run build`（核查 `web/dist/assets/` 中的 Monaco chunk 与 worker 文件体积及首屏依赖）
     - `git diff --check`
  3. 使用 Flow 脚本生成并如实填写 `docs/verification/20261225-workspace-file-workbench.md`（记录命令结果、验收逐条证据、未运行项与剩余风险）；未经用户明确授权不执行 `git commit` / `git push`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）；主仓 `D:/SourceCodes/mywork/conflua` 保持完全干净（`git status --short` 为空）。
- 实际变更与偏差：
  - 验收报告已更新为 **`Accepted`**：[20261225-workspace-file-workbench.md](../../verification/20261225-workspace-file-workbench.md)；严格遵循审查职责，本角色全程未修改任何业务代码、未执行 `git commit` / `git push`。
  - 首轮审查发现 0 P0 / 3 P1 / 7 P2；经主责完成全部 3 项 P1（`P1-1` 未跟踪 `"?"` 契约、`P1-2` 带行号 Markdown 直达源码高亮、`P1-3` 文件树根节点外部 IDE 入口）及 7 项 P2（`P2-1`～`P2-7`）定向修复后，第二轮逐文件 diff 审查与全量复跑均确认闭环，`A01`–`A07` 全部满足。
- 检查结果（均在 `D:/SourceCodes/mywork/conflua-file-workbench` 独立复跑）：
  - 后端（第二轮）：`mypy src tests`（538 files, 0 issues）、`ruff check src tests`、`ruff format --check src tests`（541 files）、定向回归 `pytest`（129 passed in 6.40s）全绿；首轮全量 `pytest tests/unit` `1634 passed, 1 failed`（唯一失败为无关既有用例 `test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` Windows 非提权 `WinError 1314`）。
  - 前端（第二轮）：`typecheck`、`lint`、`format`、`test`（189 files / 1207 tests in 8.01s）、`build`（25.57s）全绿；`web/dist/assets/` 实证存在独立 `monacoRuntime-A4nwxBoR.js`（4,237.03 kB）与 5 个 `/static/assets/*.worker-*.js` 离线 worker，主入口 `index-BkIWCuoM.js` 零静态引入 Monaco、零外网 CDN 引用。
  - 补充验证（第二轮）：`git diff --check` 通过；中英 `i18n`（`externalEditor` 19 项、`workspace` 73 项）键名与占位符 100% 对称；FastAPI `TestClient` 真实双根工作区冒烟确认目录 `git/diff?path=src` 返回 `422 workspace_not_a_file`、`.git.` 返回 `403`、`tx_called=0`；`App.vue` / `RoomSwitcher.vue` / `ChannelBar.vue` / `migrations/` / `desktop/` / `mobile/` 与主仓均零改动。
- 风险与阻塞：无阻断风险（`Accepted`）；剩余非阻断建议为本地 `make desktop` 实机快速点检 Monaco Worker/主题/外部 IDE 唤起，`desktop/` Rust 门禁因零改动未运行。
