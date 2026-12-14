# Verification / 验证：gate-portal-site

最后修改时间: 2026-12-13 21:30:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 变更严格对齐 `docs/intent/20261213-gate-portal-site.md` 与 `docs/plan/20261213-gate-portal-site.md`（方案 A，Gate 同域静态门户与 `/docs/` 文档分流），未触碰 PC 隧道协议、配对认证协议与本地桌面端 `web/public/manifest.webmanifest`。
- 实际变更文件：
  - Gate 路由与配置：`gate/internal/config/config.go`、`gate/internal/config/config_test.go`、`gate/cmd/gate/main.go`、`gate/internal/server/server.go`、`gate/internal/static/static.go`、`gate/internal/static/static_test.go`
  - 独立双语门户：`portal/scripts/build.mjs`、`portal/src/index.zh.html`、`portal/src/index.en.html`、`portal/src/portal.css`、`portal/src/portal.js`、`portal/src/images/portal-hero-zh.png`、`portal/src/images/portal-hero-en.png`、`portal/src/images/portal-dag-zh.png`、`portal/src/images/portal-dag-en.png`、`portal/src/manifest.webmanifest`、`portal/src/robots.txt`、`portal/src/sitemap.xml`
  - Gate 运维配置扩展：`CONFLUA_GATE_MAX_INSTANCES` / `--max-instances`（默认 128），并同步在 Orbit 组件声明 `${CONFLUA_GATE_MAX_INSTANCES}`、服务环境设为 `256`
  - 文档与容器构建：`help/.vitepress/config.mts`、`gate/Dockerfile`、`gate/Dockerfile.cn`、`Makefile`
  - SpecFlow 记录：`docs/intent/20261213-gate-portal-site.md`、`docs/plan/20261213-gate-portal-site.md`、`docs/verification/20261213-gate-portal-site.md`
- 浏览器视觉复核与用户反馈后当场完成的优化：
  - 首轮全页截图发现 `#panel-arch-overview` 默认架构图因 `loading="lazy"` 在未滚动时未提前加载且触发 DevTools 维度提示；改为 `decoding="async"` 并优化中文主标题宽度与内联 `<code>` 样式后复测，全页图完整显示且控制台零错误、零提示。
  - 按用户反馈精简页脚声明，将首页产品舞台收口为 2 个核心视图（「多智能体频道 / Agent Team Channel」与「任务依赖图 / Task DAG」），在 `ardot-local` 重新构图并导出 4 张 2x 视网膜级双语配图（首图右侧还原真实的「详情 | 队列」面板，任务图采用「任务列表在上、分组 DAG 在下、右侧任务详情」去噪双语排版）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `TestStaticServingSPARefresh404MissingAssetAndStrictCSP` 与 `TestPWAStaticHeaders` 未传 `PortalDir`/`DocsDir`，全量通过；原有默认行为 100% 保持。 |
| A02 | 通过 | `TestPortalAndDocsRoutingPreservesSPAAndPerFileCSP` 验证 `/`、`/en` (`301 -> /en/`)、`/en/`、`/portal/*`、缺失资源 `404`、`/robots.txt`、`/sitemap.xml` 及按 HTML 独立计算的 SHA-256 CSP；本地实跑 `build/gate.exe` + Chrome DevTools 实测中英页面、浅色/深色主题、4 标签舞台切换、架构图切换、灯箱放大与移动端（无横向滚动条），控制台零报错。 |
| A03 | 通过 | 单测与本地实跑 Gate 验证 `/?device=pc-test-01`、`/connections`、`/remote/pair?device=...`、`/room/*`、`/channel/*`、`/client-settings` 均继续返回 Web App SPA；`/manifest.webmanifest` 与 `/static/manifest.webmanifest` 返回 `start_url: "/connections"`，而 `web/public/manifest.webmanifest` 保持 `start_url: "/"` 未修改。 |
| A04 | 通过 | `VITEPRESS_BASE=/docs/ corepack pnpm build` 构建成功（11.44s）；本地 Gate 实测 `/docs` → `301 /docs/`、`/docs/`、`/docs/en/`、缺失页返回自定义 `404.html`（HTTP 404）；Chrome DevTools 访问 `/docs/collaboration/messages-terminal.html` 验证 Mermaid `stateDiagram-v2` 正常渲染为 SVG（`654×145`）且控制台零 CSP 报错；默认 `corepack pnpm build`（`/conflua/`）同样通过（11.37s）。 |
| A05 | 通过 | `gate/Dockerfile` 与 `gate/Dockerfile.cn` 均已加入 `docs-build`、`portal-build` 阶段并在 `CMD` 启用 `--portal-dir /srv/conflua/portal --docs-dir /srv/conflua/docs`；`.dockerignore` 核对无误（未排除 `portal/`、`help/`）；本地 Go / Portal / Help / Web 测试与构建全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd gate && go test ./... && go vet ./...` | 通过（8/8 package 全绿，含新增门户/文档分流、Per-HTML CSP 与配置环境变量单测） |
| `node portal/scripts/build.mjs` | 通过（输出 `portal/dist`，含 13 张配图、中英门户 HTML、CSS/JS、Gate manifest 与 SEO 文件） |
| `VITEPRESS_BASE=/docs/ corepack pnpm build`（`help/`） | 通过（11.44s，0 报错） |
| `corepack pnpm build`（`help/` 默认 `/conflua/`） | 通过（11.37s，0 报错） |
| `cd web && corepack pnpm test -- --run && corepack pnpm typecheck` | 通过（102 测试文件 / 781 用例全过，`vue-tsc --build` 0 报错） |
| 本地启动 `build/gate.exe`（`127.0.0.1:18443`）+ Chrome DevTools 实测 | 通过（`/`、`/en/`、`/docs/collaboration/messages-terminal.html` 控制台 0 error / 0 warning / 0 CSP 报错；Mermaid SVG `654×145` 正常渲染；移动端无横向溢出；测试完毕已关闭浏览器标签并停止临时进程） |
| `docker build -f gate/Dockerfile.cn` / Orbit 线上构建部署 | 未运行（待用户确认提交推送且当前会话挂载 `pomelo-orbit-mcp` 后按 `$orbit-build-deploy` 执行） |

## Risks and conclusion / 风险与结论

- **结论**：方案 A 代码实现、自动化单测、双前缀文档构建、本地 Gate 实跑与 Chrome DevTools 双语/深浅色/移动端/Mermaid CSP 视觉验收全部通过，具备提交与后续通过 Orbit 发布到 `https://conflua.preflite.cn` 的条件。
- **剩余事项**：
  1. 尚未提交与推送 Git（待用户确认后提交）。
  2. 待 `pomelo-orbit-mcp` 注册到 `agy` 并重启会话后，即可按 `$orbit-build-deploy` 一次将门户网站与同域 `/docs/` 发布上线。
- **建议提交信息**：
  ```text
  feat(gate,portal): add bilingual portal and /docs hosting

  - Support optional --portal-dir and --docs-dir routing with per-HTML strict CSP in Go Gate
  - Add zero-dependency bilingual static portal reusing real desktop, mobile, and architecture visuals
  - Override Gate PWA manifest start_url to /connections while keeping local manifest intact
  - Allow VitePress help base override via VITEPRESS_BASE and integrate portal/docs into Gate Dockerfiles
  - Record SpecFlow intent, plan, and verification artifacts
  ```
