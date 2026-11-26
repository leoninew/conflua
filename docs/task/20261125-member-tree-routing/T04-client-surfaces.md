# Task / 子任务 T04：CLI、MCP 与 skill 接入分组树

最后修改时间: 2026-11-25 23:29:00

## 审查状态

Accepted。修订 2 的方案已接受；执行进度见权威总计划。

## 父任务与交接

- [意图](../../intent/20261125-member-tree-routing.md) · [权威总计划](../../plan/20261125-member-tree-routing.md) · T04 · 方案修订：2。
- 使用 T03 accepted 的 HTTP 契约及错误示例。授权与分配以总计划为准；执行者将接收、进展和交付记录写在本文。

## 目标与范围

交付非 Web 操作面，覆盖 A06。写入范围是 Python HTTP client、CLI、MCP、`plugins/conflua/skills/conflua/SKILL.md` 和对应测试；不修改后端、Web、持久化或会话生命周期。成员操作参数基于实际已接受的成员/会话契约。

## 实施与验收

1. 在 CLI 和 MCP 提供频道树读取、独立组创建/改名/移动/删除。树显示区分组和成员；所有目标显式指定，不能按最近成员、当前目录或旧 topic 推断。
2. 创建/编辑成员支持归组、换组和取消归组；组移动支持移至顶层。命令参数和 MCP schema 可明确区分缺省与显式清空；编辑归属不要求新建/替换会话。
3. 消息发布分别接收 `mentioned_member_ids`、`mentioned_group_ids`，客户端校验允许仅组，不能把它转换为成员列表。将返回的目标选择与实际 `recipient_ids` 分开；兼容旧消息组选择为空。
4. skill 说明组涵盖整个子树、成员仅直达、冲突与无接收人的处理；结果未知时按 `publicationId` 查询，不能因当前树变化而换目标重发。权限及身份沿用现有绑定方式。

## 检查与交付

记录 CLI `--help`、请求体、MCP tool schema/注册、skill 示例及错误回传检查。至少验证仅组、混选、保持与清空，以及发布结果未知时旧查询仍可用。交付列明 T03 版本、命令/工具参数、实际 diff、证据与未运行项；共享客户端契约缺口回报主责，不默认兼容猜测。

## 接收与进展

补记：主责按用户「自行推进」在 T03 的隔离工作区补齐 T04，编号 `T04-20261125-self-client`；未派发助手。

## 交付与审查

代码交付位于 `D:/SourceCodes/mywork/conflua-member-tree-t01`（`6b96615` 加包含 T03 的未提交差异）。实现 `member tree`、`member group create/update/delete`、归属保持/设置/清空和显式 `--group` / `--mention`；Python client、MCP 工具清单、协作 skill 和 Agent 指南采用同一契约。组选择由服务端展开，发布结果未知仍使用原编号查询。

Ruff、格式、mypy 和 `git diff --check` 通过。此前运行的既有 CLI/MCP 检查中 46 项通过，1 项因 MCP 工具固定清单未包含新工具而失败；已同步断言并静态核对注册和清单，按用户检查边界未重跑。未新增或运行后续集成、并发、UI、接口测试，未合入或部署。交付保留 `submitted`，不把未重跑项记作通过。

### 2026-11-26 主工作区接口补齐

主工作区 `D:/SourceCodes/mywork/conflua` 已补齐迁回时遗漏的 Python client 分组方法、成员归属参数和 `mentioned_group_ids`，恢复成员树及分组 CRUD 的 MCP 注册。组目标仍原样提交，由现有服务端展开；更新归属使用 `clear_group` / `move_to_root` 区分保持与清空，不改变会话绑定。补入 HTTP 路由缺失的组 DTO 导入，并恢复内联图片和 skill 模型的正确导出名，以解除导入和类型检查阻塞。没有改动分组业务、数据库或 Web。

同时复用 CLI 的本机共享 daemon 查询实现，新增只读 `codex_session_list`、`codex_session_get`、`codex_queue_list`；与服务端 `session_get` 和 Conflua `queue_list` 分别命名。当前 MCP 注册 54 个工具，仓库 skill 与用户帮助均覆盖完整目录，包含组合操作、分组、模型与运行控制、本机查询的参数和作用域。用户级插件缓存未直接修改，安装刷新后须重新开启会话加载。

本轮检查：`uv run --locked mypy src tests`（255 个源文件）、`ruff check .`、`ruff format --check .`（500 个文件）、MCP 只读工具目录/schema 生成、skill frontmatter 校验、VitePress 构建和 `git diff --check` 通过。仅同步既有工具清单断言，没有新增或运行单元/集成测试，也未执行真实 daemon、数据库迁移或消息写入。不以此记录替代运行态验收。
