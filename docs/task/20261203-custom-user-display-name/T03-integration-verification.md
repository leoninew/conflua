# Task / 子任务 T03：integration-verification

最后修改时间: 2026-12-03 16:45:00

## Review status / 审查状态

验证完成，提交架构验收。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-custom-user-display-name.md)、[总计划](../../plan/20261203-custom-user-display-name.md)（T03，频道任务 `T4` / `0SDRYC0HG00ZG`）。
- 交付与验收：完成双模式偏好路径核验、前后端全量门禁测试与界面回归验证，产出 `docs/verification/20261203-custom-user-display-name.md`，对应意图 A01–A05。
- 工作范围与直接依赖：
  - 可写文件：`docs/verification/20261203-custom-user-display-name.md`（若发现缺陷按主责安排修复或仅补充测试证据）。
  - 直接依赖：T01（后端路径与契约）、T02（Web 设置页与展示替换）。
- 技术方案与检查：
  1. 核验 `make check`（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`web typecheck/lint/format`）与 `make test`（`pytest` + `vitest`）。
  2. 核验开发模式配置写入 `data/preferences.json`、打包/app 模式配置写入 `~/.conflua/preferences.json`，且互不干扰；验证旧版无 `userName` 配置文件兼容。
  3. 验证 Web「设置」页修改、清空恢复默认，以及频道侧栏、消息时间线、引用回复、消息详情和任务视图（列表/详情/编辑弹窗）实时显示自定义名称，同时核对数据库/API 仍保留「用户」占位不变。

## Handoff and reception / 交接与接收

- 架构在频道 `0SDHS4XH8032M` 消息 `#127` 将 T4 分配给测试（`0SDHV2CMG02N9`），工作基线为 `develop@5c6280c`。
- 使用共享工作区 `D:/SourceCodes/mywork/conflua`。先准备隔离数据，T2/T3 交付后运行集成验收，通过 `message_publish` 回报架构。

## Progress and submission / 进展与交付

- 已建临时开发根、桌面用户根、SQLite 样本和 Chrome 配置目录，样本包含一条人类消息、一条指向它的回复和一项指派给人类的任务。
- 已核验开发与桌面偏好路径、四类调用入口、Chrome 显示与消息路由、任务指派及投递元数据。阶段回报为频道 `#130`、`#140`。
- 按频道 `#141` 完成全量门禁。Python 767 项、Web 429 项通过，类型、静态检查与格式检查均通过。最终 Web 资源和 Windows x64 ZIP 已构建，Chrome 与包内 CLI/MCP 冒烟通过。详见[验收命令与结果](../../verification/20261203-custom-user-display-name.md)。
