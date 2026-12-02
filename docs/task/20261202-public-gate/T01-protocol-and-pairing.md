# Task / 子任务 T01：protocol-and-pairing

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [Gate 计划 R2](../../plan/20261202-public-gate.md) T01，无前置任务。交付覆盖 G01、G04 的 v1 协议、接入与配对服务。
- 固定 `gate/go.mod`、`gate/go.sum`、`gate/protocol/`，发布 `grant.verify`、`grant.revoked` 及撤销回执样本。路由样本包含允许频道详情 GET、拒绝恢复成员和删除队列消息。两条 T02 并行期间，共享文件由架构协调串行修订。
- 在 `gate/` 建 Go module、入口、实例目录和配对处理器。在 `gate/protocol/` 发布消息定义、路由矩阵和跨语言 JSON 样本，涵盖拒绝、超时、离线、撤销。配置只接受有效实例身份、TLS 和可信公共来源。
- 用模拟 PC 和独立 Cookie jar 验证错误实例批准、迟到决定、重复领取、服务重启及同代绑定。将成功/失败样本作为网页和桌面任务的输入。

## Handoff and reception / 交接与接收

执行登记见父计划。#26 授权方案拆分，工作基线 d858e6f。

## Progress and submission / 进展与交付

待实施。交付时登记协议版本、模拟连接测试结果及下游可读取的夹具路径。
