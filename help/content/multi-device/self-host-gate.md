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
  --db-file ./gate.db
```

### 方式 B：网关直接挂证书

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --tls-cert /path/to/fullchain.pem \
  --tls-key /path/to/privkey.pem \
  --static-dir ./web/dist \
  --db-file ./gate.db
```

> 仅限本机临时调试时，可加 `--allow-insecure-http` 允许明文 HTTP。

## 3. 控制哪些电脑可以接入

- **默认自动注册（`--auto-register=true`）**：你的电脑第一次连上自建网关时自动登记到 SQLite 数据库（`--db-file`，默认 `./gate.db`，WAL 模式），适合个人使用。
- **旧版 `instances.json` 平滑升级**：如果此前使用 `--instances-file ./gate-instances.json`，升级后可继续传入 `--instances-file`（或同时传 `--db-file ./gate.db --instances-file ./gate-instances.json`），首次启动会自动幂等导入已有设备凭证到 SQLite，原 JSON 文件保留不动。
- **只允许预先登记的电脑**：启动时加 `--auto-register=false`，然后用子命令手工增删：

```bash
./build/gate device add    ...
./build/gate device list   --db-file ./gate.db
./build/gate device rotate ...
./build/gate device revoke ...
```

## 4. 只读运行总览页（可选）

如果希望在浏览器里查看接入该网关的设备在线状态、Conflua 版本分布与平台/架构分布（无需登录服务器敲 `device list`），可通过环境变量或配置文件同时启用**自定义隐蔽路径**和**管理员口令**（未配置时默认完全关闭，不暴露任何入口）：

```bash
export CONFLUA_GATE_ADMIN_PATH="/_ops/your-secret-path"
export CONFLUA_GATE_ADMIN_TOKEN="replace-with-a-random-secret-at-least-16-chars"
```

- 必须同时配置 `CONFLUA_GATE_ADMIN_PATH`（以 `/` 开头、长度 4–128、不得占用 `/api`、`/gate`、`/tunnel`、`/portal`、`/docs` 等系统前缀）与 `CONFLUA_GATE_ADMIN_TOKEN`（不少于 16 位字符），否则启动时直接校验失败。
- 页面严格只读、不出现在门户/文档/站点地图中、带 `noindex, nofollow` 与 `no-store`，登录使用 `HttpOnly; SameSite=Strict` 会话 Cookie（也支持 `Authorization: Bearer <token>` 请求 `<path>/api/overview`）。
- 未上报版本的老客户端会自动归类为 `unknown`（未上报旧版），便于排查存量版本升级进度。

## 5. 容器部署与桌面端切换

- `gate/` 目录下自带 `Dockerfile` 与 `Dockerfile.cn`，支持直接打容器镜像。
- 网关启动后，在目标电脑的 **设置 → 连接 → 网关** 里添加并启用你的域名 `https://conflua.example.com`，再把生成的配对链接发给其他电脑或手机即可。
