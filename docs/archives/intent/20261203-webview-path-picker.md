# Intent / 意图：WebView 桌面端路径点选与编辑定位能力

最后修改时间: 2026-12-03 22:52:30

## Review status / 审查状态

Accepted。用户在频道 `0SDV56DAW02FP` 的消息 `seq:7` 授权派发并进入实施与协同验收。

## Background and goals / 背景与目标

- 当前 Conflua 在两类界面中需要用户输入文件系统路径：
  1. **添加 / 编辑项目（聊天室）工作目录**：`web/src/domains/room/RoomSetupDialog.vue` 中的 `workspacePath`（要求本机已存在的绝对目录路径）。
  2. **全局设置中的 Agent 可执行文件路径**：`web/src/domains/settings/AgentSettingsCard.vue` 中的 `agentPath`（覆盖 `codex`、`antigravity`、`grok`、`claude` 四个运行时，语义为可执行文件绝对路径或 `PATH` 中的命令名）。
- 目前上述 5 处输入框仅支持纯文本输入和粘贴，用户无法通过点选目录或可执行文件快速填入；在编辑已有路径时，也无法直接定位到当前所在目录进行重选。
- 经架构与能力分析（频道 `0SDV56DAW02FP` 消息 `seq:3`–`seq:5`），用户确认：**纯 Web 端保持现状**（不暴露服务端文件系统枚举接口，继续仅支持手输与粘贴），仅在 **WebView 桌面端（PyWebView）** 中补充原生路径点选与编辑自动定位展开能力。

## Scope / 范围

- **桌面端 WebView 桥接能力（Python）**：
  - 在 `src/conflua/bootstrap/desktop.py` 的窗口 `js_api` 桥接中增加原生目录选择（`FileDialog.FOLDER`）与可执行文件选择（`FileDialog.OPEN`）接口，保持既有桌面退出桥接方法不变。
  - 实现编辑时的初始目录自动解析：输入为已存在目录时直接定位；输入为文件路径时定位到其父目录；输入为命令名（如 `codex`、`agy`、`grok`、`claude`）时优先通过 `shutil.which` 解析所在目录；输入为编辑中尚不存在的路径时向上回溯到最近存在的父目录；均不存在或为空时回退到用户主目录。
- **前端桌面端能力接入（Vue）**：
  - 在 `web/src/services/` 新增桌面端路径选择桥接服务，探测 `window.pywebview?.api` 的路径选择方法（含 `pywebviewready` 事件监听）。
  - 在 `RoomSetupDialog.vue`（项目工作目录）与 `AgentSettingsCard.vue`（4 个 Agent 路径）保留现有 `AppInput` 的输入、粘贴、清空与校验逻辑，仅在 WebView 桌面桥接可用时在输入框右侧显示「浏览」按钮：
    - 项目工作目录触发目录选择，确认后更新 `workspacePath` 并清除对应校验错误。
    - Agent 路径触发文件选择，确认后更新 `agentPath` 并立即触发保存（复用 `commitPath` 流程）。
    - 用户取消选择时不覆盖原有输入；桥接异常时给出错误提示且不丢失当前输入。
- **不在本轮范围**：
  - 纯 Web 浏览器模式（`conflua.server` / Docker 部署）维持现状：不新增服务端文件系统列表 HTTP 接口，不自绘浏览器内嵌目录树弹窗，Web 端不展示「浏览」按钮。
  - 不修改房间/频道/偏好的后端业务校验与存储契约（`normalize_workspace_path`、`Preferences` 等保持不变）。
  - 创建/编辑频道（`ChannelCreateDialog.vue`、`ChannelEditDialog.vue`）不涉及路径填写，不在本轮改动。

## Acceptance criteria / 验收标准

