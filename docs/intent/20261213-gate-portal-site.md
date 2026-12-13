# Intent / 意图：gate-portal-site

最后修改时间: 2026-12-13 19:56:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 当前公网中继站点 `https://conflua.preflite.cn` 由 Go Gate 提供服务，访问根路径 `/` 会直接返回 `web/dist/index.html`，前端检测到 Gate 模式且无 `device` 参数后自动跳往 `/connections`（空白设备列表）。外来访客首次打开站点无法了解 Conflua 产品定位、核心能力、下载方式和使用文档。
- 目标：按方案 A，在保留 `https://conflua.preflite.cn` 单域名、单容器与现有 Orbit 构建部署流水线的前提下，在 Gate 侧增加静态门户与同域文档路径分流：
  1. 访客直接打开 `https://conflua.preflite.cn/`（中文）与 `/en/`（英文）看到预渲染、SEO 友好、首屏直出的双语产品门户页，可直接跳转 Web 控制台（`/connections`）、同域双语手册（`/docs/`、`/docs/en/`）及 GitHub Releases 客户端下载。
  2. 现有所有远端接入链路（PC `/tunnel/v1`、扫码配对 `/remote/pair?device=...`、带 `?device=<id>` 的根路径直达、`/connections`、`/room/*`、`/channel/*`、`/client-settings`、`/api/*`、`/gate/*`、`/static/*`、`/sw.js`）保持 100% 兼容。
  3. 同步调整 Gate 门户模式下的 `manifest.webmanifest`（`start_url: "/connections"`），避免已安装/新安装 PWA 从主屏启动时误入宣传门户，同时保持本地/局域网模式 `web/public/manifest.webmanifest` 的 `start_url: "/"` 不受影响。

## Scope / 范围

- **本轮交付**：
  1. `gate/`：支持可选 `--portal-dir`（`CONFLUA_GATE_PORTAL_DIR`）与 `--docs-dir`（`CONFLUA_GATE_DOCS_DIR`），实现门户首页、`/en/`、`/portal/*`、`/docs/*`、SEO 静态文件及 Gate 专用 `manifest.webmanifest` 覆盖的分流，并为每个返回 HTML 独立计算严格 CSP 内联脚本 SHA-256 哈希。
  2. `portal/`：独立、零外部依赖的静态双语门户工程与构建脚本（`portal/scripts/build.mjs`），复用仓库内真实双语截图、架构图与品牌图标，生成 `portal/dist/`（包含中英门户、独立 CSS/JS、图片、Gate PWA manifest、`robots.txt`、`sitemap.xml`）。
  3. `help/`：支持通过环境变量 `VITEPRESS_BASE` 切换构建前缀（默认仍为 `/conflua/`，不破坏 GitHub Pages 与 `make doc`；Gate 镜像构建时传 `VITEPRESS_BASE=/docs/`）。
  4. `gate/Dockerfile`、`gate/Dockerfile.cn`、`Makefile`、`.gitignore`：将门户与同域文档编译阶段合入 Gate 容器镜像，通过现有 Orbit 构建流水线自动发布。
  5. 完整单元测试、构建校验与本地实跑 Gate + 浏览器双语/移动端视觉验收记录（`docs/verification/20261213-gate-portal-site.md`）。
- **边界（本轮不做）**：
  - 不拆分新域名、不修改 Orbit 服务路由/TLS/基础设施配置。
  - 不改动 PC 隧道协议、设备配对认证协议与本地桌面端 `web/` 路由逻辑。
  - 本次文档与代码完成后待 `pomelo-orbit-mcp` 挂载完毕再触发 Orbit 线上构建部署。

## Acceptance criteria / 验收标准

- A01：未配置 `--portal-dir` / `--docs-dir` 时，Gate 静态托管行为与原有测试 100% 一致（向后兼容自托管场景）。
- A02：配置 `--portal-dir` 后，访问 `/`（无 `?device=`）返回中文门户 HTML，访问 `/en/` 返回英文门户 HTML（`/en` 重定向到 `/en/`），`/portal/*` 提供门户样式、脚本与配图且缺失资源返回 404（不回退 SPA）；支持中英切换、深浅主题切换、真实产品视图切换与大图预览，所有响应带严格 CSP（`script-src` 无 `'unsafe-inline'`、`frame-ancestors 'none'`）。
- A03：配置 `--portal-dir` 后，访问 `/?device=<id>`、`/connections`、`/remote`、`/remote/pair?device=<id>`、`/room/*`、`/channel/*`、`/client-settings`、`/static/*`、`/sw.js` 均照旧交给 Web App SPA；`/manifest.webmanifest` 与 `/static/manifest.webmanifest` 返回 `start_url: "/connections"`，而 `web/public/manifest.webmanifest` 保持 `start_url: "/"`。
- A04：配置 `--docs-dir` 后，`/docs` 重定向至 `/docs/`，`/docs/` 与 `/docs/en/` 正常提供 VitePress 双语文档（含 Mermaid 图表页，浏览器控制台零 CSP/加载错误），`/docs/` 下不存在的路径返回 404 且不回退到 Web App SPA；原 `help/` 默认构建（`/conflua/`）与 GitHub Pages 工作流保持不变。
- A05：`gate/Dockerfile` 与 `gate/Dockerfile.cn` 完整集成 `portal`、`docs`、`web`、`gate` 构建产物并在 `CMD` 中启用 `--portal-dir` 与 `--docs-dir`；Go 测试、Web 测试、Help 构建与本地运行 Gate 实测全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更由当前单执行者（`产品`）连续实施，使用单一总计划 + Conflua 频道任务（父任务 + 4 个有序子任务 DAG）跟踪进度，无需跨成员拆分独立任务文档。

## Questions and decisions / 未决问题与决定

- **方案选择**：用户在频道 `0SEP551E000Z3` `messageSeq: 70` 明确拍板采用 **方案 A**（Gate 同域静态分流，包含双语门户与同域 `/docs/` 文档）。
- **PWA 启动入口处理**：保留 `web/public/manifest.webmanifest` 为 `start_url: "/"`（确保本地与局域网模式无回归），在 `portal/dist/manifest.webmanifest` 提供 `start_url: "/connections"` 覆盖，并在门户前端脚本中对已安装 PWA 的 `display-mode: standalone` 从 `/` 自动跳转 `/connections`（保留 `?portal=1` 可强制看门户）。

## Risks and review / 风险与审查记录

- **风险**：VitePress 生成 HTML 的内联脚本需通过 Gate 严格 CSP 哈希放行，且需验证 Mermaid 动态 SVG 渲染在无 `'unsafe-inline'` 脚本策略下零报错。
- **授权来源**：用户于 Conflua 频道 `0SEP551E000Z3` `messageSeq: 63` 提出 Gate 站点添加门户需求，于 `messageSeq: 70` 明确授权按 `$conflua:specflow` 记录任务并实现方案 A。
