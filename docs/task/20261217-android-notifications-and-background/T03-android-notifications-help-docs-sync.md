# Task / 任务：T03-android-notifications-help-docs-sync

最后修改时间: 2026-12-17 17:10:00

## Task status / 任务状态

Todo

## Links / 关联文档

- Plan: [20261217-android-notifications-and-background.md](../../plan/20261217-android-notifications-and-background.md)
- Intent: [20261217-android-notifications-and-background.md](../../intent/20261217-android-notifications-and-background.md)

## Goal / 目标

同步更新 4 篇中英文帮助文档，清晰说明 Android 原生消息通知与点击直达、Android 13+ 通知权限申请、可选「后台保持连接」前台保活开关（默认关闭、支持在通知栏或设置页随时停止）及无第三方云推送的私有自托管架构。

## Scope and boundaries / 范围与边界

- **仅允许修改以下 4 篇帮助文档及回填本任务单**：
  - `help/content/multi-device/mobile.md`
  - `help/content/en/multi-device/mobile.md`
  - `help/content/reference/settings-updates.md`
  - `help/content/en/reference/settings-updates.md`
- **禁止修改**：`web/`、`mobile/`、`src/`；禁止运行 `git commit`/`git push`。

## Acceptance criteria / 验收标准

- 4 篇文档准确反映 Plan `rev1` 与 D01 默认关闭保活策略，风格一致、无冗余。
- `git diff --check` 通过。

## Delivery log / 交付记录

- **接收与状态**：已于 `2026-12-17 17:09` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX5-D03`）依据频道 `0SJ7226KM03SQ` 消息 `#72` 接收，频道任务 `0SJ9PWWQR035X` 已置为并保持 `in_progress` 待验收。
- **交付范围（严格限定在 T03 边界内）**：
  - `help/content/multi-device/mobile.md` & `help/content/en/multi-device/mobile.md`：补充 Android 原生后台消息通知与点击直达对应设备频道/消息、Android 13+ 按需运行期通知权限申请（拒权不影响其他功能）、可选「后台保持连接 / Keep connection in background」开关（默认关闭，以低优常驻通知保活，可随时在设置或通知栏点「停止」结束）及零第三方云推送私有自托管架构说明。
  - `help/content/reference/settings-updates.md` & `help/content/en/reference/settings-updates.md`：补充手机端偏好说明与「消息提醒」章节中的 Android 原生通知、权限与默认关闭的「后台保持连接」开关说明（强调零 FCM 等云推送、私有自托管）。
- **校验结果**：
  - `git diff --check -- help/content/multi-device/mobile.md help/content/en/multi-device/mobile.md help/content/reference/settings-updates.md help/content/en/reference/settings-updates.md docs/task/20261217-android-notifications-and-background/T03-android-notifications-help-docs-sync.md`：通过（0 errors）；未改动 `web/`、`mobile/`、`src/`。
