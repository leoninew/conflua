# Intent / 意图：agent-install-assistant

最后修改时间: 2026-12-17 08:55:00

## Review status / 审查状态

Accepted（依据 2026-12-17 Conflua 频道 `0SJ620RDC01VH` 消息 `seq: 1` 原始需求、`seq: 2` 产品方案与 4 项推荐决策、以及 `seq: 3` 用户确认「均使用推荐决策 $conflua:specflow 记录和拆分任务」）

## Background and goals / 背景与目标

- **场景与痛点**：
  - Conflua 当前在「设置 → 智能体（Agents）」集中管理 **Codex**（`codex`）、**Antigravity**（`agy`）、**Grok Build**（`grok`）与 **Claude Code**（`claude`）四个智能体运行时的 CLI 路径、权限策略、`HTTPS_PROXY` 和模型白名单。
  - 实际首次使用时，用户本机往往根本未安装 Node.js / npm，也未安装上述智能体 CLI；当前设置页仅提供「CLI 路径」输入框，未展示是否已安装、未提供安装指引，更不支持在应用内协助安装，导致未安装智能体只会在可用模型区域反复报加载失败错误，上手门槛极高。
- **前期核实结论**：
  - 截至 2026-12-17 实测核验，上述 4 个智能体在 Windows（PowerShell）与 macOS / Linux（Shell）均已提供**官方独立原生安装脚本**，无需预先安装 Node.js 或 npm：
    - Codex：`https://chatgpt.com/codex/install.ps1` / `https://chatgpt.com/codex/install.sh`（支持 `CODEX_NON_INTERACTIVE=1` 非交互模式）
    - Antigravity (`agy`)：`https://antigravity.google/cli/install.ps1` / `https://antigravity.google/cli/install.sh`
    - Grok Build (`grok`)：`https://x.ai/cli/unified/install.ps1` / `https://x.ai/cli/unified/install.sh`
    - Claude Code (`claude`)：`https://claude.ai/install.ps1` / `https://claude.ai/install.sh`（Windows 运行时需 Git Bash，可附前置检测与指引）
- **目标**：
  - 在「设置 → 智能体」中为每个智能体提供**状态检测 + 按系统展示官方安装方法 + 经用户明确授权的一键安装/更新 + 装后登录衔接**的完整自助闭环，让没有 Node.js / npm 环境的普通用户也能在 Conflua 内安全、透明地完成智能体准备并尽快投入协作。

## Scope / 范围

- **范围内**：
  - **后端探测与安装引擎**：
    - 4 个智能体的官方安装目录与命令规格（按 Windows / macOS / Linux 区分推荐原生安装命令与备选方式、登录与校验命令、官方文档链接）。
    - 本机可执行文件探测（结合用户配置的 `path`、刷新后的 PATH 与官方默认安装目录回退）、版本号获取及平台前置检查（如 Windows 下 Claude Code 的 Git Bash 检测）。
    - 统一 Codex / Antigravity / Grok Build / Claude Code 运行时与插件同步的可执行文件回退定位，使一键安装到官方默认目录后无需重启 Conflua 桌面端即可被识别并启动。
    - 受控白名单一键安装/重装后台作业管理：显式确认触发、自动沿用该智能体已保存的 `HTTPS_PROXY`（含 Windows PowerShell 代理兼容处理）、有界实时输出日志、防并发重入、进程树取消、安装完成后自动重探测并在冻结态桌面端触发该宿主 Conflua 插件同步。
    - 本机桌面端快捷拉起系统终端运行对应智能体登录命令（同样采用后端白名单映射并透传代理）。
  - **后端 HTTP 接口与安全守卫**：
    - `/api/preferences/agents/...` 探测、安装、日志轮询、取消与打开登录终端端点。
    - 严格本机回环 + 同源 `Origin` 守卫，彻底禁止局域网或公网远端设备触发宿主机安装或拉起终端；严格禁止前端传入任意命令或 URL。
  - **前端「设置 → 智能体」体验**：
    - 每张智能体卡片展示检测状态、解析路径、版本号与「重新检测」入口；自定义路径无效但默认位置存在时提供一键应用检测路径。
    - 按宿主机系统展示推荐官方原生安装命令（可一键复制与打开官方文档）及折叠的备选安装方式（`npm` / `brew` / `winget`）；未安装态默认展开，已安装态默认折叠并支持「重新安装 / 更新」。
    - 一键安装 / 重新安装前的明确授权确认弹窗（展示完整命令、官方来源、默认目录与代理使用情况；输入框存在未保存代理修改时引导先保存再装）。
    - 安装期间卡片内展示进度、可折叠实时日志、复制日志与「取消」按钮；成功后自动刷新检测状态与模型列表，并展示「安装后登录」步骤与桌面端「打开终端登录」按钮。
    - 当智能体明确处于未安装或路径无效状态时，跳过自动拉取模型请求并给出引导提示，避免无意义 503 刷错。
    - 远端/手机端访问时隐藏或禁用写操作并明确提示仅本机可用，但仍可查阅与复制安装指引。
    - 同步更新中英文 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）与帮助文档（`help/content/getting-started/agents.md`、`help/content/en/getting-started/agents.md`）。
