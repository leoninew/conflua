# 验证：成员与 Codex 会话操作粒度和组合

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Draft。已完成修订 3 的接口与静态审视，未完成运行态验收。

## 意图对齐

- 已提供独立的共享 daemon session create/close、成员 create/bind/unbind/update/delete。
- CLI 只暴露原子操作；MCP、Web 和 skill 添加使用 `member_add`、移除使用 `member_remove`，同时保留原子工具。
- `member update` 不接受会话字段；换绑明确要求 unbind 后 bind；关闭保留历史，不实现永久删除、attach/reconnect 或强制关闭。

## 计划对齐

- T01 的服务端绑定唯一性、cwd 校验、跨频道 close 保护和 UUID 规则被 CLI/MCP/Web 复用。移除先通过现有 ORM 提交软删除，再调用原子 close，不跨 RPC 持有写事务。
- T02/T03/T04 均由主责在同一共享工作区直接实施，未创建新的 Codex 助手或分支。
- 旧组合频道路由、CLI `member add` 和 CLI `member create --model/--cwd` 已删除；迁移路径写入 skill 和帮助文档。

## 子任务与集成

| ID | 当前交付 | 结果 |
| --- | --- | --- |
| T01 | 原子能力及统一添加/移除服务 | 添加共用一条 POST 路由；移除组合返回成员 metadata 及 close 回执 |
| T02 | Python client、Click 命令和帮助 | 原子写操作保持不变，补充只读模型目录 |
| T03 | MCP 工具和协作 Skill | member_add/member_remove 与 Web 共用组合契约；原子工具保留，partial/unknown 有恢复说明 |
| T04 | Web API、RoomPage 和现有对话框 | 添加和移除各只提交一个请求；移除 partial 同步已删除成员并保留会话恢复入口 |

## 操作粒度审视

| 操作 | CLI 原子能力 | Web / Skill / MCP 组合 |
| --- | --- | --- |
| 新会话添加成员 | session create → member create → member bind | member_add，session={kind: new, model} |
| 已有会话添加成员 | member create → member bind | 同一个 member_add，session={kind: existing, id} |
| 修改名称 | member update | 仅更新名称；不附带会话参数 |
| 更换绑定 | member unbind → member bind | Skill/MCP 可显式组合；Web 不提供解绑或替换交互 |
| 删除并保留会话 | member delete | member_remove(close_session=false) |
| 删除并关闭会话 | member delete → session close | member_remove 默认组合；MCP/Skill/Web 共用，仍受跨频道绑定保护 |

## 实际差异

- `POST /api/session` 只创建共享 daemon 会话；`POST /api/session/{id}/close` 只关闭无活动绑定的会话。
- `GET /api/session/{id}/bindings` 列出跨频道活动绑定，包括归档频道；这是预览，close 仍会重新检查。
- `POST .../member` 只创建未绑定成员；`POST .../member/add` 统一接收新会话模型或已有会话 ID；`POST .../member/{id}/bind` 和 `/unbind` 继续是原子操作。
- `DELETE .../member/{id}` 仍是 CLI 原子软删除，不关闭会话；`POST .../member/{id}/remove` 为上层组合，默认关闭原绑定会话，false 保留。可选 `expectedSessionId` 在删除事务内校验绑定，冲突时不删除成员、不关闭会话。
- Web 添加成员只提交一个组合请求；收件人过滤继续排除无 session 的 agent，避免原子创建未绑定成员后误生成 Codex 投递。
- 模型目录共用既有 `/api/session/models`，CLI 为 `codex session models`、MCP 为 `session_models`。
- 新会话已创建但保存成员失败时返回 `member_add_failed`、`outcome: partial` 和已知 `sessionId`；Web 保留表单，重试按已有会话提交。没有自动重试、关闭或跨系统事务。
- 移除关闭失败时沿用原 close 错误码及 HTTP 409/503，`outcome: partial` 携带 `member`、原 `sessionId` 和 `sessionClose.status`（rejected/unknown）。Web 同步 `member.metadata`，MCP 以错误回执保留这些字段；只恢复 close，不重复 remove。

## 检查结果

- 通过：`uv run --locked mypy src tests`。
- 通过：`uv run --locked ruff check .`。
- 通过：`uv run --locked ruff format --check .`。
- 通过：`cd web; corepack pnpm run typecheck`。
- 通过：`cd web; corepack pnpm run lint`。
- 通过：`cd web; corepack pnpm run format`。
- 通过：经 `cygwin.bat D:/SourceCodes/mywork/conflua -c "make check"` 执行上述六项检查；最终 Mypy 扫描 233 个源文件通过。
- 通过：OpenAPI 装配，MCP `member_remove` 的 required、默认关闭参数及注解，`member --help`、`codex session --help` 和 `git diff --check`。未运行参数拒绝或行为测试。
- 中途全量 Mypy 曾遇到工作区并行 ORM 路径重构产生的错误；本轮未修改该范围，最终 Cygwin `make check` 已全部通过。

## 未运行与风险

- 按用户明确约束，未运行单元测试或集成测试，未启动开发服务器，未操作现有 Codex 会话或开发数据库。
- 未做真实 daemon close 并发演练；T01 已有 archive 历史和 loaded 列表双重确认实现，运行态行为仍需后续受控临时会话验收。
- 统一 HTTP 请求仍不构成 daemon 与 SQLite 的跨系统事务；添加部分成功返回已创建会话 ID，移除部分成功返回已删除成员和原 session ID，完整请求响应丢失仍属于未知结果。
- 历史错误日志中的 agent 必须绑定会话 CHECK 不在当前 SQL-first 基线中；本轮未核实运行库的物理约束，不能把基线可空字段视为开发库已完成升级的证据。

## 结论

修订 3 的 CLI 原子边界、统一添加/移除入口、partial 回执、MCP/Skill/Web 一致性及静态检查通过。真实 daemon、浏览器和运行库约束尚未实测，A01–A04 和 A09 的运行态验收未完成，不能据此确认已在指定频道创建、绑定、移除或关闭会话。
