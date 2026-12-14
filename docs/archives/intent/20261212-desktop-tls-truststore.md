# Intent / 意图：desktop-tls-truststore

最后修改时间: 2026-12-12 10:57:29

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 场景：在 macOS 上运行打包构建的桌面制品（`Conflua.app` / `conflua-*-macos-arm64.zip`），打开设置页面的“公网中继”连接远程中继地址（`wss://`）。
- 问题：
  1. `make deps` 会同步安装可选依赖 `psycopg[binary]`；PyInstaller 打包 macOS 桌面应用时将其打入 bundle，并将 `Contents/Frameworks/libssl.3.dylib` 与 `libcrypto.3.dylib` 软链指向 `psycopg_binary/.dylibs/` 下的副本。该副本编译期硬编码的 `OPENSSLDIR` 为 `/tmp/libpq.build`（`/tmp/libpq.build/cert.pem` 不存在），导致 Python `_ssl` 默认根证书库为空。
  2. 即使使用 Python 自带的 `libcrypto.3.dylib`，macOS 打包产物中的 `OPENSSLDIR` 也会指向构建机本地路径（如 `.vfox` 或 GitHub Actions runner 路径），分发到其他 macOS 机器后 `ssl.create_default_context()` 仍会因找不到 CA 文件而报 `[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: unable to get local issuer certificate (_ssl.c:1010)`。
  3. 除 `httpx2`（底层 `httpcore2` 已在 macOS/Windows 上通过 `truststore` 使用系统信任库）外，公网中继 WebSocket 隧道、远端节点 WebSocket 代理、桌面自动更新器以及 CLI HTTPS 客户端仍直接使用 `ssl.create_default_context()`。
- 目标：在打包与运行时两层彻底消除桌面制品出站 TLS 的根证书缺失问题，使所有客户端出站 TLS 连接在 macOS/Windows 上使用操作系统原生信任库（同时保留 `SSL_CERT_FILE`/`SSL_CERT_DIR` 覆盖能力），并阻止 `psycopg_binary` 的 OpenSSL 覆盖桌面包内的 Python OpenSSL。

## Scope / 范围

- 包含：
  - 新增共享客户端 TLS 构造器 `src/conflua/infrastructure/tls.py`。
  - 为 `src/conflua/infrastructure/remote_access/tunnel.py`（公网中继 WebSocket 及 HTTPS 代理）、`src/conflua/infrastructure/remote_access/peer_proxy.py`（远端节点 WebSocket 代理）、`src/conflua/bootstrap/desktop_update.py`（GitHub Release 更新请求）和 `src/conflua/interfaces/client.py`（CLI HTTPS 请求）统一接入客户端 TLS 构造器。
  - 在 `packaging/conflua.spec` 的 `excludes` 中排除 `psycopg` 与 `psycopg_binary`。
  - 补充对应单元测试，并重新构建与冒烟验证 macOS 桌面制品。
- 不包含：
  - 不修改 `pyproject.toml` / `uv.lock` 依赖锁定（`truststore` 已随 `mcp -> httpx2 -> httpcore2` 锁定在 `uv.lock` 中）。
  - 不改变服务端 PostgreSQL 支持（`uv run --extra postgres` 与 Docker 镜像不受影响）。
  - 不改动前端设置页面、隧道协议帧格式或 Go Gate 服务端实现。

## Acceptance criteria / 验收标准

- A01：客户端 TLS 构造器 `create_client_ssl_context()` 在未设置 `SSL_CERT_FILE`/`SSL_CERT_DIR` 时，于 macOS/Windows 返回 `truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)`；设置环境变量时优先使用对应 CA 路径；在 Linux 缺省 OpenSSL 路径不可用时回退至常见系统 CA 文件；支持 `ignore_unexpected_eof=True`。
- A02：公网中继隧道与远端节点 WebSocket 代理对 `wss://` 连接显式传入 `ssl` 上下文，对 `https://` 代理额外传入 `proxy_ssl`，对 `ws://` 与 `http://` 代理不传入不兼容的 SSL 参数；桌面更新器与 CLI HTTPS 客户端复用同一客户端 TLS 构造器。
- A03：重新打包的 macOS 桌面制品不包含 `psycopg_binary`，`Contents/Frameworks/libssl.3.dylib` 与 `libcrypto.3.dylib` 为 Python 自身 OpenSSL 副本而非指向 `psycopg_binary` 的软链，且 `truststore` 正常打入 `PYZ`。
- A04：后端静态检查、单元测试、打包校验（`scripts/binary.py` 与 `--smoke`）全部通过，冻结制品实测对外 HTTPS TLS 握手与证书校验通过。

## Workload and decomposition / 工作量与拆分

- 改动聚焦于单一客户端 TLS 构造器、4 处出站调用点、PyInstaller `.spec` 排除项及对应单测，范围紧凑、无跨端或多人并行需求，采用单一计划（不拆分子任务）。

## Questions and decisions / 未决问题与决定

- 为什么同时修改出站 TLS 构造器与 `packaging/conflua.spec`，而不是只做其中一项？
  - 决定：两者缺一不可。仅排除 `psycopg_binary` 只能修本机 OpenSSL 路径，构建产物分发到其他 macOS 机器后仍会因 `OPENSSLDIR` 指向构建机路径而校验失败；仅接入 `truststore` 而不排除 `psycopg_binary`，则会继续保留约 10 MB 无用的 PG 二进制库并存在 OpenSSL dylib 被异构版本覆盖的 ABI 风险。
- 桌面包排除 `psycopg` / `psycopg_binary` 是否影响既有功能？
  - 决定：不影响。`packaging/conflua.spec` 仅打包 `migrations/sqlite`，不包含 PostgreSQL 迁移，且历史验证文档 `docs/verification/20261201-postgresql-support.md` 已明确桌面包内置 PG 驱动不在当前范围内。

## Risks and review / 风险与审查记录

- 授权与确认来源：用户在主会话报告构建制品设置页“公网中继”出现 `[SSL: CERTIFICATE_VERIFY_FAILED] ... unable to get local issuer certificate (_ssl.c:1010)` 并要求排查修复，随后指定按 SpecFlow 记录任务。
- 剩余风险：尚未在 Windows 机器上实测冻结包运行效果（已通过单测覆盖 `platform.system() == "Windows"` 分支，实际验证需在 Windows CI / 实机上确认）；若用户本地已安装旧版 `/Applications/Conflua.app`，需用新构建的 `dist/Conflua.app` 覆盖安装并重启后生效。
