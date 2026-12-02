# Task / 子任务 T02：proxy-and-revocation

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [Gate 计划 R2](../../plan/20261202-public-gate.md) T02，消费 T01 的已验收 v1 协议、实例登记与夹具，负责 G02–G04。
- 可写范围为 `gate/cmd/gate/`、`gate/internal/server/` 及其中的测试。实现静态资源、业务矩阵、实例 transport 和按代次及 `grantID` 索引的请求与流。共享协议与依赖按父计划协调。
- 在撤销与开流登记共用的临界区检查代次和失效标记。测试在撤销消息前后释放延迟的核验回包，检查旧回包无法开启新流、已登记流上下游关闭、另一设备继续接收。另测频道深链接 `GET C` 成功，恢复成员与队列删除被拒绝。
- 以同端口的两个 PC 和两部浏览器设备测试 HTTP、WS、图片、禁止的管理操作。并发触发撤销、开流与隧道替换，核对指定活动流关闭及其他设备继续工作。

## Handoff and reception / 交接与接收

执行登记见父计划。接收时记录所用 T01 版本。

## Progress and submission / 进展与交付

待实施。交付时记录 `go test -race ./...` 结果与可供三端联调的 Gate 版本。
