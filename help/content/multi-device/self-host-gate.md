# 自建 Go Gate 网关

Conflua 默认提供公共中继网关 `https://conflua.preflite.cn` 供开箱使用。如果你希望所有远程隧道流量只经过自己的服务器或内网 DMZ，可以自行部署仓库内置的独立 Go Gate 网关（源码位于 `gate/`）。

## 网关职责与安全模型

- **无状态业务中继**：Gate 只维护目标 PC 的出站 WebSocket 隧道连接并转发 HTTP/WS 请求，同时透传跨通道设备挑战-响应与签发 `HttpOnly` 授权 Cookie。
- **不保存核心资产**：你的项目代码、聊天记录、任务数据库与设备私钥都不在 Gate 上存储。
- **内置防护**：Gate 内置全局活跃配对上限、独立的挑战/换证限流桶以及 UTF-8 安全的设备名长度截断保护。

## 1. 构建静态资源与 Gate 二进制

环境需要 **Node.js + pnpm**（构建前端静态资源 `web/dist`）与 **Go 1.24+**（构建 Gate 二进制）：

```bash
cd web && corepack pnpm install --frozen-lockfile && corepack pnpm build
cd .. && make gate-build
```

构建完成后二进制位于 `build/gate`（Windows 下为 `build/gate.exe`）。如需运行 Gate 单元测试与竞态检查：

```bash
make gate-test
```

## 2. 启动 Gate 服务

Gate 需通过 HTTPS 对外提供服务，支持两种常见部署方式：

### 方式 A：前置 Nginx / Caddy 反向代理终止 TLS（推荐）

反向代理负责 HTTPS 证书与 WebSocket 升级转发，Gate 通过 `--trusted-proxy` 识别前置代理转发的 `HTTPS` / `WSS` 协议：

```bash
./build/gate serve \
  --listen 127.0.0.1:8443 \
  --public-origin https://conflua.example.com \
  --trusted-proxy \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

### 方式 B：Gate 直接加载 TLS 证书

通过 `--tls-cert` 与 `--tls-key`（或环境变量 `CONFLUA_GATE_TLS_CERT`、`CONFLUA_GATE_TLS_KEY`）直接提供 HTTPS：

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

> 仅限本地开发验证时，可临时传 `--allow-insecure-http`（或 `CONFLUA_GATE_ALLOW_HTTP=true`）允许明文 HTTP；生产环境请务必使用 HTTPS。

## 3. 实例注册策略

- **首次连接自动注册（TOFU，默认开启 `--auto-register=true`）**：目标 PC 首次连接你的 Gate 时自动完成设备身份注册并写入 `--instances-file`，适合个人或小型可信团队。
- **严格预注册模式**：如果不想允许未知设备自动接入，启动时关闭 `--auto-register=false`，并使用子命令显式管理允许接入的设备：

```bash
./build/gate instance add    ...
./build/gate instance list   --instances-file ./gate-instances.json
./build/gate instance rotate ...
./build/gate instance revoke ...
```

## 4. 容器镜像与在桌面端切换自建网关

- `gate/` 目录内置 `Dockerfile` 与 `Dockerfile.cn`（构建时同步打包 Web 静态资源），可直接构建容器部署。
- 服务上线后，在目标 PC 的 **设置 → 连接 → 网关** 中添加并启用你的网关地址 `https://conflua.example.com`，复制生成的配对链接即可在另一台 PC 或手机端接入。
- 若目标 PC 所在网络配置了失效的系统代理环境变量，桌面端出站隧道在代理不可用时会自动回退直连。
