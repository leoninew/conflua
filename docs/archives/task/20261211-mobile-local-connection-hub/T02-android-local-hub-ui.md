# Task / 子任务 T02：android-local-hub-ui

最后修改时间: 2026-12-11 20:20:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-mobile-local-connection-hub.md`
  - 总计划：`docs/plan/20261211-mobile-local-connection-hub.md`（`rev1`，任务 ID `T02`）
- **交付与验收**：覆盖 `A01`–`A03`、`A06`、`A07` 中 Android 唯一本地 Hub 页面（连接管理 + 客户端设置）的 UI、交互、双语、深浅色主题、内联脚本健壮性及双文件同步一致性。
- **工作范围与直接依赖**：
  - 允许修改：`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`（须与前者字节级完全一致），以及本子任务文档。
  - **禁止修改**：`mobile/android/app/src/main/java/`、`mobile/android/app/src/main/res/`、`mobile/android/app/src/test/`、`web/`、`src/`、`tests/`、`gate/`。
  - 直接前置依赖：无（基线 `develop` @ `396d078`，严格按总计划契约 2.2 与 `T01` 并行实施）。
- **技术方案与检查**：
  1. **顶栏统一（对齐 Web 二级页规范）**：
     - 彻底废除「无法连接设备」标题；在 `connections` 视图顶栏左侧恒为纯文字标题「连接管理 / Connections」（**无 Logo**），在 `settings` 视图左侧恒为「设置 / Settings」。
     - 顶栏右侧操作：
       - `connections` 视图且 `canReturn === true`：显示 `← 返回`（触发 `/close` 收起浮层回聊天室）；
       - `connections` 视图且 `canReturn === false`：显示设置齿轮图标按钮（带更新红点提示，点击切到 `settings` 视图）；
       - `settings` 视图：显示 `← 返回`（若从 `connections` 进入则切回 `connections`，若从聊天室直达 `settings` 且 `canReturn === true` 则触发 `/close` 回聊天室）。
  2. **「连接管理」视图精简与对齐 Web `/connections`**：
     - 顶部紧凑错误条（仅当 `notice != null` 时显示）：展示目标设备名（若有）、具体失败原因、右侧/下方单行提供「重试连接 / 授予权限并重试」（触发 `/retry`）与关闭按钮；**移除旧版重复的第二个「添加设备」按钮**。
     - 列表区标题统一为「已连接设备 / Connected devices」，右侧保留唯一「+ 添加设备」链接/按钮；空态文案统一为「暂无已连接的设备。」（英文对齐 Web）。
     - 设备卡片完整保留现有能力并对齐样式：设备图标、名称、多通道徽章（`局域网` / `公网`）、连接中状态、点击智能连接（`/connect-device`）、右侧 `⋯` 菜单（刷新当前设备、按具体通道连接、重命名、移除单条非活跃通道、移除设备），以及添加设备/重命名/删除确认模态框。
     - 彻底清除页面内所有旧词「网关 / gateway」及不准确文案。
  3. **新增「客户端设置」子视图（对齐 Web `/client-settings`）**：
     - 外观：跟随系统 / 浅色 / 深色（分段选择或卡片选项，选择后即时切换页面 `data-theme` 并发送 `/save-preferences`）。
     - 语言：跟随系统 / 简体中文 / English（选择后即时更新界面文案并发送 `/save-preferences`）。
     - 自动朗读：开关控件（对齐本地 `autoReadAloud`，切换即发送 `/save-preferences`）。
     - 默认设备名称：文本输入框（placeholder 使用 `defaultDeviceLabel`，限长 64 字符）+ 「保存」按钮，校验后发送 `/save-preferences` 并给出保存反馈。
     - 关于与更新：
       - 当前版本（`appVersion`）+ 检查更新 / 发现新版本下载 / 下载进度条与取消 / 验证中 / 需授权安装 / 立即安装 / 错误重试（对接 `window.updateAppUpdateState(snapshot)` 及 `/update-check`、`/update-download`、`/update-cancel`、`/update-install`）；
       - GitHub 仓库入口（触发 `/open-github`）。
  4. **协议与安全约束**：
     - 严格遵守 CSP `default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'`，不引用任何外链样式/字体/图片/脚本。
     - 完整实现总计划契约 2.2 的全部 `window.*` 挂载函数及 `window.__confluaPanelBack()` 返回栈处理（先关弹窗/菜单 → 再从 `settings` 返回 `connections` → 最后返回 `false`）。
     - 所有动态文案使用 `textContent` 构建，避免 XSS/HTML 注入；兼容暗黑/浅色/系统主题及安全区 `env(safe-area-inset-*)`。
  5. **必跑检查**：
     - 使用 Node 提取并校验 `mobile/www/index.html` 内联 `<script>` 语法零报错。
     - 将 `mobile/www/index.html` 完整复制到 `mobile/android/app/src/main/assets/public/index.html` 并验证两文件 SHA-256 完全一致。
     - `git diff --check` 无空白异常。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`，分配编号 `A01-T02-r1`，执行者 `agy (gemini-4-hydrogen-high)`，授权来源 2026-12-11 用户 `/lead` 指令。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，分支 `develop` @ `396d078`，无前置任务依赖。
- 回报位置与渠道：更新本文件「进展与交付」章节并向主会话汇报。
- 接收记录：已接收任务 `A01-T02-r1`（2026-12-11），已完整核对意图、总计划契约 2.2 及 Web 端参照实现，严格限定修改范围在 `mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html` 与本子任务文档。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成（无阻塞）。
- 交付：
  - 重写唯一本地 Hub 页面 [mobile/www/index.html](file:///d:/SourceCodes/mywork/conflua/mobile/www/index.html)，并字节级同步至 [mobile/android/app/src/main/assets/public/index.html](file:///d:/SourceCodes/mywork/conflua/mobile/android/app/src/main/assets/public/index.html)：
    1. **顶栏与安全规范**：保持既有 CSP（`default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'`）与零外链资源，动态文本全部使用 `textContent` 构建；顶栏统一无 Logo，`connections` 视图恒为「连接管理 / Connections」（废除「无法连接设备」），`settings` 视图为「设置 / Settings」；`connections` 且 `canReturn=true` 显示 `← 返回`（`/close`），`canReturn=false` 显示带更新红点的设置齿轮图标；`settings` 右侧显示 `← 返回`（从连接管理进入则退回连接管理，直达 `settings` 且 `canReturn=true` 则触发 `/close`）。
    2. **连接管理视图**：顶部紧凑错误条仅在 `notice != null` 时渲染，展示目标设备名/地址、失败原因、`重试连接 / 授予权限并重试`（`/retry`）与关闭按钮，彻底移除重复的第二个「添加设备」按钮；列表标题统一「已连接设备 / Connected devices」，右侧保留唯一 `+ 添加设备`，空态文案「暂无已连接的设备。 / No connected devices yet.」，彻底清除页面内「网关 / gateway」残留词；完整保留设备卡片、局域网/公网通道标签与按通道连接、操作菜单（刷新、按指定通道连接 `/connect-endpoint`、重命名、移除单通道 `/delete-endpoint`、移除设备 `/delete-device`）以及添加/重命名/删除模态弹窗与地址校验预览。
    3. **客户端设置视图**：实现外观（跟随系统 / 明亮 / 暗色）、语言（跟随系统 / 简体中文 / English）、自动朗读开关、默认设备名称输入（`maxlength="64"`、`defaultDeviceLabel` 占位与控制字符校验 + 保存反馈），实时发送 `/save-preferences?theme=...&language=...&locale=...&autoReadAloud=0|1&deviceLabel=...`；关于与更新区展示当前版本（`appVersion`）、GitHub 入口（`/open-github`），并完整对接 `appUpdate` 全状态（`idle` / `checking` / `up_to_date` / `available` / `downloading` 进度与取消 / `verifying` / `permission_required` / `ready_to_install` / `installing` / `error`）及 `/update-check`、`/update-download`、`/update-cancel`、`/update-install`。
    4. **契约 2.2 挂载接口**：完整实现 `window.showHub(payload)`、`window.updateDeviceState(devices, activeDeviceId, activeEndpointId)`、`window.showDeviceActionResult(detail)`、`window.setDeviceActionPending(deviceId)`、`window.showInvalidDeviceAddress(missingInstanceId)`、`window.applyClientPreferences(prefs)`、`window.applyAppearance(theme, locale)`、`window.updateAppUpdateState(snapshot)` 及 `window.__confluaPanelBack()` 返回栈处理。
- 版本和证据：
  - 工作区基线：`develop` @ `396d078`，分配编号 `A01-T02-r1`。
  - `mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` SHA-256 一致：`FF10FABC63FC5C332BE92519423188C3041C82431F6E87D59C0CFEB164E5D9B2`。
- 检查和验收：
  - Node `vm.Script` 内联 JS 语法校验通过（65,407 字符零报错），78 个 DOM ID 引用全部核对存在，未检测到 `innerHTML` 与 `网关`/`gateway` 残留词。
  - Node 模拟 DOM 行为冒烟测试通过（覆盖 `showHub`、`notice` 重试、视图切换、`__confluaPanelBack`、`/close`、`/save-preferences`、`updateAppUpdateState`、`applyClientPreferences`、`applyAppearance`、`showInvalidDeviceAddress`）。
  - 双文件 SHA-256 核对完全一致（`Match: True`）。
  - `git diff --check -- mobile/www/index.html mobile/android/app/src/main/assets/public/index.html docs/task/20261211-mobile-local-connection-hub/T02-android-local-hub-ui.md` 通过，无空白异常。
- 风险与未完成项：无阻塞或未完成项；实际 Android WebView 联调与 APK 编译将在 `T01` 合流后于 `T04` 统一验证。
