# Intent / 意图：ctxmenu-settings-cards-and-lightbox

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段三 / Flow 3.1**（前置依赖：Flow 1.1、1.2、1.4、2.1）。
- **痛点与目标**：
  - 完成阶段一、二的核心工作区右键覆盖后，仍存在 3 处体验边角可低成本收口：
    1. 设置页实体卡片（已连接设备、公网网关、已授权设备）目前仅靠卡片右侧 `...` 操作；
    2. 图片灯箱（`ImageLightbox`）右键图片仍会弹出浏览器原生菜单；
    3. 只读工作区 Monaco 源码/Diff 编辑器虽保留内置右键，但缺少与 Conflua 协作直连的快捷动作（复制 `path:line`、引用当前行到聊天框、在外部 IDE 打开当前行）。
  - 本任务完成上述 3 处打磨，达成 PC 端全界面右键体验零死角。

## Scope / 范围

- **纳入本轮范围**：
  1. **设置页实体卡片右键**（`SettingsDeviceGroupCard.vue`、`RemoteGatewaysCard.vue`、`RemoteAuthGrantCard.vue`）：
     - 复用各卡片既有 `...` 菜单动作（设备：刷新/复制地址/重命名/移除；网关：刷新/重命名/删除且启用中禁用；已授权设备：仅活跃卡片支持撤销，已撤销只读卡片不弹写菜单）。
  2. **图片灯箱右键**（`ImageLightbox.vue`）：
     - 右键预览图片提供：下载图片（桌面/浏览器可用时）、1:1 实际尺寸 / 适应窗口切换、在新窗口打开原图（仅合法同源/允许外链时），并遵守与顶栏按钮一致的禁用与安全边界。
  3. **Monaco 只读编辑器 & Diff 编辑器协作动作注入**（`WorkspaceMonacoEditor.vue`、`WorkspaceDiffView.vue`、`WorkspaceEditorStage.vue`）：
     - 保留 Monaco 内置右键菜单，通过 `editor.addAction` 注册 3 个克制的 Conflua 上下文分组动作（`contextMenuGroupId: "navigation"` / 自定义协作组）：
       - 「复制路径与行号」（单行输出 `path:line`，多行选区输出 `path#Lstart-Lend`）；
       - 「引用位置到聊天框」（活跃非归档频道可用，复用 Flow 1.4 的聊天框插入闭环）；
       - 「在外部 IDE 中打开当前行」（仅本机桌面态且文件存在时注册/启用，精确传入当前光标 `line` 与 `column` 调用 `openWorkspaceInEditor`）。
  4. **i18n 与单元测试**：补齐中英双语新文案与设置卡片、图片灯箱、Monaco `addAction` 格式化与回调单测。
- **明确不纳入范围**：
  - 不改动 Tauri 系统托盘右键菜单（`desktop/src/tray.rs` 当前「打开 / 退出」已足够精简）；
  - 不向 Monaco 引入任何写/格式化/保存类动作。

## Acceptance criteria / 验收标准

- **A01（设置卡片右键一致）**：设备、网关、已授权设备卡片右键动作与各自 `...` 菜单 100% 一致，启用中网关不可删、已撤销授权不弹撤销项。
- **A02（图片灯箱右键完整）**：灯箱内右键图片可执行下载、缩放预设切换与查看原图，不再弹出浏览器默认菜单。
- **A03（Monaco 协作动作精准）**：在 Monaco 源码/Diff 中右键可精准复制 `path:line`（或选区 `#Lstart-Lend`）、一键引用到聊天框、本机桌面态直达外部 IDE 当前光标行号；切至远程主机或浏览器时自动隐藏外部 IDE 项。
- **A04（门禁全绿与独立可提交）**：`web` `typecheck`、`lint`、`format`、`test` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦设置页 3 张卡片、`ImageLightbox` 与 Monaco 编辑器动作注入，独立可验收、可提交。

## Questions and decisions / 未决问题与决定

- **D01（Monaco 注入而非替换）**：坚持通过官方 `editor.addAction` 扩展 Monaco 内置右键，完整保留「复制」「查找」「命令面板」等编辑器原生体验。

## Risks and review / 风险与审查记录

- **风险**：Monaco 编辑器切换语言/主题或复用实例时须妥善释放 `IDisposable` 防止重复注册相同 action ID——须在 `onBeforeUnmount` 或更新前正确 `dispose()` 并以单测覆盖。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