- A01：在 WebView 桌面端打开「新建聊天室」或「编辑聊天室」弹窗时，工作目录输入框保留输入、粘贴和清空能力，并在右侧显示目录选择按钮；点击后调用系统原生目录选择器（`FileDialog.FOLDER`），确认选择后将绝对路径回填到输入框，取消则保持原值。
- A02：在 WebView 桌面端打开「设置」页各 Agent 卡片（`codex`、`antigravity`、`grok`、`claude`）时，CLI 路径输入框保留输入、粘贴（含命令名）和清空能力，并在右侧显示文件选择按钮；点击后调用系统原生文件选择器（`FileDialog.OPEN`），确认选择后回填路径并保存偏好，取消则保持原值。
- A03：编辑已有路径或正在修改路径时，点击浏览打开原生选择器能够自动定位到当前有效目录（目录直接定位；文件路径定位到父目录；命令名经 `which` 解析所在目录；半截/不存在路径向上回溯到最近存在的父目录；兜底回退用户主目录），系统文件对话框打开于对应位置并展开。
- A04：在纯 Web 浏览器环境（无 `window.pywebview.api` 路径选择方法）下，`RoomSetupDialog.vue` 与 `AgentSettingsCard.vue` 的界面和行为与现状完全一致，不显示「浏览」按钮，不产生报错或无效请求。
- A05：通过项目质量门禁与测试：`make check`（`mypy`、`ruff`、`vue-tsc`、`eslint`、`prettier`）及 `make test`（`pytest` 含桌面桥接与初始路径解析单测、`vitest` 含前端路径选择服务、组件/i18n 单测）。

## Workload and decomposition / 工作量与拆分

本变更天然按 Python 桌面端与 Vue 前端边界隔离，拆分为 3 个子任务：

- **T01（桌面端 WebView 路径选择桥接与初始目录解析）**：改造 `src/conflua/bootstrap/desktop.py` 的 `js_api` 桥接并补充 `tests/unit/bootstrap/test_desktop.py` 单测（对应 A01–A03、A05）。
- **T02（前端桌面路径选择服务、UI 接入与 i18n，前置依赖 T01 契约）**：在 `web/` 新增桌面路径桥接服务，接入 `RoomSetupDialog.vue` 与 `AgentSettingsCard.vue`，补充中英文文案与 `web/tests/` 单测（对应 A01–A04、A05）。
- **T03（全量门禁与桌面端实测验收，前置依赖 T01、T02）**：运行 `make check`、`make test`、前端构建及桌面端（PyWebView）人工/自动化核验并输出验证记录（对应 A01–A05）。

## Questions and decisions / 未决问题与决定

- **2026-12-03（用户 `seq:5` 确认）**：
  - 纯 Web 端维持现状，不增加服务端目录浏览接口或自绘目录树组件。
  - 仅实现 WebView 桌面端的原生目录/文件点选与自动定位能力。
- **已核对的已知平台边界**：
  - `pywebview==6.2.1` 的 `Window.create_file_dialog` 在 `FileDialog.OPEN` 模式下仅接受初始目录 `directory`，不接收初始文件名（`save_filename` 仅用于 `SAVE` 模式）。因此编辑 Agent 可执行文件路径时，系统文件对话框自动定位并展开到其所在目录，不预填或预高亮具体文件名；若用户需要边打字边实时展开内嵌目录树，则属于自绘组件方案，当前采用系统原生对话框方案。

## Risks and review / 风险与审查记录

- **线程与阻塞风险**：`js_api` 调用原生模态文件对话框期间，前端对应按钮/输入需进入短暂忙碌态防止重复弹窗；Python 侧需注意线程安全与异常捕获，避免异常或取消导致前端永久锁死。
- **Agent 路径 `@blur` 竞态**：`AgentSettingsCard.vue` 的输入框绑定了 `@blur="commitPath"`，用户点击输入框旁的「浏览」按钮时可能先触发 `blur`；前端需妥善处理焦点切换与选完后立即保存，避免误报或覆盖新选路径。
- **文档审查**：待用户在频道 `0SDV56DAW02FP` 确认本意图与总计划后，将状态更新为 `Accepted` 并进入实施派发。
