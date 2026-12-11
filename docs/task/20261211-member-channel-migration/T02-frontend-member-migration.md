# Task / 子任务 T02：frontend-member-migration

最后修改时间: 2026-12-11 14:22:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261211-member-channel-migration.md`、`docs/plan/20261211-member-channel-migration.md`（`T02`，方案修订 `rev1`）
- 交付与验收：完成 Toast 快捷按钮、成员编辑模态窗当前目录展示与同目录频道迁移、方案 A 分组联动、移动端适配、i18n 与前端单测，满足验收标准 `A01`、`A02`、`A05`、`A06`。
- 工作范围与直接依赖：
  - 可写文件（仅限 `web/` 与本文档，禁止修改后端 Python 文件）：
    - `web/src/stores/toasts.ts`
    - `web/src/components/AppToasts.vue`
    - `web/src/style.css`
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/memberDisplayName.ts`
    - `web/src/domains/room/MemberEditDialog.vue`
    - `web/src/domains/room/member-session.css`
    - `web/src/domains/room/RoomPage.vue`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/tests/` 下对应单元测试文件（如 `memberEditValidation.test.ts`、`toasts.test.ts` 等）
    - 本文档 `## Handoff and reception` 接收记录与 `## Progress and submission` 章节
  - 直接前置依赖：无（基于 `cc4bc1a` 与总计划锁定契约直接并行实施）。
- 技术方案与检查：
  1. **Toast 快捷按钮**：
     - `web/src/stores/toasts.ts` 新增 `ToastAction = { label: MessageDescriptor; onClick: () => void }`，`ToastMessage` 新增可选 `action?: ToastAction`；`show/success/info/error` 兼容现有调用并支持可选第二个参数 `{ action?: ToastAction }`。
     - `web/src/components/AppToasts.vue` 使用 Reka UI `ToastAction` 渲染快捷按钮（点击执行 `toast.action.onClick()` 并关闭 Toast）；在 `web/src/style.css` 补充 `.app-toast-action` 样式（兼顾窄屏换行与移动端触控热区）。
  2. **API 类型与目录过滤纯函数**：
     - `web/src/services/roomApi.ts`：`UpdateMember` 新增 `targetChannelId?: string`；`ChangedMember` 新增可选 `channelId?: string | null`。
     - `web/src/domains/room/memberDisplayName.ts`：
       - 新增目录规范化与同目录活跃频道过滤纯函数（兼容 Windows 反斜杠、驱动器盘符大小写及末尾斜杠，仅保留当前项目内 `status === "active" && !archivedAt` 且目录一致的频道，同时保留当前频道）；
       - 扩展 `validateMemberEditSubmission` 支持 `targetChannelId` / `currentChannelId` / `migratableChannelIds`：当 `targetChannelId` 指向其他频道时，自动输出 `targetChannelId`、忽略并不发送 `groupId`（方案 A），即使未改名也允许提交。
  3. **`MemberEditDialog.vue` 与移动端适配**：
     - Props 新增 `currentChannelId?: string`、`workingPath?: string`、`channels?: Channel[]`。
     - 展示只读「当前目录」字段（绑定 `workingPath`，含完整路径 `title`，在 `member-session.css` 中处理窄屏折行/省略防横向溢出、紧凑排版）。
     - 新增「所属频道」`AppSelect`（默认选中当前频道，选项为过滤后的同目录活跃频道；当仅剩当前频道时禁用并展示轻提示“当前目录下暂无其他可迁移频道”）。
     - 方案 A 分组联动：当选中其他目标频道时，暂存当前分组草稿并将 `groupId` 切为 `null`（无分组）且禁用 `MemberGroupSelect`，下方给轻提示（“迁移后不保留原频道分组，可在目标频道重新分组”）；切回当前频道时自动恢复之前的分组选择。
     - 确保移动端（360–430px 宽度、触控高度、软键盘滚动）无横向溢出与遮挡。
  4. **`RoomPage.vue` 接入**：
     - 给 `<MemberEditDialog>` 传入 `:current-channel-id="currentChannelId"`、`:working-path="currentChannel?.workingPath ?? snapshot?.workingPath"`、`:channels="activeChannels"`。
     - `saveMember` 识别迁移（`Boolean(request.targetChannelId && request.targetChannelId !== channelId)`）：
       - 迁移成功：留在当前频道、关闭编辑窗（及该成员终端抽屉）、刷新源频道元数据，弹出带「前往」快捷按钮的 `toasts.success`（“已迁移至 {channel}”，点击「前往」调用 `selectChannel(targetChannelId)`）。
       - `member_update_partial` 且属于迁移：刷新源频道、关闭编辑窗与终端抽屉、弹提示告知成员已迁移但会话名未更新（并附「前往」按钮）。
  5. **i18n**：同步补齐 `zh-CN.ts` 与 `en.ts` 的新表单文案、提示、Toast 文案与错误码（`channel_directory_mismatch`、`member_migrate_group_forbidden`、`channel_archived`、`member_session_conflict` 等，先核对已有 key 避免重复）。
  6. **检查命令**（注意 Windows 本机 pnpm 版本提示，直接调用 `web/node_modules/.bin/`）：
     - `Set-Location web; .\node_modules\.bin\vitest.cmd run`
     - `Set-Location web; .\node_modules\.bin\vue-tsc.cmd --noEmit`
     - `Set-Location web; .\node_modules\.bin\eslint.cmd .`
     - `Set-Location web; .\node_modules\.bin\prettier.cmd --check .`

