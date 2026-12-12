# Verification / 验证：desktop-tls-truststore

最后修改时间: 2026-12-12 10:59:18

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261212-desktop-tls-truststore.md`
- 计划文档：`docs/plan/20261212-desktop-tls-truststore.md`
- 代码基线：`b00a2dd`
- 实际变更文件：
  - `src/conflua/infrastructure/tls.py`（新增）
  - `src/conflua/infrastructure/remote_access/tunnel.py`
  - `src/conflua/infrastructure/remote_access/peer_proxy.py`
  - `src/conflua/bootstrap/desktop_update.py`
  - `src/conflua/interfaces/client.py`
  - `packaging/conflua.spec`
  - `tests/unit/infrastructure/test_tls.py`（新增）
  - `tests/unit/infrastructure/remote_access/test_tunnel.py`
  - `tests/unit/interfaces/http/test_local_remote_proxy.py`
- 范围对齐：所有改动均在意图与计划范围内，未改动前端代码、`pyproject.toml` 与 `uv.lock`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/infrastructure/test_tls.py` 4 项单测全部通过，覆盖 macOS/Windows 下 `truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)` 与 `OP_IGNORE_UNEXPECTED_EOF`、`SSL_CERT_FILE` 环境变量优先、以及 Linux 缺失默认 CA 路径时的系统 CA 文件回退。 |
| A02 | 通过 | `test_websocket_ssl_kwargs_uses_client_ssl_context_for_wss_and_https_proxy` 验证 `ws://` 无 SSL 参数、`wss://` 传 `ssl`、`https://` 代理附加 `proxy_ssl`、`http://` 代理不传 `proxy_ssl`；`tests/unit/interfaces/http/test_local_remote_proxy.py` 断言 `RemotePeerProxy.socket` 传入 `ssl`；`tests/unit/bootstrap/test_desktop_update.py` 11 项单测通过；`ConfluaClient` HTTPS 握手实测通过。 |
| A03 | 通过 | 重建后 `dist/Conflua.app/Contents/Frameworks/libcrypto.3.dylib`（4,403,360 B）与 `libssl.3.dylib`（952,768 B）为来自 Python OpenSSL 的实体文件而非指向 `psycopg_binary` 的软链；`BUNDLE-00.toc` 中无 `psycopg_binary`，`PYZ-00.toc` 包含 `truststore` 及其 `_api`/`_macos`/`_windows`/`_openssl` 模块；`dist/conflua-0.162.0-macos-arm64.zip` 体积由 42.7 MB 降至 39 MB。 |
| A04 | 通过 | 后端 `mypy`、`ruff`、`pytest tests/unit`（1013 passed）与 `scripts/binary.py` / `--smoke` 全部通过；冻结制品实测对比：旧 `/Applications/Conflua.app/Contents/MacOS/conflua --base-url https://api.github.com room list` 因 TLS 握手失败返回 `无法取得 Conflua HTTP 响应`，新 `dist/Conflua.app/Contents/MacOS/conflua --base-url https://api.github.com room list` 通过证书校验并返回 `Conflua 返回 HTTP 404`。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过：`Success: no issues found in 404 source files` |
| `uv run --locked --no-sync mypy migrations` | 通过：`Success: no issues found in 8 source files` |
| `uv run --locked --no-sync ruff check .` | 通过：`All checks passed!` |
| `uv run --locked --no-sync ruff format --check .` | 通过：`923 files already formatted` |
| `uv run --locked --no-sync pytest tests/unit` | 通过：`1013 passed in 9.55s` |
| `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath dist --workpath build/pyinstaller packaging/conflua.spec && uv run --locked --no-sync python scripts/binary.py && uv run --locked --no-sync python scripts/binary.py --smoke` | 通过：生成 `dist/conflua-0.162.0-macos-arm64.zip`，`Packaged CLI and stdio MCP smoke checks passed` |
| 冻结产物 TLS 实测（`dist/Conflua.app/Contents/MacOS/conflua --base-url https://api.github.com room list`） | 通过：TLS 证书校验成功，收到远端 HTTP 404（旧 `/Applications/Conflua.app` 同命令因 TLS 校验失败无法取得 HTTP 响应） |
| 前端 `web` 类型/lint/单测与 Windows 打包构建 | 未运行：本次未修改 `web/` 目录；当前环境为 macOS arm64，Windows 打包需由 CI `build-desktop.yml` 验证 |

## Risks and conclusion / 风险与结论

- `A01`–`A04` 均已满足；桌面构建制品在 macOS 上已摆脱 `psycopg_binary` 的 `/tmp/libpq.build` OpenSSL 污染与构建机 `OPENSSLDIR` 路径依赖。
- 待确认事项：
  1. 需用户将新构建的 `dist/Conflua.app` 覆盖安装到 `/Applications/Conflua.app` 后，在设置页面“公网中继”实机复核连接状态。
  2. Windows 端冻结产物由 GitHub Actions `build-desktop.yml` 矩阵构建复验。
- 建议提交信息：`fix(tls): use native OS trust store for outbound clients and exclude psycopg from desktop bundle`
