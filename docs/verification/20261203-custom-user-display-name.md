# 自定义用户显示名验收记录

频道任务 T4，验收对象为 2026-12-03 的共享 `develop@5c6280c` 加 T01/T02 工作区变更。

## 隔离环境

- Windows x64，Python 3.12.12，uv 0.12.5，Node 24.22.2，`web/` 通过 Corepack 解析出的 pnpm 为 10.34.9。项目虚拟环境可导入 PyInstaller 和 pywebview。
- 临时根 `%TEMP%/conflua-t03-ccngpln9`。`dev/` 作开发工作目录，含项目默认配置副本；`home/` 作子进程的 `USERPROFILE`。两份旧版 `preferences.json` 均只有 `language`、`theme`，分别设置成 `en/dark` 和 `zh-CN/dark`，可用于辨别串读与覆盖。
- 临时库 `dev/data/conflua.db` 已迁移到 `sqlite_task_timing_20261203`。房间 `0SDS4SYGR007Y`、频道 `0SDS4SYGR007Z` 各有一份。测试人类 ID 为 `0SDS4SYGR0080`，模拟 Agent ID 为 `0SDS4SYQW01BB`，仅绑定测试会话 ID。两条消息通过应用入口写入，序号 2 引用 1，正文含字面 `@用户`。任务序号 1 的负责人与创建人均为测试人类，创建人由样本显式设置。
- Chrome 158.0.8127.38 已用独立 `browser/` 配置目录启动并关闭，视口 1366 × 900。产品页面验收复用此目录和临时库。

## 路径、接口与界面

| 验收项 | 实跑结果 |
| --- | --- |
| A01 双模式 | `load_settings()` 与 `load_app_settings()` 各自加载旧文件，初值均为 `""`。在 dev 保存 `Delta 😀`、在 app 保存 `App T03`，逐次比较另一份文件的字节。重建两个 service 后读回各自名称、原语言和 `dark` 主题。 |
| A02 偏好契约 | 临时 HTTP 服务接收两端空白包裹的 80 个 😀。81 个码点、null、NUL、首尾 CR 或 LF 均返回 422。仅更新主题保留原名。应用 Client、真实 CLI 子进程与带测试会话的 stdio MCP 均分别设置和清空，逐次 GET 读回。 |
| A03 展示 | Chrome 打开生产包 `/static/channel/0SDS4SYGR007Z`，在设置中保存 `星河 T03 😀`。返回后核对侧栏、历史消息作者、回复接收人及引用头、消息详情发送人、任务列表负责人和详情中负责人/创建人。指派下拉显示新名称。清空后回退 `User`，切换简体中文后显示 `用户`。同一页面上下文标记保持到最后一步。截图位于临时根 `evidence/messages.png`。 |
| A04 身份与正文 | Chrome 经选择器发消息与指派任务，实际 POST 分别包含模拟 Agent ID 和固定人类 ID。查询 SQLite 与频道 snapshot 确认成员名为 `用户`，首两条正文为 `历史正文 @用户`、`回复原文 @用户`。配置显示名后从测试库领取投递，实际组装出 `sender:用户（0SDS4SYGR0080） recipient:T03Probe（0SDS4SYQW01BB）`。 |

## 构建与全量门禁

- `web/` 中执行 `corepack.cmd pnpm build` 成功，Vite 构建 3022 个模块，提示主 JS chunk 超过 500 kB。
- 最终 Web 资源为 `index-H-KPXbm1.js` 和 `index-DLRSiE7f.css`。在此构建上复验 Chrome 冒烟，并用 `packaging/conflua.spec` 构建 Windows x64 包，`--distpath` 与 `--workpath` 指向临时根。项目 `scripts/binary.py` 生成 `final-binary/dist/conflua-0.105.0-windows-x64.zip`（41,306,450 字节），`scripts/binary.py --smoke` 的包内 CLI 和 stdio MCP 均通过。隔离 HTTP 服务已关闭。

| A05 全量门禁 | 结果 |
| --- | --- |
| 仓库根 `uv run --locked --no-sync mypy src tests`、`mypy migrations` | 337 个源码与测试文件、8 个迁移文件均通过 |
| 仓库根 `uv run --locked --no-sync ruff check .`、`ruff format --check .` | 静态检查通过，733 个文件格式通过 |
| 仓库根 `uv run --locked --no-sync pytest` | 767 项通过，48.02 秒，含 `test_schema_alignment.py` |
| `web/` 中 `corepack.cmd pnpm run typecheck`、`lint`、`format` | Vue 类型、ESLint 和 Prettier 检查均通过 |
| `web/` 中 `corepack.cmd pnpm run test` | Vitest 57 个测试文件、429 项通过，6.99 秒 |
