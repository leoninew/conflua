# Task / 子任务 T04：integration-verification-and-docs

最后修改时间: 2026-12-17 09:41:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-project-device-shuttle.md`、`docs/plan/20261217-project-device-shuttle.md`（任务 ID：`T04`，方案修订：`rev1`）
- 交付与验收：
  - 基于真实 `git diff` 逐项核对 `T01`（PC 后端）、`T02`（Android 原生壳）、`T03`（Web 前端）跨端字段、路径与错误语义一致性，必要时做集成胶水修平；
  - 复跑 Python、Web 与 Android 全量检查与构建门禁；
  - 更新用户使用文档（`help/content/guide/remote-access.md` 及相关说明）并产出 SpecFlow 验证报告 `docs/verification/20261217-project-device-shuttle.md`；
  - 验收覆盖：`A01`–`A07` 全量闭环。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受）、`T02`（已审查接受）、`T03`（已审查接受）。
  - **可写文件范围**：
    - `docs/intent/20261217-project-device-shuttle.md`、`docs/plan/20261217-project-device-shuttle.md`、`docs/verification/20261217-project-device-shuttle.md`
    - `help/content/guide/remote-access.md`（及对应英文版如有）
    - 集成审查发现的必要跨端小幅修复文件（如有）
  - **共享约束**：须在 `T01`/`T02`/`T03` 全部提交并通过单域审查后执行；不自动执行 `git commit` / `git push`（待用户授权）。
- 技术方案与检查：
  1. **跨端契约核对清单**：
     - 后端 `Room.repositoryKey` ↔ 前端 `roomApi.ts` ↔ Android `DeviceProjectIndexStore` 字段名与类型完全一致；
     - `GET /local/remote-peers/projects` 响应结构（`localDevice`/`peers`/`preferredTargetId`/`liveStatus`）与前端 `remotePeersApi.ts` 校验器完全一致；
     - Android `AndroidShellBridge` 三个新方法名、入参顺序、JSON 返回结构与 `conflua-device-project-switch-result` 事件名及载荷与前端 `capacitorShellInfo.ts` 完全一致；
     - URL `?repo=` 参数编解码在 Android `DeviceTargetRoutePolicy`、Web `router/index.ts`（含 `/remote/pair` 重定向）与 `useRoomDataSync.ts` 中端到端一致；
     - 安全检查：确认 Git remote 凭据与 `grant_token` 不出现在任何 API 响应、日志、本地存储或 URL 中；确认 Android 路径白名单拦截恶意输入。
  2. **全量检查命令**：
     - `uv run pytest`
     - `uv run mypy src`
     - `uv run ruff check src tests`
     - `uv run ruff format --check src tests`
     - `pnpm --dir web typecheck && pnpm --dir web lint && pnpm --dir web format:check && pnpm --dir web test && pnpm --dir web build`
     - `cd mobile/android && .\gradlew.bat testDebugUnitTest`
     - `git diff --check`
  3. **文档与验证报告**：
     - 运行 SpecFlow 脚本生成 `docs/verification/20261217-project-device-shuttle.md`，逐条记录 `A01`–`A07` 实测证据、命令输出摘要与剩余风险（如 Android 真机跨源穿梭冒烟清单）。

## Handoff and reception / 交接与接收

- 分配与授权：由主责 `产品`（`0SJ605RPC003Y`）统筹执行；频道任务 `T4`（`0SJ65PVM8006F`）；授权依据：频道 `0SJ6011ZR03KF` 消息 `#8`，待 `T01`/`T02`/`T03` 全部交付并审查接受后启动。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，前置交付版本待 `T01`/`T02`/`T03` 完成后补记。
- 回报位置与渠道：验证报告写入 `docs/verification/20261217-project-device-shuttle.md`，并在频道 `0SJ6011ZR03KF` 向 `@用户` 汇报最终验收结果。
- 接收记录：2026-12-17 09:35 由主责 `产品`（`0SJ605RPC003Y`）在 `T01`/`T02`/`T03` 全部交付后接手执行，已将频道任务 `T4` 置为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成跨端真 Diff 契约审查、2 处集成胶水强化、全量三端自动化门禁复跑、中英文多端指南更新与验证报告定稿，无阻塞。
- 交付：
  - 集成微调：`web/src/services/remotePeersApi.ts`（`preferredTargetId` 兼容 `null`/`undefined`）、`web/src/domains/remote/useProjectShuttle.ts` 与 `web/src/i18n/{zh-CN,en}.ts`（Android `permission_denied`/`ssl_error` 精确本地化提示）。
  - 使用文档：`help/content/multi-device/multi-pc.md`、`help/content/en/multi-device/multi-pc.md`、`help/content/multi-device/mobile.md`、`help/content/en/multi-device/mobile.md`。
  - 验证报告：`docs/verification/20261217-project-device-shuttle.md`；同步更新总计划 `docs/plan/20261217-project-device-shuttle.md`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1217`，分支 `conflua/1217`，基线 `ac95ef29`（未自动提交），详见验证报告与 `git status --short`。
- 检查和验收：
  - Python：`uv run pytest`（`1293 passed`）、`uv run pytest tests/integration/test_repository_sql.py`（`10 passed`）、`uv run mypy src`（342 文件 0 问题）、`uv run ruff check src tests`、`uv run ruff format --check src tests` 全通过；
  - Web：`pnpm --dir web typecheck`、`lint`、`format`、`test`（126 文件 / 908 用例）、`build` 全通过；
  - Android：`.\gradlew.bat testDebugUnitTest --rerun-tasks`（40/40 执行，13 套件 78 用例 0 失败）+ `compileDebugJavaWithJavac` 全通过；
  - `git diff --check` 通过。
- 风险与未完成项：Android 真机跨源穿梭与多台真实 PC 联调冒烟待实机环境核验；未自动 commit/push；本次临时研发会话待用户决定保留或清理。
