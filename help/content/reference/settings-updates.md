# 设置、应用内更新与数据目录

本页说明 Conflua 的设置分组边界、基于 GitHub Releases 的应用内更新机制，以及本机配置、日志与数据库的存放位置和升级迁移规则。

## 本机设置 vs 客户端设置

Conflua 严格区分**宿主机系统设置**与**客户端本地设置**：

| 端与场景 | 设置入口 | 生效范围 |
| --- | --- | --- |
| **桌面端（本地或控制远端 PC 时）** | 右上角菜单 → 「设置」 | **始终作用于本机 PC**（不会改动被控远端 PC 的设置，也不会断开当前远端工作区） |
| **Android 原生应用** | 顶栏齿轮 → 本地「客户端设置」 | **仅作用于当前手机本地**（跨设备/通道持久生效，绝不写回远端 PC） |
| **移动 Web / PWA** | 顶栏齿轮 → `/client-settings` | **仅作用于当前浏览器来源本地**（屏蔽远端 `/preferences` 访问） |

### 桌面端设置三大分组

1. **常规**：外观主题（亮色 / 暗色 / 跟随系统）、界面语言（简体中文 / English）、自动朗读开关、个人显示名称（修改时间线中固定人类成员的展示名，留空恢复默认），以及「关于与更新」。
2. **连接**：本机局域网（LAN）网卡与监听端口选择（清空网卡即停用）、公网网关（GATE）管理与启用、已连接远端设备管理，以及「授权管理」（审批/查看/一键撤销外部设备）。
3. **智能体（Agents）**：分别配置 Codex、Antigravity、Grok Build、Claude Code 的可执行文件路径、权限策略、可用模型白名单与独立 `HTTPS_PROXY`。

> **[配图占位 · FIG-12]**：桌面端「设置」侧栏三分组与「关于 / 检查更新」界面。

## 应用内更新与 SHA-256 校验

桌面端与 Android 原生应用均内置基于 [GitHub Releases](https://github.com/leoninew/conflua/releases) 的应用内更新机制：

- **静默检查与手动检查**：应用启动后会在后台静默查询最新正式 Release（自动忽略草稿 `draft` 与预发布 `prerelease`），发现新版本时在应用菜单与「设置 → 常规 / 关于」中展示新版本号与更新说明；也可随时手动点击「检查更新」。
- **桌面端就地更新**：点击更新后自动下载对应平台压缩包，并在下载、缓存复用与安装前严格核验 `.sha256` 校验和，通过临时目录分阶段替换并保留失败回滚能力；下载完成后按提示重启即可生效。网络出现瞬时 SSL EOF 抖动时会自动重试。
- **Android 覆盖升级**：点击更新后将最新签名 APK 下载至应用私有缓存，校验 SHA-256、包名（`cn.preflite.conflua`）与 `versionCode`，引导开启「安装未知来源应用」权限并通过系统安装器覆盖升级。开发者 Debug 构建（包名 `cn.preflite.conflua.debug`）独立共存，不会被正式版覆盖。
- **系统原生证书信任库**：桌面端更新检查、出站隧道、远端设备代理及 HTTPS 客户端请求默认使用 Windows / macOS 系统原生证书信任库（同时保留环境变量 CA 覆盖能力）。

## 本机数据目录与文件布局

桌面应用与默认服务的数据位于当前用户主目录下的 `~/.conflua/`（源码开发模式下可通过 `.env` 中的 `CONFLUA_DATA__DIRECTORY` 与 `CONFLUA_DATABASE__URL` 自定义）：

| 路径 | 用途 | 升级与备份说明 |
| --- | --- | --- |
| `~/.conflua/.env` | 服务端与运行参数覆盖（端口、数据库地址、超时与大小上限等） | 参考仓库根目录 `.env.example` |
| `~/.conflua/device.json` | 本机持久化设备身份（`deviceId`、`deviceSecret`、ECDSA P-256 密钥对，POSIX `0600`） | 与偏好解耦；**勿随意删除**，否则已配对设备需重新配对 |
| `~/.conflua/preferences.json` | 本机用户偏好与各 Agent 运行时配置（缩进 JSON） | 跨版本升级读取时自动忽略历史废弃字段，不重置现有设置 |
| `~/.conflua/data/conflua.db` | 默认 SQLite 主数据库（项目、频道、成员、消息、任务与投递记录） | 服务启动自动执行 Alembic 迁移 |
| `~/.conflua/data/remote_access.db` | 远程访问配对、设备信任与授权记录数据库 | 基于 `PRAGMA user_version` 自动原子升级；为防数据损坏，旧版程序会拒绝打开更高版本的库 |
| `~/.conflua/logs/conflua.log` | 应用运行日志 | 排查启动、投递与隧道问题时优先查看；分享前请脱敏路径与凭据 |

## 切换为 PostgreSQL（可选）

单实例服务端除默认 SQLite 外也支持 PostgreSQL。桌面打包版已随附 PostgreSQL 驱动（`psycopg`）与迁移脚本，在 `~/.conflua/.env` 中配置 `CONFLUA_DATABASE__URL` 即可启用：

```bash
CONFLUA_DATABASE__URL=postgresql+psycopg://conflua@localhost/conflua
```

注意：切换数据库后端不会自动搬迁原有 SQLite 数据；详细迁移指引见仓库 `migrations/README.md`。
