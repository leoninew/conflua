# 常见问题与排障

排查问题前，可先定位日志与配置目录：`~/.conflua/.env`（配置）、`~/.conflua/logs/conflua.log`（日志）、`~/.conflua/data/`（数据库）与 `~/.conflua/device.json`（设备身份）。共享日志前请先脱敏路径、消息正文与凭据。

## 1. 启动、端口与 macOS / Windows 环境

### 应用启动失败或窗口未打开

- **Windows**：确认已安装 Microsoft Edge WebView2 Runtime，且 `conflua.exe` 与同级 `_internal/` 目录完整无缺失。
- **macOS**：打包版为 ad-hoc 签名，首次打开若被拦截，请到「系统设置 → 隐私与安全性」点击「仍要打开」。
- **端口占用**：桌面应用在首选端口被占用时会自动尝试其他回环端口。可在 `conflua.log` 查看实际监听端口，或在 `~/.conflua/.env` 设置 `CONFLUA_SERVER__PORT` 后重启；若外部 CLI / MCP 显式指定了 `CONFLUA_URL`，请同步改为实际端口。

### macOS 启动后找不到智能体 CLI

- 从 `v0.170.0` 起，macOS 桌面端启动时会自动从登录 shell 补全 `PATH` 与环境变量，并为 ACP 运行时补充用户本地目录回退。
- 如果仍提示找不到某个 CLI（例如装在自定义目录），可在 **设置 → 智能体** 中点击浏览并填入该可执行文件的绝对路径，保存后重启桌面应用。

## 2. Codex 与共享 daemon {#codex-与共享-daemon}

### 无法创建或发现 Codex 会话

1. 先在终端运行 `codex login status` 确认已登录，再在原会话测试能否正常回复（仅 `codex --version` 成功不代表已认证）。
2. Conflua 通过 `codex app-server proxy` 连接共享 daemon。若 daemon 未运行，可执行 `codex app-server daemon start`，并用 `codex app-server daemon version` 验证状态。
3. 如果同时使用 ORCA，请关闭「每个 Codex 终端使用独立服务器」开关。
4. 绑定已有会话时，确认目标会话在同一个共享 daemon 中打开且工作目录与频道一致，再点击「刷新会话」。

### 重启后原 Codex 会话丢失或显示「离线」

- 未持久化的 Codex 会话在重启后会失效，成员状态提示与详情中会给出明确恢复指引，重新添加成员或绑定可用会话即可。
- 已持久化的离线会话可点击成员旁的「恢复」尝试拉回原会话（已归档的 Codex 会话会尝试取消归档，需共享 daemon 支持）。

## 3. 消息投递、成员无回复与自动朗读

### 发出去的消息一直没回音

1. 点击原消息右上角「查看详情」，核对接收成员与投递状态。
2. 状态显示「已接收」只说明输入已到达会话，不代表任务已完成。点击成员「查看终端」观察其是否仍在执行、等待工具输出或遇到错误。
3. 如果智能体把结果直接输出在了终端而没有调用 `message_publish`，提醒它通过 Conflua 向频道里的「用户」发送结果。

### 开启了「自动朗读」但没有声音

- 确认当前客户端的「自动朗读」开关已开启（该开关按客户端本地独立保存，不会跨设备同步）。
- 自动朗读仅对**当前可见频道**新收到的智能体回复生效；若同时收到人类消息、自己发送消息或切换频道，播报会立即停止。
- 桌面/Web 依赖浏览器语音合成引擎（Web Speech API），Android 依赖系统已安装的文字转语音（TTS）语音包；请检查系统音量与默认 TTS 引擎。

## 4. 多 PC 互联、手机端与配对故障

### 「设置 → 连接」看不到「局域网」或「授权管理」

- 桌面应用默认直接展示。仅纯 Web 服务模式（`conflua serve`）默认隐藏，需在 `~/.conflua/.env` 设置 `CONFLUA_REMOTE_ACCESS__VISIBLE=true` 并重启服务。

### 添加设备时提示离线、不可达或拒绝

- Conflua 添加设备前会先探测可达性；若目标 PC 未运行、网络不通、局域网网卡未启用或端口被防火墙拦截，添加弹窗会直接提示错误且不会保存无效记录。
- 确认目标 PC 的「局域网」监听处于运行状态（或「网关」处于已连接状态），再重试。

### 配对请求过期、看不到确认码或授权失效

- **3 分钟过期**：配对请求有效上限为 180 秒，超时会自动从待审批列表清除，需在客户端重新发起配对获取新 6 位确认码。
- **关闭顶部提示栏**：关闭目标 PC 顶部的新配对提示栏不会取消请求，直接进入 **设置 → 连接 → 授权管理** 仍可审批。
- **授权被撤销**：撤销后客户端不会在后台自动重发配对请求，需在客户端重新手动发起配对。

### 跨通道切换（LAN ↔ GATE）为什么还要重新配对？

- PC 桌面端与 Android 原生应用支持基于设备密钥的跨通道无感换证；请确认目标 PC 的 `~/.conflua/device.json` 未被删除或重置。
- 纯浏览器 / PWA 受同源安全策略与 HTTP 非安全上下文限制，不支持跨 LAN/GATE 共享设备密钥，属正常安全边界。

### 桌面端报隧道断开、TLS 证书失败或代理冲突

- 桌面端默认使用操作系统原生证书信任库验证 TLS（支持通过环境变量覆盖 CA）。
- 如果本机配置了失效或拦截 `wss://` 的 `HTTP_PROXY` / `HTTPS_PROXY`，桌面端出站隧道会在环境代理失败时尝试回退直连；如持续异常，请检查系统代理或公司网络对 WebSocket 的拦截，暂不使用时可在「设置 → 连接 → 网关」菜单中选择「停用」。

## 5. 应用内更新、归档恢复与数据库迁移

### 应用内更新检查失败或下载中断

- 桌面更新器已内置瞬时 SSL EOF 自动重试，并在下载、缓存复用与安装前严格校验 `.sha256`；若 GitHub API 访问受限或校验不匹配，可稍后重试或直接从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 手动下载覆盖。
- Android 应用内更新需允许「安装未知来源应用」权限；若本机同时装有 Debug 版（`cn.preflite.conflua.debug`），正式版更新只会覆盖正式版（`cn.preflite.conflua`）。

### 已归档频道无法恢复

- **`channel_directory_missing`**：独立 Git Worktree 频道对应的磁盘目录已被删除，需先在原路径恢复目录后再取消归档。
- **`channel_name_conflict`**：同项目已有同名活跃频道，在恢复弹窗或 CLI（`conflua channel unarchive <ID> --name 新名称`）中改名恢复即可。

### 跨版本升级设置与数据库迁移

- **旧版 `preferences.json`**：升级后读取配置时会自动忽略已废弃字段，不会重置你的偏好设置。
- **`remote_access.db` 升级与降级**：`remote_access.db` 通过 `PRAGMA user_version` 自动原子迁移旧版 `instance_id` 结构至 `server_device_id`。为防止数据损坏，**降级运行旧版 Conflua 会拒绝打开更高版本的数据库**。
- **PostgreSQL 迁移**：桌面打包版已随附 `psycopg` 驱动与迁移脚本；源码环境可运行 `make migrate` 或 `uv run python -m conflua.migrate` 手动核对表结构。
