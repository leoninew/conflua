# Task / 子任务 T03：集成审查与验证

最后修改时间: 2026-12-02 14:55:00

## 审查状态

Accepted。架构已完成 `seq:57` 授权的整体验收。

## 父任务与范围

- [意图](../../intent/20261202-member-resume-expansion.md)、[总计划](../../plan/20261202-member-resume-expansion.md)，方案修订 3；验收 A01–A06。
- 直接依赖 T01、T02 均已 accepted；核对两者实际版本和集成差异。可写范围：本任务记录、验证阶段获授权后按 SpecFlow 创建的 `docs/verification/20261202-member-resume-expansion.md`；问题修复由主责协调。
- 对照验收覆盖以下关键场景与前后端契约一致性：
  - 成功路径：Codex 已归档原会话取消归档并恢复原 ID、未归档/已加载会话幂等、忙碌轮次不受打断、ACP（Antigravity/Grok）离线恢复、跨频道活跃绑定观测同步。
  - 拒绝与不可用路径：无会话/无记录（`session_not_found`）、状态异常（`session_error` 409）、身份不一致（`session_identity_mismatch` 保留 503）、不支持取消归档（`session_resume_unarchive_unsupported` / `-32601`）、运行时不可用（`codex_daemon_unavailable`、`antigravity_unavailable`、`grok_unavailable`、`runtime_unavailable`）。
  - 部分成功与未知结果路径：取消归档后加载拒绝（`session_resume_rejected` + `outcome="partial"` + `phase="thread_resume"`）、取消归档后发现异常（`session_error` + `outcome="partial"`，不误报远端拒绝）、`driver.resume_session` 成功后发生 `session_binding_changed`（`outcome="partial"` + `phase="binding_check"`，文案如实提示原会话可能已恢复）、写库失败（`phase="observation_save"`）、取消归档后超时/断连（`outcome="unknown"` + `phase="thread_resume"`）、前端 `ApiClientError.phase` 解析与 60s `timeout`/`network_error`（`memberResumeUnknown`）、`_subscribed_threads` 清理及无自动盲目重试。
  - 日志与超时治理：核对 `notLoaded` 不假定未归档、端到端预算覆盖启动/连接/握手/分页/最终检查且不修改共享 `PersistentProxyRpc` 全局 `timeout`、失败日志包含 `request_id`/`channel_id`/`member_id`/`session_id`/`runtime`/`phase`/`outcome`/`code` 且无敏感正文与重复堆栈。
- 运行与实际改动相应的现有后端、前端测试与静态检查，检查 diff；不以新增不必要集成测试或精确耗时断言作为验收条件。真实运行时验证须用可控隔离会话，记录成功与限制；无法实测时不声称通过。

## 交接与接收

- 架构接收 `MRE-T03-20261202-01`，核对 `seq:64` 和 `seq:65` 交付，使用同一工作区的前后端实现。
- 权威工作区：`D:/SourceCodes/mywork/conflua`；提交验证记录并按实际派发消息引用回报主责。

## 进展与交付

已完成 A01–A06 核验。真实 Codex HTTP 恢复、Edge 提示、失败分支和全量检查的证据见[验证记录](../../verification/20261202-member-resume-expansion.md)。
