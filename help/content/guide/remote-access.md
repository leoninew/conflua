# 远程访问与移动端

通过公共网关（Gate），你可以在手机或异地浏览器安全访问运行在个人电脑上的 Conflua 实例，而无需把本地后端端口直接暴露到公网。

> **注意**：远程访问入口当前默认隐藏。如需在电脑端「设置」中显示「连接」配置项，请在桌面端配置文件（`~/.conflua/.env`）或服务启动环境中设置 `CONFLUA_REMOTE_ACCESS__VISIBLE=true`，然后重启 Conflua。

## 连接方式

1. 电脑端 Conflua 主动通过 WebSocket（`wss://` 或本地测试时的 `ws://`）长连接接入公网 Gate，本地工作区数据与智能体会话仍保留在电脑上。
2. 手机或远程浏览器访问 Gate 的 HTTPS 地址，经配对授权后即可操作对应的电脑实例，支持多电脑实例切换。

> **TODO（截图）**：补充电脑端「设置 → 连接」配置、二维码与配对审批流程截图。

## 1. 启动 Gate 服务

Gate 源码位于仓库 `gate/` 目录，使用 Go 1.24+ 构建，需同时托管构建好的前端静态资源（`../web/dist`）：

```bash
cd web && pnpm build
cd .. && make gate-build
```

在有公网 HTTPS 域名或反向代理的服务器启动 Gate（示例使用反向代理终止 TLS）：

```bash
./build/gate serve \
  --listen :8443 \
  --public-origin https://conflua.example.com \
  --static-dir ./web/dist \
  --instances-file ./gate-instances.json
```

常用部署方式与参数：

- **HTTPS 模式**：支持 `--trusted-proxy` + `--public-origin https://...`（前置 Nginx/Caddy 等反向代理），或直接通过 `--tls-cert`、`--tls-key`（环境变量 `CONFLUA_GATE_TLS_CERT`、`CONFLUA_GATE_TLS_KEY`）提供证书。本地开发验证可临时传 `--allow-insecure-http`（或 `CONFLUA_GATE_ALLOW_HTTP=true`）。
- **实例注册**：默认开启首次连接自动注册（TOFU，`--auto-register=true`）；如需严格预注册实例凭据，可关闭自动注册并使用 `gate instance add/list/rotate/revoke` 管理。
- **容器构建**：`gate/` 下提供 `Dockerfile` 与 `Dockerfile.cn` 供镜像构建。

## 2. 配置电脑端与配对审批

1. 确认已配置 `CONFLUA_REMOTE_ACCESS__VISIBLE=true` 并重启电脑端 Conflua。
2. 打开「设置 → 连接」，在「远程地址」填入你的 Gate 地址（例如 `https://conflua.example.com`）。输入有效地址后会自动保存并启用出站隧道连接；清空该字段即可停用连接。
3. 连接成功后，页面会生成当前实例 ID、专属「配对链接」以及「二维码」。
4. 用手机或远程浏览器打开配对链接（或访问 Gate 地址并手动输入实例 ID），填写易于识别的「设备名称」（例如 `Android Chrome`），点击「发起配对请求」，页面会显示 6 位「确认码」。
5. 回到电脑端「设置 → 连接」（或顶部的待处理配对提示），核对「确认码」与设备信息一致后点击「批准」。
6. 已配对设备会保留在「已授权设备」列表中，随时可点击「撤销」收回该浏览器的访问权限。

## 3. 移动端使用与添加到主屏幕（PWA）

- **切换实例**：点击顶部的「切换实例」，可查看历史连接过的电脑实例或输入新的实例 ID；移除历史实例不会自动撤销电脑端授权。
- **独立主屏应用（PWA）**：在手机浏览器（Android Chrome 菜单选择「添加到主屏幕 / 安装应用」，或 iOS Safari 选择「共享 → 添加到主屏幕」）安装后，将以独立全屏壳打开 Conflua，并在锁屏或切回前台时自动检测并重连 WebSocket、补齐消息。
- **缓存边界**：为避免多电脑实例之间串数据或设备授权过期，Service Worker 不缓存 `/api/*`、`/gate/*`、`/local/*` 与 WebSocket 数据；使用需保持网络连通与电脑端在线。

> **TODO（截图）**：补充手机端「切换实例」「配对此设备（6 位确认码）」以及移动端主屏聊天室截图。
