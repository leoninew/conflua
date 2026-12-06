# 测试准入原则

- `tests/unit/` 覆盖领域、应用、基础设施和启动层的可独立行为。外部依赖使用局部替身。
- `tests/integration/` 仅收录迁移与 ORM 结构对齐、以及替身无法验证的仓储 SQL 正向用例。持久层集成测试仅使用内存 SQLite，禁止创建磁盘数据库文件。详细约束见 [持久层集成测试准入原则](integration/README.md)。
- `tests/thread/` 收录依赖多线程、`Barrier` 或并发时序协调的后端并发与竞态用例。详细说明见 [后端并发与竞态测试](thread/README.md)。
- 新增用例只覆盖正向业务路径。禁止以非法输入、冲突或故障来断言拒绝或错误响应。验证正常查询的作用域、软删除可见性和分页结果属于正向覆盖。
- 禁止通过 HTTP、WebSocket、CLI 或 MCP 入口驱动测试，包括 `TestClient`。禁止新增端到端、网络、外部子进程、Git 和打包测试。

在仓库根目录运行 `uv run --locked pytest` 或 `make test` 默认只执行单元测试（`tests/unit/`；`make test` 另执行前端单元测试），不运行 `tests/integration/` 和 `tests/thread/`。按需单独运行：

```bash
uv run --locked pytest tests/integration
uv run --locked pytest tests/thread
```
