# Task / 子任务 T01：identity-and-grants

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [桌面计划 R2](../../plan/20261202-desktop-device-grants.md) T01，使用 public-gate/T01 的 v1 样本，负责 D01–D04 的授权服务。
- 设备列表显示已签发但尚未成功核验的授权，允许立即撤销。测试批准后领取丢失、撤销后迟到领取、第一次核验更新时间。撤销事务提交后，核验拒绝旧凭据并向同代 Gate 发出撤销通知。
- 在 `src/conflua/application/desktop/` 定义审批与核验操作，在基础设施层增加桌面授权库。由 `bootstrap/paths.py` 定位本机用户目录。事务化处理请求有效期、唯一决定、持久颁发和撤销。
- 独立授权贯穿设备列表、验证和撤销。测试双浏览器同名申请、重复批准、超时、颁发提交失败、重开数据库以及撤销时 Gate 掉线。

## Handoff and reception / 交接与接收

执行登记见父计划。接收时登记协议样本版本及本地存储测试基线。

## Progress and submission / 进展与交付

待实施。交付时记录授权库持久化、恢复、撤销测试结果与桥可调用的接口。
