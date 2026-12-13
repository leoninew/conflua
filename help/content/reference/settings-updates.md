# 设置、应用内更新与数据目录

这一页说明设置改在哪里生效、应用怎么自动更新，以及你的配置、日志和数据库存在电脑的什么位置。

## 本机设置 vs 客户端设置

![多端控制时的设置与数据隔离边界](../illustrations/conflua-settings-boundary-zh.png)

- **桌面端打开「设置」**：不管当前是在操作本机，还是在远程操控另一台电脑，改的永远是**手头这台电脑**的设置，不会改动远端电脑，也不会断开当前远程页面。
- **手机端打开齿轮设置**：只改外观、语言、自动朗读、默认配对名称和更新检查这些**手机本地偏好**，绝不会影响远端电脑。

桌面端设置分三块：
1. **常规**：外观主题、界面语言、自动朗读、你在频道里的显示名称，以及「关于与更新」。
2. **连接**：局域网网卡和端口（清空网卡即停用）、公网网关、已连接远端设备，以及「授权管理」。
3. **智能体（Agents）**：分别配置 Codex、Antigravity、Grok Build、Claude Code 的路径、权限、模型白名单和代理。

![桌面端「设置」侧栏三分组与「关于 / 发现新版本」更新界面](../illustrations/desktop-settings-general-zh.png)

## 应用内更新

桌面端和 Android App 都会在启动后静默检查 [GitHub Releases](https://github.com/leoninew/conflua/releases) 的最新正式版（会自动跳过草稿和预发布版本），有新版时在菜单和「关于」里提示，也可以随时手动点「检查更新」：

- **桌面端**：一键下载安装包并自动做完整性校验，下载完按提示重启即可替换更新（失败会自动回滚）。
- **Android**：下载新版签名 APK 并校验后拉起系统安装器覆盖升级；如果你手机上同时装了开发者调试版（`Conflua Debug`），正式版更新不会覆盖它。

## 配置、日志和数据在哪里

桌面应用的数据默认都放在用户主目录下的 `~/.conflua/`：

| 路径 | 存什么 | 使用注意 |
| --- | --- | --- |
| `~/.conflua/.env` | 端口、数据库地址、消息上限等高级配置 | 可参考仓库里的 `.env.example` |
| `~/.conflua/device.json` | 这台电脑的设备身份 | **别随意删除**，删了之后已配对的手机和其他电脑都要重新配对 |
| `~/.conflua/preferences.json` | 你的外观、语言和智能体设置 | 升级新版时会自动兼容旧配置，不会重置设置 |
| `~/.conflua/data/conflua.db` | 默认 SQLite 数据库（项目、频道、消息和任务） | 升级启动时自动迁移表结构 |
| `~/.conflua/data/remote_access.db` | 配对记录和已授权设备列表 | 升级自动迁移；**注意：升级后再降级运行旧版 Conflua，旧版会拒绝打开新版数据库** |
| `~/.conflua/logs/conflua.log` | 运行日志 | 遇到报错先看这里；发给别人排查前记得删掉个人路径和凭据 |

## 换用 PostgreSQL（可选）

如果你更习惯用 PostgreSQL，桌面打包版已经自带驱动和迁移脚本，在 `~/.conflua/.env` 写上连接串重启即可：

```bash
CONFLUA_DATABASE__URL=postgresql+psycopg://conflua@localhost/conflua
```

注意：换用 PostgreSQL 不会自动搬迁原来的 SQLite 数据，详细迁移步骤见仓库 `migrations/README.md`。
