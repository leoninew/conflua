# Plan / 计划：desktop-tls-truststore

最后修改时间: 2026-12-12 10:57:29

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261212-desktop-tls-truststore.md`
- 已确认范围：客户端 TLS 构造器、4 处出站 TLS 调用点、`packaging/conflua.spec` 排除项与对应单测；不修改前端、协议与锁文件。
- 验收编号：`A01`、`A02`、`A03`、`A04`。

## Technical decisions / 技术设计与决策

1. **新增共享客户端 TLS 构造器（`src/conflua/infrastructure/tls.py`）**：
   - 提供 `create_client_ssl_context(*, ignore_unexpected_eof: bool = False) -> ssl.SSLContext`。
   - 优先级：
     1. 若设置 `SSL_CERT_FILE` 或 `SSL_CERT_DIR`，调用 `ssl.create_default_context(cafile=..., capath=...)` 以尊重用户或企业代理自定义 CA 配置。
     2. 在 `Darwin` / `Windows` 上懒加载 `truststore` 并返回 `truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)`，通过 macOS `Security.framework` / Windows CryptoAPI 校验系统信任库，彻底脱离 OpenSSL 编译期 `OPENSSLDIR` 路径。
     3. 在其他平台（Linux）先检查 `ssl.get_default_verify_paths()`，若 `cafile` 与 `capath` 均缺失，则遍历常见系统 CA bundle 路径（`/etc/ssl/cert.pem`、`/etc/ssl/certs/ca-certificates.crt` 等）作为回退。
   - 当 `ignore_unexpected_eof=True` 且存在 `ssl.OP_IGNORE_UNEXPECTED_EOF` 时，将其合并入 `context.options`。
   - 不采用全局 `truststore.inject_into_ssl()`，避免影响服务端 `SSLContext`、规避 Linux 旧 OpenSSL 下 `truststore` 重复加载路径问题，并保留 `SSL_CERT_FILE` 覆盖语义。
2. **统一接入出站 TLS 调用点**：
   - `src/conflua/infrastructure/remote_access/tunnel.py`：提供 `websocket_ssl_kwargs(url, proxy=...)`，当 `parse_uri(url).secure` 为真时传入 `ssl=create_client_ssl_context()`；当 `proxy is True` 且解析出的代理为 `https://` 时传入 `proxy_ssl=create_client_ssl_context()`（对 `ws://` 与 `http://` 代理保持不传，遵循 `websockets` 参数约束）。`_open_ws_connection` 直接展开该 kwargs。
   - `src/conflua/infrastructure/remote_access/peer_proxy.py`：`RemotePeerProxy.socket` 复用 `websocket_ssl_kwargs(url, proxy=proxy)` 传入 `_PeerSocketConnect`。
   - `src/conflua/bootstrap/desktop_update.py`：`_build_ssl_context()` 委托给 `create_client_ssl_context(ignore_unexpected_eof=True)`。
   - `src/conflua/interfaces/client.py`：新增 `_build_default_opener(base_url)`，仅在 `https://` 时挂入 `HTTPSHandler(context=create_client_ssl_context())`，保持 `http://127.0.0.1` 本地 CLI 调用零额外导入开销。
3. **修复 PyInstaller macOS OpenSSL 打包覆盖**：
   - 在 `packaging/conflua.spec` 的 `Analysis(..., excludes=[...])` 增加 `"psycopg"` 与 `"psycopg_binary"`，防止 SQLAlchemy 方言分析将可选 PG 驱动及其 `/tmp/libpq.build` OpenSSL dylib 打入桌面 bundle。
4. **兼容性与回滚**：
   - 不变更任何公开 API、HTTP/WS 协议或依赖锁；若需回滚仅需撤销本次文件改动并重新运行 `make binary`。

## Implementation steps / 实施步骤

1. 新增 `src/conflua/infrastructure/tls.py` 实现 `create_client_ssl_context`。
2. 更新 `src/conflua/infrastructure/remote_access/tunnel.py`、`src/conflua/infrastructure/remote_access/peer_proxy.py`、`src/conflua/bootstrap/desktop_update.py` 与 `src/conflua/interfaces/client.py` 接入客户端 TLS 上下文。
3. 更新 `packaging/conflua.spec`，在 `excludes` 中排除 `psycopg` 与 `psycopg_binary`。
4. 新增 `tests/unit/infrastructure/test_tls.py`，并在 `tests/unit/infrastructure/remote_access/test_tunnel.py` 与 `tests/unit/interfaces/http/test_local_remote_proxy.py` 中补充 TLS 参数断言。
5. 运行 `mypy`、`ruff`、后端全量单元测试，执行 PyInstaller 重建、`scripts/binary.py` 校验与 `--smoke` 检查，并验证冻结产物内 OpenSSL 链接与实际 HTTPS TLS 握手。

## Tasks and coordination / 子任务与协调

小变更在本计划直接记录实施与验证安排，不拆分子任务。

- 方案修订、权威协调根与主责：`/Users/hui/Documents/SourceCodes/conflua`（基线 `b00a2dd`），主会话直接完成排查、实施与验证。
- 阶段授权：主会话用户指令排查并修复构建制品设置页公网中继 SSL 校验错误，并指示按 SpecFlow 记录任务。

## Checks and review / 检查与审查记录

- 检查入口：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`、`pyinstaller` + `scripts/binary.py` + `scripts/binary.py --smoke`、冻结产物 dylib 核对与实测 HTTPS 握手。
- 审查结论：实现与验证结果已整理至 `docs/verification/20261212-desktop-tls-truststore.md`，待用户覆盖安装新版 `Conflua.app` 复核“公网中继”页面并决定是否提交。
