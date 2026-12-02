# 子任务 T04｜四运行时共存集成与真实客户端验收

最后修改时间: 2026-12-02 14:30

## 审查状态

Accepted（方案修订 2；2026-12-02 频道 `seq: 7` 获实施授权，基线 `fcdf580`）。

## 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-claude-code-integration.md)、[总计划](../../plan/20261202-claude-code-integration.md)（任务 `T04`，方案修订 2）。
- 交付与验收：完成四运行时共存自动化集成、全仓质量门禁核验与 Windows 真实 `Claude Code 2.1.334` 端到端试跑，并产出验证记录 `docs/verification/20261202-claude-code-integration.md`（归属 A05）。
- 直接依赖：`T02` 与 `T03` 在同一工作区的已接受交付。
- 可写文件范围：
  - `tests/integration/`（按现有目录结构补充四运行时共存测试）
  - 新建 `docs/verification/20261202-claude-code-integration.md`
  - 仅在验收发现范围偏差且经主责授权时，按需回退对应任务修复。
- 技术方案与检查：
  1. 自动化：验证四运行时共存、路由、状态刷新与优雅关闭。仓内持久层回归放入 `test_repository_sql.py`，运行时适配器的行为在独立探针中复验。执行全仓后端与 Web 门禁。
  2. 真实客户端试跑（Windows `Claude Code 2.1.334` + 模型 `group/ds`）：
     - 隔离临时数据库与频道下验证：模型列表枚举（含缺失 CLI / 未认证 `503` 恢复码核对）、新建成员（空会话）并定向投递文本与图片、通过动态 `conflua` MCP 以绑定成员身份回帖、运行中打断、切换模型/推理档位、服务重启后恢复原会话 ID 并继续回帖、以及 `default` 档位下写文件被拒但回帖成功。
     - 独立 `CLAUDE_CONFIG_DIR` 下实测桌面 `_sync_host` 同步真实 `conflua` 插件版本。
  3. 在验证文档中分别列出替身测试证据、真实客户端证据与剩余未覆盖项（如 macOS 与打包 GUI 安装包实测）。

## 交接与接收

- 分配与授权：协作频道 `seq 17`，测试成员 `0SDDXXGR402GS`，编号 `T04-20261202-qa-01`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，`fcdf580` 加已接受的 T02、T03 差异及架构在 `seq 20` 回报的绑定来源修复。
- 回报位置与渠道：验证结论写入本文件与 `docs/verification/20261202-claude-code-integration.md`，并通过 Conflua 频道定向回报 `架构`。
- 接收记录：测试已完成，提交架构审查。

## 进展与交付

- 四运行时共存回归已加入 `tests/integration/test_repository_sql.py`。全仓门禁通过，pytest 743 项、Vitest 387 项。
- Windows Claude Code `2.1.334` 完成模型与错误恢复、文本及图片投递、三档权限下的绑定身份回帖、控制、重启续聊、只读终端及插件同步真机验收。隔离实例与转录已清理。
- `seq 19` 报告的初始 `activitySource` 错标已由架构修复。真实 `member_add` 的首个响应与 metadata、解绑后 `member_bind` 的响应均复核为 `claude`。
- A05 测试通过。替身与实机证据、门禁命令、请求号、剩余平台和打包 GUI 覆盖见[验证记录](../../verification/20261202-claude-code-integration.md)。
