# Task / 子任务 T02：http-and-runtimes-decomposition

最后修改时间: 2027-01-01 04:00:00

## Review status / 审查状态

Accepted

## Parent plan / 所属总计划

- 总计划：[20270101-rust-core-architecture-debt-cleanup.md](../../plan/20270101-rust-core-architecture-debt-cleanup.md)（`Accepted`）
- 直接前置依赖：`T01`
- 验收标准映射：`A01`、`D01`、`D02`

## Goal and file boundaries / 目标与文件边界

对 `crates/conflua-http/` 下 4 处与 `crates/conflua-runtimes/` 下 3 处巨型源码文件执行**严格零行为变更**的纯结构拆解，使全部生产子文件控制在 `≤ 1,200` 行以内，内联单测统一迁移至同目录 `tests.rs`（或子目录测试模块），保持路由路径、状态码、SSE/WebSocket 协议、智能体进程生命周期、并发锁顺序与公开签名 100% 对等。

- **允许修改范围**：
  - `crates/conflua-http/src/routes/members/**`
  - `crates/conflua-http/src/routes/rooms*`、`crates/conflua-http/src/routes/messages*`
  - `crates/conflua-http/src/runtime_adapter*`
  - `crates/conflua-runtimes/src/codex/adapter*`
  - `crates/conflua-runtimes/src/manager*`
  - `crates/conflua-runtimes/src/acp/adapter*`
  - （必要时微调同级 `mod.rs` / `lib.rs` 模块声明，保持外部 `use` 路径 100% 兼容）
- **禁止修改**：HTTP 路由签名、错误 JSON 结构、WebSocket 帧格式、运行时状态机逻辑或数据库交互逻辑。

## Baseline metrics and split blueprint / 基线行数与拆解方案

| 目标文件 | 基线总行数 | 基线生产 / 测试行数 | 推荐目录模块拆解方案（生产子文件均 ≤ 1,200 行） |
| --- | ---: | ---: | --- |
| `conflua-http/src/routes/members/mod.rs` | `5,985` | `2,938` / `3,047` | 留在 `routes/members/` 目录：精简 `mod.rs`（路由注册与公共 DTO/再导出），按子域拆出 `handlers.rs` / `groups.rs` / `lifecycle.rs` / `context.rs`（与既有 `sessions.rs` 并列），以及 `tests.rs` |
| `conflua-http/src/routes/rooms.rs` | `4,972` | `2,369` / `2,603` | 拆为 `routes/rooms/` 目录：`mod.rs`（路由组装与公开导出）、`rooms.rs`（房间 CRUD）、`channels.rs`（频道 CRUD/归档/worktree 预览与删除）、`events_ws.rs`（房间事件流/辅助），以及 `tests.rs` |
| `conflua-http/src/routes/messages.rs` | `3,222` | `460` / `2,762` | 拆为 `routes/messages/` 目录：`mod.rs`（460 行生产路由，已远小于 1,200 行）与 `tests.rs`（2,762 行单测独立剥离） |
| `conflua-http/src/runtime_adapter.rs` | `3,904` | `2,334` / `1,570` | 拆为 `runtime_adapter/` 目录：`mod.rs`（装配入口与公开导出）、`delivery.rs`（投递执行与观测）、`sessions.rs`（会话/技能/模型桥接）、`bootstrap.rs`（后台循环与停服协调），以及 `tests.rs` |
| `conflua-runtimes/src/codex/adapter.rs` | `4,409` | `3,048` / `1,361` | 拆为 `codex/adapter/` 目录（或同级子模块）：`mod.rs`、`daemon.rs`（共享 daemon/proxy 生命周期）、`session.rs`（会话查询/发送/中断/模型）、`queue_skills.rs`（队列与技能发现），以及 `tests.rs` |
| `conflua-runtimes/src/manager.rs` | `3,501` | `2,611` / `890` | 拆为 `manager/` 目录：`mod.rs`、`config.rs`（配置与 `resolve_cli_executable` 解析）、`lifecycle.rs`（托管运行时启停/恢复/中断/模型切换）、`capabilities.rs`（技能/MCP/模型目录汇总），以及 `tests.rs` |
| `conflua-runtimes/src/acp/adapter.rs` | `3,095` | `1,525` / `1,570` | 拆为 `acp/adapter/` 目录：`mod.rs`、`session.rs`（会话生命周期与消息轮次）、`process.rs`（进程管理/流处理/状态同步），以及 `tests.rs` |

> 具体子文件命名可按函数自然内聚性微调，但须严格满足：**7 处目标的生产子文件全部 ≤ 1,200 行、保留 `#[cfg(unix)]`/`#[cfg(windows)]` 条件编译语义、`mod.rs` 保留所有对外 `pub use` 导出、原有测试 100% 迁出并全绿**。

## Checks / 验证命令

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p conflua-http -p conflua-runtimes --locked
cargo test --workspace --locked
```

## Implementation record / 实施记录

- **执行结果**：已完成 `crates/conflua-http/`（4 处）与 `crates/conflua-runtimes/`（3 处）全部 7 处巨型源码纯结构拆解，全部 32 个生产子文件均 `≤ 1,009` 行（严格满足 `≤ 1,200` 行目标），全部内联 `#[cfg(test)]` 完整迁至同目录 `tests.rs`（含 19 处多行原始字符串脚本逐字节无损保留），`#[cfg(unix)]`/`#[cfg(windows)]` 条件编译路径与公开/内部签名零变更。
- **拆解前后逐文件行数对比**：

| 原目标文件 | 拆解前行数 | 拆解后目录模块与逐文件行数 |
| --- | ---: | --- |
| `conflua-http/src/routes/members/mod.rs` | `5,985` | `routes/members/`：`mod.rs` (225)、`helpers.rs` (649)、`groups.rs` (284)、`lifecycle.rs` (682)、`binding.rs` (886)、`context.rs` (299)、`tests.rs` (3,048)（保留同级既有 `sessions.rs`） |
| `conflua-http/src/routes/rooms.rs` | `4,972` | `routes/rooms/`：`mod.rs` (456)、`crud.rs` (217)、`channels.rs` (1,009)、`events_ws.rs` (744)、`tests.rs` (2,602) |
| `conflua-http/src/routes/messages.rs` | `3,222` | `routes/messages/`：`mod.rs` (152)、`query.rs` (456)、`publish.rs` (394)、`inbox_queue.rs` (497)、`tests.rs` (1,773) |
| `conflua-http/src/runtime_adapter.rs` | `3,904` | `runtime_adapter/`：`mod.rs` (30)、`port.rs` (764)、`delivery_images.rs` (211)、`delivery.rs` (976)、`bootstrap.rs` (402)、`tests.rs` (1,583) |
| `conflua-runtimes/src/codex/adapter.rs` | `4,409` | `codex/adapter/`：`mod.rs` (287)、`session.rs` (860)、`queue_skills.rs` (459)、`resume.rs` (850)、`trait_impl.rs` (653)、`tests.rs` (1,367) |
| `conflua-runtimes/src/manager.rs` | `3,501` | `manager/`：`mod.rs` (250)、`config.rs` (448)、`capabilities.rs` (621)、`lifecycle.rs` (726)、`skills.rs` (633)、`tests.rs` (889) |
| `conflua-runtimes/src/acp/adapter.rs` | `3,095` | `acp/adapter/`：`mod.rs` (184)、`worker.rs` (818)、`session.rs` (569)、`tests.rs` (1,575) |

- **实跑验证**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 全工作区全绿通过。
