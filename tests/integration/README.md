# 持久层集成测试准入原则

本目录只接受以下两类正向用例。

1. 核对 SQL-first Alembic 迁移与 ORM `Base.metadata` 的表列一致性。SQLite 在同一个内存连接中运行迁移并检查当前 revision、完整性和幂等性。PostgreSQL 静态检查基线 DDL 的表、列和 `insertion_order` 布局。
2. 在内存 SQLite 中执行替身无法验证的 SQLAlchemy 仓储查询和 `UPDATE ... RETURNING`。典型范围包括复合键及频道作用域、活跃记录过滤、字面量搜索、时间条件、写入顺序、游标分页与正常清空后的重同步。

禁止添加 HTTP、WebSocket、CLI、MCP 接口测试，包括 `TestClient` 和协议替身。禁止启动外部子进程、访问网络、运行 Git、执行打包或端到端流程。领域规则和应用编排在 `tests/unit/` 使用局部替身验证。禁止专门构造非法输入、冲突或故障来断言拒绝和错误响应。

持久层集成测试仅使用内存 SQLite（`:memory:`），禁止创建任何磁盘数据库文件或连接真实 PostgreSQL。夹具保持独立且最小。全目录用例执行耗时须少于 1 秒，合计 pytest 的准备、执行和清理阶段。用例标记为 `integration`，随默认 `pytest` 和 `make test` 执行。单独运行时使用 `uv run --locked pytest tests/integration`。