- **范围外（Non-goals）**：
  - 不内置 Node.js / npm、Homebrew、WinGet 或 Git for Windows 的自动静默安装（4 个智能体均有免 Node 原生安装器；缺失 Git Bash 等系统依赖时仅检测并给官方文档引导）。
  - 不在 Conflua 内代管或窃取各智能体账号凭据，不在页面内嵌交互式 OAuth 表单（认证通过官方 CLI 登录流完成）。
  - 不支持通过远程主机代理（LAN / Gate / 手机端）在远端电脑上触发安装或打开终端。
  - 不修改数据库表结构，不新增 CLI / MCP 命令，不改动 Go Gate 或 Android 原生壳代码。

## Acceptance criteria / 验收标准

- **A01（状态检测与路径自愈）**：打开「设置 → 智能体」时，4 个智能体卡片均能展示当前检测状态（`installed` / `missing` / `invalid_path`）、实际解析路径、版本号（可获取时）及「重新检测」按钮；安装到官方默认目录后，即使配置为裸命令名（如 `codex`、`agy`、`grok`、`claude`），无需重启桌面端即可被探测与运行时启动逻辑定位；当自定义路径无效但官方默认位置已存在时，提供一键采用检测路径的能力。
- **A02（按系统展示安装方法与折叠策略）**：根据宿主机平台（Windows / macOS / Linux）展示对应官方免 Node 原生安装命令、一键复制与官方文档外链，并在次级折叠区提供备选方式（`npm` / `brew` / `winget` 等）及登录校验命令；未安装智能体默认展开指引，已安装智能体默认折叠指引且保留展开查看与「重新安装 / 更新」入口。
- **A03（显式授权确认与安全边界）**：点击「一键安装」或「重新安装 / 更新」必须先弹出确认对话框，清楚展示即将执行的官方命令、官方域名、默认安装目录和当前是否沿用已保存的 `HTTPS_PROXY`；仅在用户明确确认后发起 `POST`（携带 `confirmed: true`）；后端仅从静态白名单构造安装命令（拒绝任意命令注入），且对远端接入（`conflua_remote`）、非回环来源或非回环 `Origin` 的安装/取消/打开登录终端请求一律返回 `403`。
- **A04（一键安装过程可控、代理透传与装后闭环）**：安装期间前端增量轮询展示进度与有界实时日志（支持折叠与复制），支持中途取消并终止子进程树；同一智能体防重入并发（返回 `409`）；已配置 `HTTPS_PROXY` 时自动透传给安装进程（含 Windows PowerShell 5.1 代理兼容）；安装成功后自动重探测状态、刷新模型列表，在冻结态桌面端异步触发该宿主 Conflua 插件同步，并引导用户完成登录。
- **A05（登录衔接与模型区收敛）**：安装指南与装后成功态均清晰展示登录命令（可复制），本机支持时提供「打开终端登录」快捷动作（拉起系统终端执行白名单登录命令并透传代理，终端不可用时给出清晰回退提示）；当智能体明确未安装或路径无效时，模型区域不再发起无意义的模型列表拉取，改为展示安装/路径引导提示。
- **A06（质量门禁、双语与文档验收）**：中英文 i18n 与中英文帮助文档同步完整；后端 `mypy`、`ruff check`、`ruff format --check`、`pytest tests/unit` 与前端 `typecheck`、`lint`、`format`、`test`、`build` 及 `git diff --check` 全绿，且不污染用户真实本机配置目录或执行真实外部安装脚本。

## Workload and decomposition / 工作量与拆分

