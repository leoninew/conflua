# Task / 子任务 T05：integration-verification-and-docs

最后修改时间: 2026-12-17 15:43:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`（任务 ID：`T05`，频道任务 `T5` / `0SJ8RZ9TW02XN`，方案修订：`rev2`）
- 交付与验收：
  - 基于真实 Diff 审查 `T01`–`T04` 全部代码变更，核对 13 个 `ShortcutId` 契约一致性、界面克制呈现、Reka UI `PopperRoot` 零冲突、全局设备/穿梭菜单 `↑ / ↓` 选行闭环、录制态锁、自定义改键/取消后全处 UI 实时同步及 `KeepAlive` 失活边界；
  - 修复集成阶段的跨组件胶水或边界偏差（如有）；
  - 复跑全量前端质量门禁与生产构建；
  - 同步更新中英文用户帮助文档（`help/content/` 对应章节简明列出 PC 端快捷键表及自定义管理说明）；
  - 产出 SpecFlow 验证报告 `docs/verification/20261217-pc-keyboard-shortcuts.md`；
  - 验收覆盖：`A01`–`A08` 整体验收。
- 工作范围与直接依赖：
  - **直接前置任务**：`T02`（已审查接受）、`T03`（已审查接受）、`T04`（已审查接受）。
  - **可写文件范围**：
    - `web/`（仅限集成修补与回归测试）
    - `help/content/` 中英文对应指南文档（如 `projects-channels.md` / `settings-updates.md` 及其英文版）
    - `docs/verification/20261217-pc-keyboard-shortcuts.md`（通过 SpecFlow 脚本生成后填写）
    - `docs/plan/20261217-pc-keyboard-shortcuts.md`（更新最终执行与审查结论）
  - **共享约束**：不引入未获授权的额外功能或后端/移动端改动；Git 提交与推送仅在用户明确授权后执行。
- 技术方案与检查：
  1. **跨任务真 Diff 与边界核对**：
     - 核对默认键位表、速查弹窗、设置管理卡片、所有 Tooltip/原生 `title`/`aria-keyshortcuts` 全部同源于 `keyboardShortcuts.ts`；
     - 核对自定义改键、取消（设为 `null`）、单项重置与全部重置后，所有 Tooltip、`title`、菜单灰字与速查弹窗实时更新（已取消项不残留空括号或无效键帽）；
     - 核对 `DesktopPeerSwitcher` 与 `ProjectDeviceShuttle` 快捷键呼出后自动高亮首/当前项、`↑ / ↓` 循环选行、`Enter` 选择、`Esc` 还原焦点且零 `AppTooltip` 嵌套；
     - 核对移动端 `≤720px` 与 Android 壳零副作用。
  2. **文档同步**：
     - 更新中英文用户指南，补充 PC 端默认快捷键表、速查入口（`Ctrl/Cmd + /`）及设置页自定义管理说明。
  3. **全量验证命令**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format`
     - `pnpm --dir web test`
     - `pnpm --dir web build`
     - `git diff --check`
  4. **验证留痕**：
     - 使用 SpecFlow `create_document.py verification 20261217-pc-keyboard-shortcuts` 创建并填写验证报告，逐条对照 `A01`–`A08` 附上真实命令输出与证据。

## Handoff and reception / 交接与接收

- 分配与授权：登记于权威总计划 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`）；频道任务 `T5`（`0SJ8RZ9TW02XN`）；由主责 `产品` 在 `T02`、`T03`、`T04` 全部审查接受后统筹执行。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022` + 已审查接受的 `T01`、`T02`、`T03`、`T04` 工作区交付）。
- 回报位置与渠道：完成后更新总计划与验证报告，并于频道 `0SJ7226KM03SQ` 向 `用户` 汇报验收结果。
- 接收记录：2026-12-17 15:38 `产品`（`0SJ8J0KB003A2`）在 `T01`–`T04` 全部审查通过后认领频道任务 `T5`（`0SJ8RZ9TW02XN`）并置为 `in_progress`，执行跨任务联调、帮助文档同步与全量门禁验证。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部集成审查、2 处微调打磨、中英文帮助文档同步、全量质量门禁/构建验证及 SpecFlow 验证报告留痕，无阻塞。
- 交付：
  - 集成细节打磨：`web/src/domains/room/RoomConversationHeader.vue`（聊天/任务标签快捷键取消后不弹出冗余纯文本 Tooltip）、`web/src/domains/settings/ShortcutsSettingsCard.vue`（条目 `<li>` 补 `@focusout` 确保键盘 `Tab` 离开冲突按钮组后同样释放录制态暂停锁）；
  - 帮助文档同步：`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`help/content/collaboration/projects-channels.md`、`help/content/en/collaboration/projects-channels.md`；
  - 验证报告与计划收口：`docs/verification/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基于 `c3ff8022`，未提交）。
- 检查和验收：
  - `pnpm --dir web typecheck`：通过（0 errors）
  - `pnpm --dir web lint`：通过（0 errors, 0 warnings）
  - `pnpm --dir web format`：通过（All matched files use Prettier code style!）
  - `pnpm --dir web test -- --reporter=basic`：通过（141 test files / 982 tests passed）
  - `pnpm --dir web build`：通过（`vite build --mode prod` built in 8.65s）
  - `git diff --check`：通过
- 风险与未完成项：无阻塞；未执行 `git commit` / `git push`，待用户确认。
