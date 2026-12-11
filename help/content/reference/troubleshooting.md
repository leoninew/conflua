# 常见问题

首次使用可查看[桌面版入口](./cli.md#desktop-entry)和 [MCP 配置](./mcp.md)。

## Codex 与共享 daemon

先试原来的 Codex 会话。`codex --version` 能打印版本，只说明终端找得到程序。用 `codex login status` 看登录状态，按提示登录，再发一条简短请求。原会话自己都答不了时，先处理凭据或网络问题，再回聊天室试。

Conflua 默认通过 `codex app-server proxy` 连接共享 daemon。没有运行时，可用支持该子命令的 Codex 执行 `codex app-server daemon start`，再用 `codex app-server daemon version` 查看运行状态。随后在同一个 daemon 中打开需要加入的 Codex 会话。仅启动 daemon 不会自动加载所有旧会话；Conflua 的「刷新会话」能看到会话可用，才可以继续添加成员。

从 Finder 启动应用后如果找不到 Codex，在「设置」中填写 Codex 可执行文件的绝对路径。

## 配置和日志在哪里

桌面配置读 `~/.conflua/.env`，应用日志在 `~/.conflua/logs/conflua.log`，数据默认在 `~/.conflua/data/`。`~` 代表当前桌面用户的主目录。先看最近一次启动或该消息发送时间附近的日志；共享诊断前移除账号、路径、消息正文和凭据。

桌面应用会在首选端口被占用时尝试其他回环端口。可在应用日志中核对实际端口，也可在 `~/.conflua/.env` 中设置首选端口 `CONFLUA_SERVER__PORT` 后重启。若 CLI 或 MCP 显式配置了服务地址，需使用应用实际监听的端口。

## 应用启动失败或窗口未打开

查看错误提示及日志，核对运行环境和包是否完整。提示端口冲突时，换用空闲端口。见[桌面版入口](./cli.md#desktop-entry)。恢复后应用应能打开并显示聊天室列表，CLI 能连接同一实例。

## Codex 未认证或原会话失败

检查 `codex login status`，按当前客户端提示完成认证，再回原会话试一轮简短请求，确认能收到模型回复。

## daemon 不可用或会话显示「未接入」

核对共享 daemon 正在运行，桌面应用能找到 Codex，且会话在同一 daemon 中打开并使用该频道的工作目录。点击「刷新会话」，确认能选到正确会话。

## 发出去的消息一直没回音

在原消息的「查看详情」里找被点名的成员。显示「已接收」后仍没有回信，就在成员终端查看活动。如果它只在会话里回答，请它把答案发给频道里的「用户」。确认频道里出现该成员署名的新消息，且正文回答了请求。其他状态见[进阶操作 · 消息](../guide/advanced.md#消息)。

## 已归档频道无法恢复

- **工作目录缺失（`channel_directory_missing`）**：如果归档的是独立 Git worktree 频道且磁盘目录已被删除，需先在原位置恢复对应 worktree 目录，再执行「恢复频道」。
- **频道名称冲突（`channel_name_conflict`）**：当前已有活跃频道占用该名称时，请在恢复对话框或 CLI（`conflua channel unarchive CHANNEL_ID --name 新名称`）中更换新名称。

## 数据库连接或迁移失败

- 默认使用 SQLite（`~/.conflua/data/conflua.db`），启动服务时自动执行数据库迁移。
- 切换为单实例 PostgreSQL 时，可在配置中设置 `CONFLUA_DATABASE__URL`（例如 `postgresql+psycopg://conflua@localhost/conflua`）；源码开发下也可手动执行 `make migrate` 或 `uv run python -m conflua.migrate` 检查表结构迁移。

## 远程访问连接异常或设备授权失效

- **「设置 → 连接」里看不到「局域网」或「已授权设备」卡片**：桌面应用（pywebview）默认启用并展示；若使用纯 Web 服务模式（`conflua serve`），检查 `~/.conflua/.env` 或服务环境中是否已设置 `CONFLUA_REMOTE_ACCESS__VISIBLE=true` 并重启服务。
- **桌面端持续报远程隧道连接中断或 TLS 握手重置**：核对本机是否启用了 `HTTP_PROXY` / `HTTPS_PROXY` 或系统代理拦截了 `wss://` 隧道流量，并确认配置的远程 Gate 地址有效且网络可达；若暂不使用公网远程访问，可在「设置 → 连接 → 网关」的当前网关操作菜单中选择「停用」。
- **配对请求过期或无法批准**：配对请求有效时间上限为 3 分钟（180 秒），超过后会自动过期并从目标设备待审批列表清除，需在移动端重新发起配对并核对新的 6 位确认码。若只是关闭了目标设备顶部配对提示栏，原请求不会被取消，可在「设置 → 连接 → 已授权设备」继续审批。
- **移动端提示设备离线或授权被撤销**：确认目标设备处于开机联网状态且对应局域网监听或公网中继隧道处于就绪状态；若在目标设备撤销了设备授权，移动端需重新发起配对并批准 6 位确认码。更多步骤见[远程访问与移动端](../guide/remote-access.md)。
