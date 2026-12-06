# 后端并发与竞态测试

本目录收录依赖多线程、`Barrier` 或并发时序协调的后端并发与竞态用例（如并发 ID 生成、终端订阅与写入竞态、SQLite 并发读写、配对审批竞态与 ACP 并发建连/取消）。

默认 `pytest` 与 `make test` 不执行本目录用例；需要显式验证并发安全性时运行：

```bash
uv run --locked pytest tests/thread
```
