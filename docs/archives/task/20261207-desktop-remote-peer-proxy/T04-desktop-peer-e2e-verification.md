# Task / 子任务 T04：desktop-peer-e2e-verification

最后修改时间: 2026-12-07 13:04:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-desktop-remote-peer-proxy.md`、`docs/plan/20261207-desktop-remote-peer-proxy.md`（T04，方案修订 `r1`）
- 交付与验收：独立审查阶段 3（T01/T02/T03）全量代码，执行前后端全量门禁，完成双进程 PC-A ↔ PC-B（LAN 模式与 Gate 模式）端到端闭环验收与安全边界核验，回填 `docs/verification/20261207-desktop-remote-peer-proxy.md`（对应 `A01`–`A05`）。
- 工作范围与直接依赖：
  - **直接前置**：`T01`、`T02`、`T03` 全部审查接受。
  - **可写范围**：`docs/verification/20261207-desktop-remote-peer-proxy.md` 与本任务文档。
  - **禁止修改**：`mobile/**`、`gate/**`、`.env.dev`。
- 技术方案与检查：
  1. 静态与自动化门禁：
     - 后端：`uv run ruff check`、`uv run ruff format --check`、`uv run mypy src tests`、`uv run pytest tests/unit tests/integration tests/thread`；
     - 前端：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`；
     - `git diff --check`。
  2. 双进程端到端复验（独立数据目录启动 PC-A 与 PC-B）：
     - **PC-A × LAN PC-B**：添加 LAN 目标、核对 6 位确认码、PC-B 审批、PC-A 切入后验证聊天/WS/图片上传读取/任务/只读终端，确认目录选择按钮已自动隐藏；
     - **PC-A × Gate PC-C**：经本地/真实 Gate 添加目标并完成零改动配对与全功能操控；
     - **隔离与安全红线**：验证主窗口 URL 始终为 `127.0.0.1`、本机与多台远端机草稿/未读点完全隔离、切到远端时本机待审批提醒仍能到达、从远端调用 PC-A `/local/remote-peers/*` 与 `/local/remote-proxy/*` 返回 `403`、目标机撤销 PC-A 授权后立即断流且可一键切回本机。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S3-T04-01`｜执行者：`测试（0SEZM448C01S0）`｜频道任务 `#14`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@0b95dc4`，前置依赖 T01、T02、T03
- 回报位置与渠道：更新本文件与 `docs/verification/20261207-desktop-remote-peer-proxy.md` 并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 12:42 测试接收频道 `#63` 分配，任务 `#14` 进入 `in_progress`。工作区 HEAD 为 `0b95dc4`。

## Progress and submission / 进展与交付

- 2026-12-07 13:04 完成 `C-S3-T04-01` 独立验收。基线 `develop@0b95dc4` 加 T01–T03 工作区交付，详细命令、拓扑及逐项结果见 `docs/verification/20261207-desktop-remote-peer-proxy.md`。
- 后端四项门禁通过（pytest 928 项），前端五项通过（Vitest 80 个文件、623 项），`git diff --check` 通过。`mobile/`、`gate/`、`.env.dev` 工作区无变更。
- 真实双进程经 WLAN 和本地 TLS Go Gate 分别配对同一台目标机。验证了单窗口房间/频道读写、图片原文与代理渲染、任务依赖、事件及只读终端，也核对了同 ID 草稿、未读、已读及面板隔离。已授权 LAN 客户端访问两条本机管理路径均返回 `403 local_only`。
- B 撤销 LAN 后，事件与终端 WS 分别在 2.8 / 16.6 ms 收到 `4401 grant_revoked`，Gate 原连接仍响应。Chrome 弹出重配对窗口，一键返回本机。目录选择、审批通知及退出确认以模拟桌面桥验证，终端绑定离线测试会话。
- A01–A05 测试通过。三项测试进程、五处监听和 Chrome profile 均已清理。测试交付限本文件及验证报告，提交由主责收口。
