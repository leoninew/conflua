# Task / 子任务 T01：storage-repo-decomposition

最后修改时间: 2027-01-01 04:00:00

## Review status / 审查状态

Accepted

## Parent plan / 所属总计划

- 总计划：[20270101-rust-core-architecture-debt-cleanup.md](../../plan/20270101-rust-core-architecture-debt-cleanup.md)（`Accepted`）
- 直接前置依赖：无
- 验收标准映射：`A01`、`D01`、`D02`

## Goal and file boundaries / 目标与文件边界

对 `crates/conflua-storage/src/repo/` 下 3 处巨型仓储源码执行**严格零行为变更**的纯结构拆解，使每个生产子文件控制在 `≤ 1,200` 行以内，内联单测统一迁移至同目录 `tests.rs`（或子目录内测试模块），对外公开与 `pub(crate)` 方法签名、SQL 语句、事务边界和错误返回 100% 保持不变。

- **允许修改范围**：仅限 `crates/conflua-storage/src/repo/**`（必要时可微调 `crates/conflua-storage/src/repo/mod.rs` 的模块声明，不破坏 `crates/conflua-storage/src/lib.rs` 及下游任何 `use` 路径）。
- **禁止修改**：SQL 语句语义、事务锁顺序、错误码/文案、数据库迁移文件或任何业务层代码。

## Baseline metrics and split blueprint / 基线行数与拆解方案

| 目标文件 | 基线总行数 | 基线生产 / 测试行数 | 推荐目录模块拆解方案（生产子文件均 ≤ 1,200 行） |
| --- | ---: | ---: | --- |
| `repo/messages.rs` | `7,843` | `6,198` / `1,645` | 拆为 `repo/messages/` 目录：`mod.rs`（模块声明与对外类型/方法再导出）、按职责拆分为如 `publish.rs`（发布/幂等重放/引用校验/写入）、`queries.rs`（消息列表/分页/搜索/读取投影）、`deliveries.rs`（投递状态流转/认领/回执/重试）、`queue.rs`（队列查询/清除/删除）、`context_inbox.rs`（上下文提供/外联收件箱/事件补取）、`helpers.rs`（公共行映射与 SQL 辅助），以及 `tests.rs`（内联 `#[cfg(test)]` 迁移） |
| `repo/rooms.rs` | `3,876` | `3,349` / `527` | 拆为 `repo/rooms/` 目录：`mod.rs`、`rooms.rs`（聊天室 CRUD 与快照）、`channels.rs`（频道 CRUD/归档/恢复/清理）、`members.rs`（成员与分组读取/基础写）、`events.rs`（房间/频道事件读写与辅助），以及 `tests.rs` |
| `repo/member_ops.rs` | `3,417` | `2,747` / `670` | 拆为 `repo/member_ops/` 目录：`mod.rs`、`lifecycle.rs`（成员加入/更新/迁频道/退出）、`sessions.rs`（会话绑定/解绑/关闭/恢复/快照）、`groups.rs`（分组增改移删与级联处理）、`helpers.rs`（公共行读取与约束校验辅助），以及 `tests.rs` |

> 具体子文件命名可根据各文件内 `impl Storage` / 独立函数的自然内聚边界微调，但须满足：**全部生产子文件 ≤ 1,200 行、单向无环、`repo/mod.rs` 对外导出签名 100% 等价、内联 `#[cfg(test)]` 全部迁离生产文件且 100% 保留执行**。

## Checks / 验证命令

```bash
cargo fmt --all --check
cargo clippy -p conflua-storage --all-targets -- -D warnings
cargo test -p conflua-storage --locked
cargo test --workspace --locked
```

## Implementation record / 实施记录

- **执行结果**：已完成 `crates/conflua-storage/src/repo/` 全部 3 处巨型仓储纯结构拆解，全部 20 个生产子文件均 `≤ 1,066` 行（严格满足 `≤ 1,200` 行目标），内联测试 100% 迁移至对应 `tests.rs`，公开与 `pub(crate)` 签名、SQL 语句及事务语义零变更。
- **拆解前后逐文件行数对比**：

| 原目标文件 | 拆解前行数 | 拆解后目录模块与逐文件行数 |
| --- | ---: | --- |
| `repo/messages.rs` | `7,843` | `repo/messages/`：`mod.rs` (183)、`filter.rs` (398)、`helpers.rs` (891)、`publish.rs` (479)、`queries.rs` (1,066)、`deliveries.rs` (976)、`queue.rs` (737)、`codex_confirm.rs` (839)、`context_inbox.rs` (740)、`tests.rs` (1,644) |
| `repo/rooms.rs` | `3,876` | `repo/rooms/`：`mod.rs` (253)、`crud.rs` (701)、`channels.rs` (610)、`members.rs` (659)、`events.rs` (330)、`lifecycle.rs` (854)、`tests.rs` (524) |
| `repo/member_ops.rs` | `3,417` | `repo/member_ops/`：`mod.rs` (70)、`helpers.rs` (273)、`lifecycle.rs` (738)、`sessions.rs` (755)、`presence.rs` (963)、`tests.rs` (672) |

- **实跑验证**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 均一次通过。
