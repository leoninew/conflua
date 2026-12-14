# 验证记录｜Claude Code 四运行时集成

2026-12-02，Windows，`T04-20261202-qa-01`。测试结论为 **A05 通过，提交架构审查**。基线为 `fcdf580` 加已接受的 T02、T03 共享工作区差异，以及协作频道 `seq 20` 的成员活动来源修复。[T04 任务](../task/20261202-claude-code-integration/T04-integration.md)

## 自动化与替身证据

- 内存 SQLite 回归 `test_four_bound_runtimes_keep_distinct_routes_and_observations` 在同一频道保存 Codex、Antigravity、Grok、Claude 四个会话及成员绑定。单个和批量查询均返回各自运行时，单独刷新 Claude 为 `busy` 后，另外三条会话仍为 `available`。用例复用 `tests/integration/test_repository_sql.py` 的现有夹具和回滚边界。
- 另行运行一次进程内路由探针，真实 `RuntimeRouter` 冷启动后由批量查找解析四个不同会话 ID。每个替身适配器只收到自己的 ID，四个观察结果均返回对应会话，关闭路由后每个适配器各收到一次 `close()`。该探针为本次复验，仓内持续回归覆盖 SQLite 路由数据与既有 `test_router.py` 用例。
- `tests/unit/infrastructure/claude/` 的协议及运行时测试覆盖空会话、JSONL 发现、忙碌延后、写入结果不确定、模型探测、终端格式化，以及双向 stdio 管道背压。

## 全仓质量门禁

| 执行目录 | 实际命令 | 结果 |
| --- | --- | --- |
| 根目录 | `uv run --locked --no-sync ruff check .` | 通过 |
| 根目录 | `uv run --locked --no-sync ruff format --check .` | 686 个文件通过 |
| 根目录 | `uv run --locked --no-sync mypy src tests migrations` | 328 个源文件通过 |
| 根目录 | `uv run --locked --no-sync pytest tests/unit tests/integration -q` | 743 项通过，16.90 秒，含 6 项集成用例 |
| `web` | `corepack pnpm run typecheck`、`corepack pnpm run lint`、`corepack pnpm run format` | 三项通过，`format` 执行 `prettier --check .` |
| `web` | `corepack pnpm run test` | 52 个文件、387 项通过 |
| 根目录 | `git diff --check` | 通过 |

## Windows 真实客户端证据

使用本机 `Claude Code 2.1.334`，由 `build_app` 装配真实服务，独立偏好目录、SQLite、数据目录及工作目录。三个服务进程分别监听 `127.0.0.1` 的 `11767`（未登录）、`14522`（首轮）及 `6471`（重启）。已认证轮次使用临时 `CLAUDE_CONFIG_DIR` 与本机已有模型及认证配置。下表序号均来自临时频道 `0SDDZCJHR01K2`。

| 验收项 | 操作与观察 |
| --- | --- |
| 模型发现与恢复 | `GET /api/session/models?runtime=claude` 与 `conflua session models --runtime claude -o json` 的 `data` 逐项相等，含 10 个模型。`group/ds[1m]` 报告 `low/medium/high/xhigh/max`。临时空认证目录返回 HTTP 503、`session_model_unavailable`、`error="Service Unavailable"`、`recovery=check_claude_login`（`req_b788769afdaa4ef6af583b6115bb1b99`）。配置不存在的可执行文件，前三项相同，恢复码为 `check_claude_cli`（`req_7064c8cc2f4d488e9895f0ecc5c4311c`）。 |
| 空会话与文本 | 以 `group/ds` 新建成员 `0SDDZHMWC03DZ`，分配会话 `807f3258-3ad9-429f-93e2-f6e33dde246f`，首轮前对应 JSONL 文件数为 0。`full-access` 下定向消息 `seq 1` 要求记住口令，成员通过动态 `mcp__conflua__message_publish` 在 `seq 2` 回帖 `READY`，频道的 `senderId` 为绑定成员。 |
| 图片与能力目录 | 上传纯红色 96×96 PNG，`seq 3` 通过消息中的图片引用投递，JSONL 用户帧包含 `text` 和 `image`，成员在 `seq 4` 正确回帖 `red`。`member_mcp` 返回一个 `ready` 的 `conflua` 及 `message_publish` 工具。`channel_skills(runtime="claude")` 返回 51 项，含 `conflua:conflua`、`conflua:lead`、`conflua:specflow`。 |
| 模型与中断 | `member_model_update` 将 `group/ds` 切为 `group/ds[1m]`、推理档位 `high`，响应返回两个新值。`seq 5` 发起长轮次，观察成员进入 `busy` 后调用 `member_interrupt`，得到 `interrupted` 和轮次 ID。成员随后回到 `available`。 |
| 服务重启和权限 | 关闭首轮服务后原成员状态为 `offline`，新服务通过 `member_resume` 恢复原会话 ID。第二服务进程下的 `seq 6` 请求只凭上下文回忆首轮随机口令，并调用真实 Write 尝试创建文件；`seq 7` 回报 `JUNIPER472` 且明确写入被 `dontAsk` 拒绝，探针文件不存在。动态 MCP 回帖仍成功。 |
| 首次绑定与再绑定来源 | 首次真机验收捕获 T02 公共绑定层尚未修复的 `activitySource=codex`，在频道 `seq 19` 向架构报告。架构于 `seq 20` 将 `bind_member_session` 改为 `session.runtime`，并报告相关 ruff、mypy、28 项单测通过。修复后隔离重启环境中新成员 `0SDE17PWM00TV` 的首次 `member_add` 响应及 metadata 均为 `claude`；`member_unbind` 后 `member_bind(runtime=claude)` 响应也为 `claude`。 |
| 第三档权限与终端 | `accept-edits` 成员收到 `seq 8`，通过动态 MCP 以绑定身份在 `seq 9` 回帖 `ACCEPTED`。其 WebSocket 只读终端返回 `ready`、`runtime=claude`、已有输出历史，后续收到 3,241 字节。`member_sessions(runtime=claude)` 能列出原恢复会话。 |
| 插件同步 | 隔离 `CLAUDE_CONFIG_DIR` 起初没有 Conflua 插件。直接对真实 Claude CLI 调用 `_sync_host` 后 `conflua@conflua-local` 以 user scope 启用，`version` 与 `folderVersion` 均为仓内真实 `0.99.1` manifest 版本。 |

三个隔离服务均正常结束。`%TEMP%/t04cc-qa-9c4b` 已删除，包含临时 SQLite、频道历史及独立 Claude 配置中的项目转录。清理后 `Test-Path` 为 `False`，正式 `~/.claude/projects/` 中匹配该临时项目的目录数为 0。表中序号及请求号为清理前的观察记录。

## 剩余未覆盖项

- 未在 macOS 或 Linux 复测 Claude 托管运行时，Windows shim 解析之外的平台行为仍依赖替身测试。
- 未通过 GUI 桌面安装包启动服务；插件同步在真实 CLI 与隔离配置目录中通过内部 `_sync_host` 执行验证。
- 四运行时路由和仓储使用替身及内存 SQLite；本次未要求或连接真实 Codex、Antigravity、Grok 服务。
- 中断端到端实测后验证已恢复 idle，非取消尚未进入 Claude CLI 的排队投递；忙碌延后与不确定写入仍由 Claude 替身单测验证。
