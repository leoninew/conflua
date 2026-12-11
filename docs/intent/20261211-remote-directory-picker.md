# Intent / 意图：移动端及非本机桌面端项目目录浏览与选取能力

最后修改时间: 2026-12-11 08:24:00

## Review status / 审查状态

Accepted。用户在频道 `0SG83BQCW03MX` 消息 `seq:4` 采纳实现路径评估并授权按 SpecFlow + Lead 组织协同实施与验收。

## Background and goals / 背景与目标

- 当前 Conflua 移动端（Capacitor Android App / 手机浏览器）与 PC 端共用新建/编辑项目表单 `web/src/domains/room/RoomSetupDialog.vue`。
- 此前 `20261203-webview-path-picker` 仅在 WebView 桌面端连本机时（`isDesktopShell() && isLocalTarget()`）通过 `window.pywebview.api.pick_directory` 调用 OS 原生目录选择器；移动端、纯 Web 浏览器及桌面端控制远端 Peer 实例时「浏览」按钮被隐藏，只能手输完整绝对路径。
- 移动端新建/编辑项目所选目录位于**当前连接的目标宿主机（PC / 服务器）**，而非手机本地存储。
- 本次目标：补齐宿主机只读目录浏览 HTTP API 与前端内嵌目录选择器，使移动端（LAN / Gate）、纯 Web 浏览器及桌面端控制远端 Peer 都能像 PC 端一样浏览并选取工作目录，同时保留 PC 桌面连本机使用系统原生目录选择器的体验。

## Scope / 范围

- **后端（宿主机只读目录枚举 API）**：
  - 新增 `GET /api/filesystem/directories`（`path`、`include_hidden`、`limit` 均走 Query 参数，确保透明兼容 Gate 代理的 `HasUnsafePath` 校验、LAN 直连与 Desktop Peer Proxy）。
  - 跳过数据库事务中间件（纯文件系统只读查询）。
  - 支持初始路径回溯定位（存在即定位、不存在回溯至最近存在父目录、空或无效回退至用户主目录，并返回 `fallbackFrom`）、Windows 磁盘根列表与 POSIX `/` 根、仅列子目录、按名称排序、默认隐藏 `.` 开头及 Windows 隐藏/系统目录、数量截断保护（默认 `limit=200`，最大 `500`）与权限/UNC 错误规范返回。
- **前端（内嵌目录选择器与表单接入）**：
  - 新增 `web/src/services/filesystemApi.ts` 调用 `/api/filesystem/directories`（自动继承现有 `api.ts` 的 Gate / LAN / Peer 路由与中止能力）。
  - 新增跨端内嵌目录选择器组件 `web/src/domains/room/DirectoryPickerDialog.vue`：
    - 窄屏移动端（`<= 720px`）采用 `AppSheet` 底部抽屉，宽屏采用 `AppDialog`，天然复用现有 `useBackHandler` 返回键栈（关闭选择器不误关外层新建项目弹窗）。
    - 提供顶部可横向滚动面包屑、返回上级、快捷入口（主目录、Windows 盘符、已有项目常见父目录）、当前层级过滤搜索、隐藏目录开关、刷新、已关联项目目录标记、回退/截断提示与底部「选择当前目录」确认栏。
    - 监听远端实例切换（`onRemoteInstanceChange` / `sessionGeneration`），切换目标主机时中止在途请求并关闭选择器。
  - 在 `RoomSetupDialog.vue` 始终显示工作目录右侧的「浏览」按钮：PC 桌面连本机继续调 `pickDesktopDirectory`，其余所有场景打开 `DirectoryPickerDialog`。
  - **项目名称联动**：新建项目（非编辑已有项目）且「项目名称」为空时，选定目录回填路径后自动以所选目录的末级目录名预填名称（不超过 80 字符；已有输入或根目录名不覆盖）。
  - 同步补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 中英文文案。
- **不在本轮范围**：
  - 第一版保持纯只读浏览与选取，不新增「新建文件夹」写接口。
  - 不修改设置页 `AgentSettingsCard.vue` 的 CLI 可执行文件选择逻辑（保持仅桌面本机可浏览）。
  - 不修改 `gate/` 代理、`mobile/` Android 原生 Java 代码或房间持久化/校验契约（`normalize_workspace_path` 保持不变）。
  - 避开工作区当前并行的无关未提交改动：`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/useComposerFocus.ts`、`web/tests/domains/room/useComposerFocus.test.ts`。