- 本次变更横跨后端核心引擎（探测/安装器/统一路径解析/插件同步触发）、后端 HTTP 安全路由与装配、前端设置页 UI/Store/i18n 及帮助文档，天然可拆为 **3 个高内聚实现子任务 + 1 个主责集成验证任务**：
  - `T01`（后端智能体探测、安装引擎与路径回退统一）：无前置，专注 `application/`、`infrastructure/` 与 `bootstrap/plugin_sync.py`。
  - `T03`（前端设置页智能体检测、安装引导与一键安装交互）：无前置，按总计划锁定的 HTTP 契约与 `T01` 完全并行开发，专注 `web/`。
  - `T02`（后端 HTTP 接口、本机安全守卫与装配接入）：依赖 `T01`，专注 `interfaces/http/` 与 `bootstrap/{dependencies,http,desktop}.py`。
  - `T04`（主责集成审查、帮助文档同步与整体验证）：依赖 `T01`、`T02`、`T03`，由主责审查 diff、更新 `help/` 文档并完成全量验证落盘。
- 拆分后 `T01` 与 `T03` 写入文件零重叠，可立即并行推进；`T02` 在 `T01` 验收后顺畅接入，评审与回归风险可控。

## Questions and decisions / 未决问题与决定

- **D01（Node.js / npm 策略）**：实测确认 Codex、Antigravity、Grok Build、Claude Code 四端均已提供官方独立原生安装脚本（无需 Node.js / npm）。决定自动安装统一采用各家官方原生安装器，不内置 Node.js / npm 自动安装；页面「其他安装方式」保留 `npm` 等备选命令供手动参考。（频道 `0SJ620RDC01VH` `seq: 2` / `seq: 3` 确认）
- **D02（安装后登录衔接）**：采用方案 A——展示对应官方登录与核对命令（支持复制），同时在本机桌面/本地服务支持时提供「打开终端登录」快捷按钮，登录后刷新即可拉取模型和创建会话。（频道 `0SJ620RDC01VH` `seq: 2` / `seq: 3` 确认）
- **D03（代理透传）**：若对应智能体已保存 `HTTPS_PROXY`，一键安装与打开登录终端自动继承该代理，并在授权确认弹窗中明确展示；若卡片内代理输入框存在未保存改动，提醒先保存或随确认流保存后再安装。（频道 `0SJ620RDC01VH` `seq: 2` / `seq: 3` 确认）
- **D04（已安装态重装/更新）**：已检测到智能体时默认折叠安装指南，同时提供展开入口与「重新安装 / 更新」按钮，复用同一显式确认与日志观测流程。（频道 `0SJ620RDC01VH` `seq: 2` / `seq: 3` 确认）

## Risks and review / 风险与审查记录

- **风险 1（外部官方安装脚本变动或网络波动）**：各厂商安装脚本 URL 与下载镜像可能随版本演进或受地域网络影响；缓解：白名单配置集中在独立 `catalog.py` 易于维护，提供完整官方文档链接、代理透传与原始日志输出便于排查。
- **风险 2（Windows PowerShell 5.1 代理不生效）**：Windows 自带 PowerShell 5.1 的 `Invoke-RestMethod` 默认不读取 `HTTPS_PROXY` 环境变量；缓解：安装执行器在配置代理时优先使用 `pwsh` 或在 PowerShell 进程内显式设置 `[Net.WebRequest]::DefaultWebProxy` 并借助 `curl.exe` 下载脚本。
- **风险 3（跨站 / 远端误触发本机安装）**：执行外部安装脚本属于敏感本机操作；缓解：所有执行类接口强制校验 `not conflua_remote` + 回环客户端 IP + 回环 `Origin` + `confirmed: true` + 静态命令白名单，并在单测重点覆盖。
- **风险 4（桌面进程旧 PATH 缓存导致装完找不到命令）**：安装脚本写入用户环境变量后当前 Conflua 进程 `os.environ["PATH"]` 不会自动刷新；缓解：统一探测与运行时回退解析直接扫描各官方已知默认安装目录并按需刷新用户级 PATH。
- **用户确认与授权来源**：Conflua 频道 `0SJ620RDC01VH` `seq: 1`（需求提出）、`seq: 2`（产品方案与 4 项推荐决策）、`seq: 3`（用户明确回复「均使用推荐决策 $conflua:specflow 记录和拆分任务」）。本阶段已授权完成 Intent、Plan 与子任务拆分记录；进入实施与拉起执行成员前仍需用户审阅总计划并授权。
