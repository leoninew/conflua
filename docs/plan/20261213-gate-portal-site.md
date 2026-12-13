# Plan / 计划：gate-portal-site

最后修改时间: 2026-12-13 19:56:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261213-gate-portal-site.md`（`Accepted`）
- 验收编号：`A01`、`A02`、`A03`、`A04`、`A05`

## Technical decisions / 技术设计与决策

### 1. Gate 配置与路由分流契约
- **配置扩展**（`gate/internal/config/config.go`、`gate/cmd/gate/main.go`）：
  - `Config` 新增可选字段 `PortalDir string`（JSON `portalDir`，CLI `--portal-dir`，环境变量 `CONFLUA_GATE_PORTAL_DIR`，默认 `""`）与 `DocsDir string`（JSON `docsDir`，CLI `--docs-dir`，环境变量 `CONFLUA_GATE_DOCS_DIR`，默认 `""`）。
  - 保留 `static.NewHandler(staticDir)` 签名兼容旧调用与单测，新增 `static.NewHandlerWithOptions(static.Options{StaticDir, PortalDir, DocsDir})` 供 `server.New` 与新测试使用。
- **路由优先级**（位于 `server.go` 的 `/tunnel/v1`、`/gate/*`、`/api/*` 之后，全由 `static.Handler` 统一处理并施加安全头与路径穿越校验）：
  1. **同域文档（仅 `DocsDir != ""`）**：
     - `/docs` → `301` 跳转 `/docs/`。
     - `/docs/*` → 映射至 `DocsDir` 相对路径：目录自动查找 `index.html`（无尾斜杠且目录存在则 `301` 补斜杠，如 `/docs/en` → `/docs/en/`）；命中静态资源按类型设置缓存（`/docs/assets/*` 为 `immutable`，HTML 为 `no-cache`）；未命中则返回 `404`（若存在 `DocsDir/404.html` 则输出其内容，绝不回退 Web App `index.html`）。
  2. **双语门户（仅 `PortalDir != ""`）**：
     - `/` 且**不带 `?device=`** → `PortalDir/index.html`（`no-cache`）。
     - `/en` → `301` 跳转 `/en/`；`/en/` → `PortalDir/en/index.html`（`no-cache`）。
     - `/portal/*` → `PortalDir/portal/*` 静态文件，缺失返回 `404`。
     - `/robots.txt`、`/sitemap.xml` → 若 `PortalDir` 存在则直接返回。
     - `/manifest.webmanifest`、`/static/manifest.webmanifest` → 若 `PortalDir/manifest.webmanifest` 存在则返回该覆盖文件（`start_url: "/connections"`），否则回退 `StaticDir/manifest.webmanifest`。
  3. **Web App SPA（始终兜底）**：
     - `/?device=<id>`、`/connections`、`/remote*`、`/room/*`、`/channel/*`、`/client-settings`、`/preferences`、`/static/*`、`/sw.js` 等全部沿用原有逻辑，由 `StaticDir` 提供服务。
- **按 HTML 文件独立计算严格 CSP**（`gate/internal/static/static.go`）：
  - 将原先单文件 `cachedCSP` 升级为按 `filePath` 缓存的 `map[string]cachedCSPEntry`（以 `ModTime` + `Size` 做缓存键）。
  - 返回任意 HTML 文件时，提取该 HTML 内所有无 `src` 属性的 `<script>` 正文计算 SHA-256，拼接到 `script-src 'self' ...` 中，确保门户、VitePress 文档与 Web App 均无 `'unsafe-inline'` 脚本策略且各自内联初始化脚本可正常执行。

### 2. 双语门户视觉与交互设计（独立 `portal/` 工程）
- **定位与调性**：面向开发者的克制技术编辑风（与 Conflua 桌面端 token 体系同源），无夸张渐变卡片堆砌、无虚假指标、文案讲人话。
- **色彩系统**：
  - 浅色：`#F5F7FB` 画布、`#FFFFFF` 表面、`#0F172A` 主墨色、`#475569` 次文字、`#2563EB` Conflua 钴蓝、`#DCE3EE` 细线边框。
  - 深色：`#0F1217` 画布、`#171C24` 表面、`#F1F5F9` 主文字、`#94A3B8` 次文字、`#3B82F6` 主蓝、`#263040` 边框。
- **结构与单一视觉焦点**：
  - 顶栏：品牌标识 + 导航（使用手册 `/docs/` 或 `/docs/en/`、架构与安全、GitHub）+ 语言切换（`/` ↔ `/en/`）+ 主题切换 + 主操作按钮「打开控制台 / Open Console」（`/connections`）。
  - Hero 核心焦点：清晰定位标题 + 3 个行动入口（打开 Web 控制台、下载客户端、阅读使用手册）+ **交互式真实工作台舞台**（4 个标签切换真实双语截图：桌面协作台 / 任务依赖图 DAG / 多 PC 切换 / Android 手机端，点击图片支持灯箱放大）。
  - 核心能力（三行细线编辑排版）：四类智能体同台协作、多台电脑互联且代码留在本地、手机随时接管进度。
  - 架构与零端口安全（`#architecture`）：文字说明反向隧道与显式配对，右侧双标签切换「全景架构图」与「设备配对流程」实图。
  - 3 步快速开始（真实顺序编号 1 / 2 / 3）+ 简洁页脚（含 Apache-2.0 声明与文档/下载/自建 Gate 链接）。
- **零外部依赖与构建复用**：
  - `portal/scripts/build.mjs` 使用 Node.js 内置模块生成 `portal/dist/`，从 `help/content/illustrations/` 与 `web/public/conflua.png` 复制所用图片（不向 git 提交重复二进制大图），输出中英页面、样式、脚本、Gate 专用 `manifest.webmanifest`、`robots.txt`、`sitemap.xml`。
  - 前端脚本（`/portal/portal.js`）负责：独立 PWA 启动检测（`standalone` 模式下访问 `/` 且无 `?portal=1` 自动跳 `/connections`）、主题持久化与切换、产品舞台标签切换（含键盘左右键）、架构图切换与灯箱大图预览。

### 3. `help/` 同域文档前缀适配与容器构建
- `help/.vitepress/config.mts` 将 `base` 改为 `process.env.VITEPRESS_BASE || '/conflua/'`（自动确保首尾斜杠）。
- `gate/Dockerfile` 与 `gate/Dockerfile.cn` 新增 `docs-build`（构建 `VITEPRESS_BASE=/docs/`）与 `portal-build`（运行 `node portal/scripts/build.mjs`）阶段，复制到 `/srv/conflua/portal` 与 `/srv/conflua/docs`，并更新 `CMD` 传入 `--portal-dir /srv/conflua/portal --docs-dir /srv/conflua/docs`。
- `Makefile` 新增 `portal-build` 目标方便本地一键构建与自测；`.gitignore` 忽略 `portal/dist/`。

## Implementation steps / 实施步骤

1. **T1（文档与频道任务）**：补齐 `docs/intent/20261213-gate-portal-site.md`、`docs/plan/20261213-gate-portal-site.md`，在频道 `0SEP551E000Z3` 创建父任务与 T1–T4 子任务。
2. **T2（Gate 分流与配置）**：修改 `gate/internal/config/config.go`、`gate/cmd/gate/main.go`、`gate/internal/server/server.go`、`gate/internal/static/static.go`，补充覆盖 A01–A04 的单元测试（`gate/internal/static/static_test.go`、`gate/internal/config/config_test.go`）。
3. **T3（双语门户与文档适配）**：修改 `help/.vitepress/config.mts`，编写 `portal/` 源码与 `portal/scripts/build.mjs`，更新 `.gitignore` 与 `Makefile`。
4. **T4（容器构建、全量测试与浏览器视觉验收）**：更新 `gate/Dockerfile` 与 `gate/Dockerfile.cn`，运行 Go / Web / Help / Portal 构建与测试，本地启动 `gate serve` 配合 Chrome DevTools MCP 实地检查 `/`、`/en/`、`/docs/`、`/docs/collaboration/messages-terminal.html`（Mermaid）、`/connections`、`/manifest.webmanifest` 与移动端布局，确认零控制台/CSP 报错，填写 `docs/verification/20261213-gate-portal-site.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`D:\SourceCodes\mywork\conflua`，主责与执行：`产品`（`0SGZFEVAC03Q8`）
- 阶段授权：用户于频道 `0SEP551E000Z3` `messageSeq: 70` 授权按 SpecFlow 记录任务并实施 **方案 A**。
- 动态任务状态维护在 Conflua 频道 `0SEP551E000Z3` 任务面板（父任务 + 4 个子任务）。

## Checks and review / 检查与审查记录

- 计划检查入口：
  - `cd gate && go test -race ./... && go vet ./...`
  - `node portal/scripts/build.mjs`
  - `cd help && corepack pnpm build` 与 `VITEPRESS_BASE=/docs/ corepack pnpm build`
  - `cd web && corepack pnpm test -- --run && corepack pnpm typecheck`
  - 本地启动 `gate serve --allow-insecure-http --listen 127.0.0.1:<port> --static-dir web/dist --portal-dir portal/dist --docs-dir help/.vitepress/dist` 实测响应头、路由分流与浏览器双语/深浅色/移动端视觉验收。