## Acceptance criteria / 验收标准

- **A01（后端目录浏览接口与安全边界）**：`GET /api/filesystem/directories` 能正确返回目标宿主机的 `currentPath`、`parentPath`、`homePath`、`roots`、`entries`、`truncated`、`fallbackFrom`；仅返回子目录、正确处理隐藏目录过滤与排序、支持不存在路径自动回溯父目录或主目录、拒绝 `\x00` 与 Windows UNC 路径（422）、读取无权限目录返回 403 `directory_permission_denied`、超过 `limit` 正确截断并标 `truncated=true`，且不开启无意义的 DB 事务。
- **A02（移动端与非本机桌面端浏览与选取）**：在移动端（窄屏 `AppSheet`）、纯 Web 浏览器及桌面端控制远端 Peer 模式下，打开新建/编辑项目表单均可见工作目录右侧「浏览」按钮；点击可打开内嵌目录选择器，支持面包屑跳转、返回上级、快捷入口（主目录/盘符/已有项目父目录）、当前层级搜索过滤、切换隐藏目录、进入子目录并点击「选择当前目录」回填绝对路径；取消不覆盖原值。
- **A03（PC 桌面本机兼容与无回归）**：在桌面 WebView 连接本机（`isDesktopShell() && isLocalTarget()`）时，点击「浏览」仍优先调用系统原生 `FileDialog.FOLDER`；`AgentSettingsCard.vue` 行为保持不变。
- **A04（编辑定位与项目名联动）**：编辑已有项目或输入框已有路径时，点击「浏览」自动定位到当前目录（或回溯到最近存在的父目录并给出轻提示）；新建项目且名称为空时，选定普通目录后自动以目录名预填项目名，用户已有输入时不覆盖。
- **A05（移动端交互与远端隔离）**：窄屏使用 `AppSheet` 承载且触控目标友好；打开选择器时触发返回键仅关闭目录选择器而不关闭外层 `RoomSetupDialog`；切换远端目标实例时中止在途请求并关闭选择器，不会把旧主机路径写回新主机表单。
- **A06（质量门禁与测试）**：通过 `make check`（`mypy`、`ruff`、`vue-tsc`、`eslint`、`prettier`）、`make test`（后端 `pytest tests/unit` 含目录浏览单测 + 前端 `vitest` 含 `filesystemApi`、路径辅助函数、目录选择器与 `RoomSetupDialog` 及 `i18n` 单测）、前端生产构建 `pnpm build` 及 `git diff --check`。

## Workload and decomposition / 工作量与拆分

按前后端职责边界拆分为 3 个子任务（T01 与 T02 按冻结 HTTP 契约完全并行，写入目录零交叉）：

- **T01（后端宿主机只读目录浏览接口）**：实现 `filesystem` DTO、服务、异常与 `/api/filesystem/directories` 路由及后端单测（对应 A01、A06）。
- **T02（前端内嵌目录选择器与表单接入）**：实现 `filesystemApi.ts`、`DirectoryPickerDialog.vue`、`RoomSetupDialog.vue` 接入、中英文 i18n 及前端单测（对应 A02–A06）。
- **T03（联调审查、全量门禁与验证记录）**：主责审查真实 diff、执行全量门禁/构建/联调验证并输出验证记录（对应 A01–A06）。

## Questions and decisions / 未决问题与决定

- **2026-12-11（用户 `seq:4` 确认）**：采纳推荐路径 A（服务端只读目录浏览 API + 前端内嵌目录选择器），默认按以下边界推进：
  1. 开放范围：PC 桌面连本机继续用 OS 原生选择器；移动端（LAN / Gate）、纯 Web 浏览器、PC 控远端 Peer 统一启用内嵌目录浏览器。
  2. 第一版保持纯只读浏览与选取，不增新建文件夹写接口。
  3. 新建项目名称为空时支持选目录自动预填目录名。
  4. 仅覆盖新建/编辑项目工作目录，不扩展设置页 Agent CLI 文件选择。
