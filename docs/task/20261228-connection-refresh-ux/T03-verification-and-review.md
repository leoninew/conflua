# Task / 子任务 T03：verification-and-review

最后修改时间: 2026-12-28 09:46:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-connection-refresh-ux.md](../../intent/20261228-connection-refresh-ux.md)（`Accepted`）
  - 总计划：[20261228-connection-refresh-ux.md](../../plan/20261228-connection-refresh-ux.md)（`Accepted`，Rev 1，对应频道任务 `T4`）
- **交付目标与验收**：基于真实 `git diff` 对 `T01`（`mobile/`）与 `T02`（`web/`）进行独立代码审查、跨端契约核对与全量质量门禁验证，产出验收报告 `docs/verification/20261228-connection-refresh-ux.md`（满足 `A01`–`A07`）。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（频道 `T2`）与 `T02`（频道 `T3`）均交付且经主责初审合流；
  - 仅可编写验收报告 `docs/verification/20261228-connection-refresh-ux.md` 与更新本任务文档；发现阻塞缺陷直接附文件与行号回报主责安排修复复验。
- **实施步骤与检查入口**：
  1. 逐条对照 `A01`–`A07` 审查 `git diff`（含 Android Java 语法/空指针/线程安全/代次竞态、LocalHub 产物一致性、Web 首屏就绪时序与零延迟骨架、H5/PC 刷新状态与边界处理、中英 i18n 对称性）；
  2. 独立复跑质量门禁：
     - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`
     - `cd mobile && corepack pnpm run typecheck:hub && corepack pnpm run build:hub`（并核对 `git status` 确认 `mobile/www/index.html` 与源码构建结果一致无漂移）
     - `git diff --check`
  3. 使用 Flow 脚本生成并填写 `docs/verification/20261228-connection-refresh-ux.md`，如实记录所有实跑命令结果与本机无 JDK/Android SDK 的未运行项（`make android-test` / APK 真机验证）。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`（分支 `docs/tauri-go-backend`，基线 `ea139b29`）
- **实际变更与审查闭环**：
  - 已产出正式验收报告：[20261228-connection-refresh-ux.md](../../verification/20261228-connection-refresh-ux.md)（状态：`Accepted`）。
  - 初轮审查发现 1 处阻塞缺陷（**B1**：H5/PC 同版本原地刷新调用 `resetInstanceStores()` 后，`useNavigationActivity().reset()` 递增 `activeGeneration` 并停止轮询，而 `App.vue` 未重订阅导致未读红点与消息头轮询永久失效）并提出 2 条 Android 加固建议（**S1** `MainActivity.dismissLocalHubAfterBackgroundReload` 同步置 `sessionLoaded = true`；**S2** `LocalHubCoordinator.revealWhenPainted` 补充 `!host.isBackgroundReloadActive()` 守卫）。主责完成修复与单测补充后，已逐行复核 diff 并复跑全量门禁确认闭环通过。
- **检查结果（修复后最终复验）**：
  - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run build`：**通过**（exit 0，`built in 34.71s`）。
  - `cd web && corepack pnpm run test`：**194/195 文件、1275/1276 用例通过**（本次全部新增/修改单测含 B1 回归用例 100% 通过；唯一失败经核实为基线 `ea139b29` 既有无关断言 `tests/domains/workspace/mobileWorkspaceViewer.test.ts:350`）。
  - `cd mobile && corepack pnpm run typecheck:hub && corepack pnpm run build:hub`：**通过**（exit 0，`mobile/www/index.html` 重跑前后 SHA-256 均为 `c71f02014b0351053a56d1f9be839d378508617aae6deb1659e1df6841eae7b0`，无漂移）。
  - `mobile/hub/src/i18n.ts` 对称校验：**通过**（113/113 键 100% 对称）；`web/src/i18n/{zh-CN,en}.ts` 对称（`tests/i18n.test.ts` 通过）。
  - `git diff --check`（本次范围路径）：**通过**（exit 0）。
  - **未运行项（环境限制）**：本机 macOS 无 JDK / Android SDK（`java -version` 无运行时），未运行 `make android-test` 与真机 APK 验收；已完成所有变更/新增 Java 文件逐行静态审查。
- **风险与阻塞**：
  - 无任务内阻塞；
  - 需在具备 JDK / Android SDK 的环境补跑 `make android-test` 与真机 APK 回归；
  - 未触碰无关未追踪文件，未执行 `git commit` / `git push`。
