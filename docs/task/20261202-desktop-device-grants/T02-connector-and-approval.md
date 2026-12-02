# Task / 子任务 T02：connector-and-approval

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [桌面计划 R2](../../plan/20261202-desktop-device-grants.md) T02，依赖 T01 的授权服务，负责 D01–D04 的桌面集成。
- Go 可写目录为 `gate/cmd/conflua-connector/`、`gate/internal/connector/`。读取 Gate T01 冻结的依赖和协议。连接器将数据流拨到实际回环业务服务，通过控制通道传递 PC 的核验与撤销结果，撤销回执超时即关闭本代次连接。
- 在 `src/conflua/bootstrap/desktop.py` 接入进程与可信窗口桥，在 `web/src/domains/settings/SettingsPage.vue` 挂载新增的 `RemoteAccessCard.vue` 和同目录桌面文案模块。需要改 `web/src/i18n/` 公共注册时由架构串行合并。
- `Makefile` 的 `desktop` 和 `binary` 依赖连接器编译，先验证 Go 工具链，以目标 OS/架构输出至 `build/connector/<GOOS>-<GOARCH>/conflua-connector[.exe]`。源码启动使用该产物，`packaging/conflua.spec` 从该路径收录至 `resources/bin/`。缺工具链、编译失败、缺文件或架构不符时以非零状态终止构建。验收须分别模拟缺 Go 和直接运行 spec 时缺二进制，并检查成功包中的资源与架构。
- 在 `packaging/conflua.spec` 与桌面构建入口打入本机架构二进制。测试窗口重开、动态端口、子进程退出、控制通道断开、审批并发和撤销通知。核验设备凭据和实例认证材料不会流入日志、进程参数或前端状态。

## Handoff and reception / 交接与接收

执行登记见父计划。接收时登记 T01 授权服务版本和 Gate v1 协议版本。

## Progress and submission / 进展与交付

待实施。交付时记录分平台产物、模拟 Gate 对接与真实版本联调条件。