## Handoff and reception / 交接与接收

- 分配与授权：分配编号 `A01-T02-r1`，执行者 `前端开发（0SGAMC05801GT）`，主责 `产品（0SG9BHGN401ES）`，授权依据：频道 `0SG9BE9AC00K9` `#9`、`#11`、`#12`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `cc4bc1a`。
- 回报位置与渠道：写入本文档 `## Handoff and reception` 与 `## Progress and submission`，并通过 Conflua `message_publish` 在频道 `0SG9BE9AC00K9` `@产品` 回报（引用派发消息）。
- 接收记录：2026-12-11 14:12 `前端开发（0SGAMC05801GT）` 已接收 `A01-T02-r1`（基线 `cc4bc1a`），任务 `0SGAMR704013J` 已置为 `in_progress`，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：2026-12-11 14:22 已完成全部 T02 开发、移动端适配、i18n 与单元测试，无阻塞。
- 交付：
  1. **Toast 快捷按钮**：扩展 `web/src/stores/toasts.ts` 支持 `ToastAction = { label, onClick }` 与可选 `ToastOptions`；`web/src/components/AppToasts.vue` 接入 Reka UI `ToastAction`（含必填 `alt-text` 与点击关闭联动）；`web/src/style.css` 新增 `.app-toast-body`、`.app-toast-action`、移动端安全区和触控热区样式，并加固 `.app-select-trigger` 窄屏省略防溢出。
  2. **API 类型与目录过滤/提交校验**：`web/src/services/roomApi.ts` 的 `UpdateMember` 新增 `targetChannelId?: string`、`ChangedMember` 新增 `channelId?: string | null`；`web/src/domains/room/memberDisplayName.ts` 新增 `normalizeWorkingDirectory`、`isSameWorkingDirectory`、`filterMigratableChannels` 并扩展 `validateMemberEditSubmission`（跨频道迁移输出 `targetChannelId`、按方案 A 忽略且不发送 `groupId`、校验目标频道可用性、支持仅换频道不改名提交）。
  3. **`MemberEditDialog.vue` 与移动端适配**：新增 `currentChannelId`、`workingPath`、`channels` Props；展示只读「当前目录」（含完整路径 `title`、`overflow-wrap: anywhere` 紧凑排版）；新增「所属频道」`AppSelect`（仅列同项目同目录活跃非归档频道，无其他可迁移频道时禁用并显示轻提示）；实现方案 A 分组联动（切到其他频道时暂存草稿、自动置空并禁用分组且显示轻提示，切回当前频道恢复草稿）；在 `web/src/domains/room/member-session.css` 补充 480px 以下紧凑边距与滚动防溢出规则。
  4. **`RoomPage.vue` 接入与 i18n**：向 `MemberEditDialog` 传入 `currentChannelId`、`workingPath` 与排序后的 `orderedActiveChannels`；`saveMember` 区分普通保存与跨频道迁移，迁移成功后留在当前频道、关闭编辑窗及该成员终端抽屉、刷新源频道元数据并弹带「前往」快捷按钮的成功 Toast（点击跳转目标频道），同步处理迁移场景下的 `member_update_partial`；`web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐表单/校验/Toast 文案与 `channel_directory_mismatch`、`member_migrate_group_forbidden` 错误码。
  5. **单元测试**：扩充 `web/tests/stores/toasts.test.ts` 与 `web/tests/domains/room/memberEditValidation.test.ts`。
- 版本和证据：基线 `cc4bc1a`（工作区 `D:/SourceCodes/mywork/conflua`），变更仅限 `web/` 12 个文件（`+722 / -39`）与本文档，未触碰后端文件。
- 检查和验收（均在 `web/` 下通过 `.\node_modules\.bin\` 执行）：
  - `.\node_modules\.bin\vitest.cmd run`：104 个测试文件、767 个用例全部通过（含 `toasts.test.ts`、`memberEditValidation.test.ts`、`i18n.test.ts`）。
  - `.\node_modules\.bin\vue-tsc.cmd --noEmit`：通过（0 errors）。
  - `.\node_modules\.bin\eslint.cmd .`（全量）及格式化后对 10 个改动 TS/Vue 文件复核：通过（0 errors, 0 warnings）。
  - `.\node_modules\.bin\prettier.cmd --check .`：通过（All matched files use Prettier code style!）。
- 风险与未完成项：本子任务为前端静态检查与 Vitest 单测验收，尚未在真实浏览器/Android WebView 中联调后端接口进行端到端视觉与交互验证（待 T01 后端合流后统一联调验收）。
