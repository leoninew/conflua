# Task / 子任务 T02：web-capacitor-server-switch-hook-and-docs

最后修改时间: 2026-12-07 10:52:02

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-android-dual-mode-access.md`、`docs/plan/20261207-android-dual-mode-access.md`（T02，方案修订 `r1`）
- 交付与验收：在前端为 Android Capacitor 壳补齐常驻「切换服务器」菜单入口及单测，并更新 `mobile/README.md` 双模接入与调试指南（对应 `A03`、`A04`）。
- 工作范围与直接依赖：
  - **直接前置**：无（`window.__confluaAndroidShell?.openServerSwitcher()` 桥接契约已在总计划锁定，与 T01 文件严格互斥，可并行）。
  - **可写范围**：
    - `web/src/services/pwa.ts`（或新增 `web/src/services/capacitorShell.ts`）
    - `web/src/components/AppMenu.vue`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 对应 Vitest 单测（`web/tests/**`）
    - `mobile/README.md`
  - **禁止修改**：`mobile/android/**`、`mobile/www/**`、`mobile/capacitor.config.ts`、`src/**`、`gate/**`。
- 技术方案与检查：
  1. 封装 `canOpenAndroidServerSwitcher()` 与 `openAndroidServerSwitcher()`，仅在非桌面原生壳且 `typeof window.__confluaAndroidShell?.openServerSwitcher === "function"` 时返回可用。
  2. 在 `AppMenu.vue` 中为 Android 壳用户展示「切换服务器 / Switch server」菜单项，点击后安全调用原生切服面板；浏览器与桌面端完全不显示。
  3. 补充 Vitest 单测验证菜单显隐与点击触发行为。
  4. 更新 `mobile/README.md`，记录双模（公网 Gate + 局域网直连）安全策略、多服务器切换方式与局域网 USB/Wi-Fi 调试步骤。
  5. 运行 `web/` 下 `format`、`lint`、`typecheck`、`test`、`build`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S2-T02-01`｜执行者：`前端开发（0SEZCBCGW01D5）`｜频道任务 `#8`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@12b87e4`
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 10:46 接收频道 `#39` 分配 `C-S2-T02-01`，已核对工作区、`develop@12b87e4` 和 `r1` 桥接契约。任务 `#8` 已转为 `in_progress`。

## Progress and submission / 进展与交付

- `C-S2-T02-01` 已交付至 `develop@12b87e4` 共享工作区。`capacitorShell.ts` 根据可调用的原生桥接方法识别切服能力，并处理调用异常。`AppMenu.vue` 的双语菜单项在选择时先收起菜单，再呼出切服面板。
- `mobile/README.md` 补充 Gate HTTPS 和 LAN HTTP 的使用与安全策略、多服务器书签、USB 与无线 `adb` 调试及 Gate/LAN 真机验收步骤。
- `web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` 和 `git diff --check -- web mobile/README.md` 均通过。Vitest 共 77 个文件、609 项用例通过。新增 7 项桥接用例和 3 项菜单用例，覆盖 Android 显示并单次触发、普通浏览器与桌面隐藏、点击后收起菜单和原生调用异常。Vite 构建保留主 JS 块约 1,836 kB 的体积提示。
- 真机核对桥接注入、原生面板唤起及切换前后的 Cookie 持久化由阶段 2 `T03` 验收。
