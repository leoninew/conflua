# Verification / 验收报告：20261204-remote-mobile-access

最后修改时间: 2026-12-05 12:04:00

## 1. 验收结论与受检基线

- **结论**：**本机全链路验收通过（条件放行）**。前端、PC 端纯 Python 远程接入核心、桌面审批 UI 与独立公网 Go Gate 全部门禁和 A01–A06 端到端场景均已在受检 worktree 独立验证通过；剩余项仅限真实实体手机与公网域名/容器部署环境冒烟（见第 6 节）。
- **受检工作区**：`D:/SourceCodes/mywork/conflua-remote-access`（分支 `feat/20261204-remote-mobile-access`，基线提交 `703e57e` + 当前工作区变更）。
- **参考文档**：[意图](../intent/20261204-remote-mobile-access.md)、[总计划 R2](../plan/20261204-remote-mobile-access.md)、[T01](../task/20261204-remote-mobile-access/T01-web-remote-shell.md)、[T02](../task/20261204-remote-mobile-access/T02-pc-tunnel-and-approval.md)、[T03](../task/20261204-remote-mobile-access/T03-public-gate-proxy.md)。

## 2. 保护边界核查

- **单一前端产物**：仅输出一套 `web/dist/`，未拆分第二套移动前端，未改动现有业务路由与 `/api/*` 路径形态。
- **桌面零 Go Sidecar**：桌面打包与 CI 未受影响，`packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml` 及业务数据库 Alembic 迁移均无变更。
- **管理隔离与存储解耦**：`src/conflua/interfaces/http/` 未新增任何远程管理 HTTP 路由，全部配对审批与设备管理仅暴露于 `DesktopWindowBridge`；远程配置与授权存储独立落于 `~/.conflua/remote_access.db`，与业务数据库（含 PostgreSQL）解耦。
- **架构依赖边界**：`src/conflua/application/remote_access/` 无 `infrastructure`、`bootstrap`、`fastapi`、`sqlalchemy`、`pywebview` 依赖。

## 3. 自动化门禁结果

| 维度 | 执行命令 | 结果 |
| --- | --- | --- |
| Go Gate 竞态测试 | `cd gate && CC=x86_64-w64-mingw32-gcc CGO_ENABLED=1 go test -count=1 -race ./...` | 通过（8/8 包全绿） |
| Go 静态检查与构建 | `cd gate && go vet ./... && go build ./cmd/gate` | 通过（零告警，二进制可运行） |
| Python 代码检查 | `uv run --locked --no-sync ruff check src tests`、`ruff format --check src tests` | 通过（全部文件） |
| Python 类型检查 | `uv run --locked --no-sync mypy src` | 通过（275 个源文件，0 errors） |
| Python 单元测试 | 清除 `CONFLUA_SERVER__PORT` 后 `uv run --locked --no-sync pytest tests/unit/` | 通过（816/816） |
| Web 门禁与构建 | `cd web && corepack.cmd pnpm run typecheck && lint && format && test && build` | 通过（68 文件 541/541；`dist/` 构建成功，保留既有 >500 kB chunk 体积提示） |
| Diff 卫生检查 | `git diff --check` | 通过（无空白/冲突标记异常） |

## 4. A01–A06 端到端验收证据

全部端到端验收均在独立测试环节（`T4`、`T7`、`T9`）使用真实编译的 `gate.exe`（直连自签 HTTPS TLS）、两套隔离的 `profile=dev` Conflua FastAPI 实例（进程内 ASGI 分发 + 真实 WSS 隧道）及真实构建产物 `web/dist/` + Chrome（含 390×844 触屏模拟）完成。

