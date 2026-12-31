# 自建 Gate 网关

Conflua 默认自带公共网关 `https://conflua.preflite.cn`，开箱就能远程连回电脑。如果你想让远程流量只经过自己的服务器，可以自己部署仓库里的 Rust Gate（源码在 `crates/conflua-gate/`）。

网关只负责中继转发，不保存你的项目代码、聊天记录、任务数据库或设备私钥。

## 1. 构建前端资源与网关二进制

环境需要 **Node.js + pnpm** 和 **Rust 1.90+**：

```bash
cd web && corepack pnpm install --frozen-lockfile && corepack pnpm build
cd .. && make gate-build
```

产出的二进制位于 `build/gate`（Windows 为 `build/gate.exe`）。需要跑网关测试可执行 `make gate-test`。

## 2. 启动网关服务

生产环境请使用 HTTPS，推荐下面两种启动方式：

### 方式 A：前面放 Nginx / Caddy 反代负责 HTTPS（推荐）

加上 `--trusted-proxy` 让网关识别前置代理转过来的 HTTPS / WSS 请求：

```bash
./build/gate serve \
  --listen 127.0.0.1:8443 \
  --public-origin https://conflua.example.com \
  --trusted-proxy \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

### 方式 B：网关直接挂证书

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

> 仅限本机临时调试时，可加 `--allow-insecure-http` 允许明文 HTTP。

## 3. 控制哪些电脑可以接入

- **默认自动注册（`--auto-register=true`）**：你的电脑第一次连上自建网关时自动登记到 `--instances-file`，适合个人使用。
- **只允许预先登记的电脑**：启动时加 `--auto-register=false`，然后用子命令手工增删：

```bash
./build/gate instance add    ...
./build/gate instance list   --instances-file ./gate-instances.json
./build/gate instance rotate ...
./build/gate instance revoke ...
```

## 4. 容器部署与桌面端切换

- `gate/` 目录下自带 `Dockerfile` 与 `Dockerfile.cn`，支持直接打容器镜像。
- 网关启动后，在目标电脑的 **设置 → 连接 → 网关** 里添加并启用你的域名 `https://conflua.example.com`，再把生成的配对链接发给其他电脑或手机即可。
