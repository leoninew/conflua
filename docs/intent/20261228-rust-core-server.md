# Intent / 意图：rust-core-server

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase I — 分界线之前（Stage 2：100% 业务复刻 — 核心协作服务、双库持久化与工作区文件服务）**。前置依赖：[20261228-rust-backend-foundation-poc.md](20261228-rust-backend-foundation-poc.md)。
- **背景**：核心服务端承载房间、频道、成员、消息、任务 DAG、偏好、UI 排序、图片存储、只读文件工作台（`workspace_files`）、消息高级筛选、桌面本地接口（`/local/desktop/*`）及双数据库持久化（SQLite + PostgreSQL）。
- **目标**：在 `conflua-domain`、`conflua-storage`、`conflua-http` 与无头 `conflua-server` 中 100% 对等复刻现有 Python 核心服务端能力，使现有 Web 前端与移动端直连 Rust 服务端即可完成全部核心协作操作（Agent 运行时与远程访问在此阶段按端口 trait 留出对等接缝）。

## Scope / 范围

- **纳入本轮范围**：
  1. **配置、日志与路径语义**：100% 复刻 `profile=debug|release` + 冻结态 `profile=app`（`~/.conflua/.env`）、`config/conflua.yaml` + `.env.<profile>` + 环境变量覆盖优先级、`CONFLUA_*` 脱敏结构化日志；
  2. **SQLite + PostgreSQL 双库持久化与迁移**：复刻 `domain/` 全部规则与 `infrastructure/persistence/` 全部仓储（含 TSID、乐观锁 revision、PostgreSQL schema-per-tenant 与 keepalive/断线重连），100% 直开存量 `conflua.db` 与 PostgreSQL 库；
  3. **核心 HTTP REST / SSE 与静态托管**：100% 复刻 `interfaces/http/` 下全部核心路由（含房间、频道、成员/分组、消息发布与高级搜索筛选、Markdown 第三方 HTTPS 图片策略、任务 DAG、偏好、UI 排序、本地图片上传与 `image` crate 校验、SSE 实时推送及 `web/dist` 静态托管）；
  4. **只读文件工作台（`workspace_files`）与 Git 查询**：完整复刻 `application/workspace_files/` 与 `infrastructure/workspace_files/`（路径安全边界、目录/文件只读、Git worktree 发现、状态与 diff）；
  5. **桌面宿主协议（Phase I 兼容态）**：完整复刻 D02 `desktop-host --shell tauri` 进程契约、`/local/desktop/*` 21 条路由及四重安全守卫（loopback + Origin + token + host）、窗口几何/托盘/应用内更新（含 Windows ZIP 原子替换与 macOS `.app` 原地替换）。
- **明确不纳入范围**：
  - 多网卡 LAN、Gate 隧道与 6 位码配对（Stage 3）；
  - 四大 Agent 运行时、投递队列与终端活动流（Stage 4）；
  - 拆除 D02 sidecar 边界、将后端并入 Tauri 单进程或修改 HTTP API / 数据库 Schema（均严格位于 M1 分界线之后的 Phase II）。

## Acceptance criteria / 验收标准

- **A01（旧库直开与双库一致性）**：对存量真实 `conflua.db` 与 PostgreSQL 测试库零迁移破坏直开读写；SQLite WAL 并发写入与 PostgreSQL 租户 Schema + keepalive 测试全绿。
- **A02（核心 HTTP/SSE 与前端联调通过）**：现有 `web/` 生产构建直连 Rust 核心服务端，房间/频道/成员/消息/高级检索/任务/图片/`workspace_files`/偏好全流程与 Python 版黑盒契约 100% 一致，错误码、HTTP 状态码与 `request_id` 零漂移。
- **A03（桌面 D02 与 `/local/desktop/*` 契约通过）**：现有 Tauri 2 外壳不改一行代码即可挂接 Rust 核心服务启动，单实例、退出确认、托盘状态、路径选择与更新检查接口全部通过黑盒验收。
- **A04（路径与安全红线）**：`workspace_files` 越界/符号链接逃逸拦截、`/local/desktop/*` 四重守卫、以及配置/日志零凭据泄露均通过针对性安全单测。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 4 条子任务：`T01` 配置/日志/双库持久化与迁移、`T02` 核心领域与 HTTP/SSE 路由（含消息检索与图片）、`T03` `workspace_files` 只读文件工作台与桌面宿主 D02 / 更新器、`T04` 核心服务端黑盒契约与前端联调验收。

## Questions and decisions / 未决问题与决定

- **D01（严格 100% 复刻红线）**：本阶段完全保持现有 REST URL、JSON 字段名（camelCase/snake_case 细节）、错误码与数据库表结构不变，不做任何“顺手重构”。
- **Q01（`desktop-host` 托盘图标绘制）**：确认使用 `desktop/Cargo.lock` 已引入的 `image` + `png` crate 复刻 `tray.py` 动态角标渲染，保证视觉与旧版一致。

## Risks and review / 风险与审查记录

- **风险**：消息高级检索与 `workspace_files` 的 Git/路径边界在 Windows（反斜杠、盘符、大小写不敏感、符号链接）与 macOS 上差异明显，必须在双平台跑齐路径策略与 Git 测试。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