| 验收项 | 覆盖内容与实测结果 | 状态 |
| --- | --- | --- |
| **A01 零配置配对与会话** | `gate instance add/list/rotate/revoke` 仅持久化 `sha256:` 摘要且输出与 `RemoteAccessCard.vue` 兼容的配置 JSON；实例文件、列表与 Gate 日志均无测试密钥/令牌明文；同一 Chrome 完成双 PC 6 位确认码配对与一次性领取，`conflua_grant_<id>` Cookie 具备 `Secure; HttpOnly; SameSite=Lax; Path=/`；严格 CSP、`CORP: same-origin`、`nosniff` 生效，控制台 CSP 拦截 0；`/static/channel/<id>` 与 `/static/remote/pair` 刷新 200，`/static/missing.js` 与 `/static/assets/missing.js` 返回 404；SQLite 仅保存 SHA-256 `token_hash`。 | 通过（本机 HTTPS + Chrome 模拟） |
| **A02 全功能远程与传图** | 经真实 Go Gate + WSS 隧道 + 进程内 ASGI 访问真实 `/api/app`、`/api/room`、频道事件 WS `/api/channel/{id}/event/stream`、触屏选图上传（201）及读取（200 字节逐一校验）；图片响应具备 `X-Content-Type-Options: nosniff` 与 `Cache-Control: private, max-age=0, must-revalidate`；ASGI 探针确认浏览器 `Cookie`/`Authorization`/`X-Conflua-*` 与 `?instance=` 均已剥离，普通业务响应头保留，上游 `Set-Cookie` 丢弃。 | 通过 |
| **A03 路径走私与跨站防护** | 真实 `gate.exe` 拦截 `X-Conflua-Instance` 与 `?instance=` 冲突返回 `400 invalid_instance_routing`，跨源写操作与 WS 返回 `403 origin_forbidden`；编码路径走私（`/api/%2e%2e/...`）返回 `400` 由 Go HTTP handler 回归用例覆盖（`TestProxySecurityEdgesHeadersStrippingAndImagePolicy`）。 | 通过 |
| **A04 双 PC 同 ID 零串话** | PC-A 与 PC-B 各自使用独立业务库并共用相同 `roomId` / `channelId` / `imageId`（不同房间名与不同 PNG 字节）。同一 Chrome 通过实例选择器切换 A→B→A，草稿、图片字节与实例前缀缓存键完全隔离；仅有 A Cookie 访问 B 返回 `401 grant_missing`；异步迟到响应按实例与代次丢弃，不污染当前实例状态。 | 通过 |
| **A05 在线与离线撤销** | 在线撤销时事件 WS 瞬时收到 `4401` / `grant_revoked` 关断（实测一次 16 ms），页面退回 `/remote/pair` 且随后 6 秒内新增业务 API/WS 为 0；同一旧 Cookie 访问 `GET /api/app` 与上传 1,050,952 字节（>512KB 初始流窗口）合法 PNG 均一致返回 `401 grant_revoked` 且响应头/体 `requestId` 一致；PC 离线期间本地撤销后重连，旧 Cookie 的 `/gate/access` 返回 `revoked`、业务请求返回 `401 grant_revoked`。 | 通过 |
| **A06 断线 503、流回收与 Gate 重启恢复** | PC 离线时 `/gate/access` 返回 `offline`、`/api/*` 返回 `503 instance_offline` 且保留有效 Cookie；单流槽压力下大文件上传中途客户端取消或窗口超时（`504 upstream_timeout`）均向 PC 发送匹配流 ID 的 `STREAM_RESET`，PC 活动流与 Gate 唯一流槽均归零释放（后续 `GET /api/app` 立即 200）；重启 `gate.exe` 后双 PC 自动重连，原 Cookie 直接恢复 `authorized`。 | 通过 |

## 5. 验收过程中发现并关闭的阻断问题

1. **阶段一（`T4`）多实例切换竞态**：迟到的跨实例 `401` 撤销通知与房间/频道异步写操作可能误伤新切入实例。通过 `remoteContext` 会话代次 + 请求目标实例比对 + Store 代次守卫修复，并补充 `web/tests/stores/remoteIsolationRace.test.ts` 后复验通过。
2. **阶段二（`T7`）`/static/` SPA 刷新 404 与启停竞态**：`MockGate` 对 `/static/` 下无后缀路由误返 404，已对齐 `SpaStaticFiles`；`RemoteAccessTunnelClient` 快速停用→再启用期间旧清理可能覆盖新连接状态，已改为串行锁 `_apply_lock` + `_desired_generation` 代次复核并补充回归单测；同时补齐 `MockGate` 过期/拒绝/未领取配对记录自动回收。
3. **阶段三（`T9`）大图上传撤销错误吞并与上传中断未发 Reset**：`gate/internal/proxy/proxy.go` 在 >512KB 上传等待流控窗口时将 `ErrStreamClosed` 误映射为 `503 instance_offline`，丢失 PC 返回的 `401 grant_revoked`（及早期 HTTP 响应），且上传中途取消/超时未向 PC 回送 `STREAM_RESET`。已修复 `registry.go`（`ErrEarlyResponse`、`TryNext`、`push` 唤醒 `winCond`）与 `proxy.go`（跳出消费 inbox 帧 + FIFO 带超时 `sendStreamReset`），新增 3 项 Go `-race` 回归用例并经真实 `gate.exe` 复验关闭。

## 6. 环境边界与待在真实公网环境补充的冒烟项

本轮验收环境为 **Windows 单机 + 两套隔离 PC 实例 + 桌面 Chrome（含 390×844 触屏模拟）+ 自签证书直连 TLS**，以下项目受限于当前单机环境尚未实测，上线公网前建议完成一次轻量冒烟：

1. 实体 **iOS Safari** 与 **Android Chrome** 真机（含外部 App 点击深链接唤起与系统相册拍照/选图）。
2. 移动蜂窝网络 / Wi-Fi 切换场景下的实时重连与上传恢复表现。
3. 使用 `gate/Dockerfile` 在 Linux 服务器构建容器，并在真实域名 + 可信反向代理（`--trusted-proxy` + `--public-origin https://...`）模式下核对真实证书、客户端 IP 限流与 `Secure` Cookie 行为。
4. 真实 `pywebview` 桌面窗体内的原生桥交互（本轮桌面 UI 通过真实 `DesktopWindowBridge` 适配环境与单元测试覆盖）。
