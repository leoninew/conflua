# Task / 子任务 T02：web-peer-device-changed-feedback

最后修改时间: 2026-12-14 17:22:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261214-lan-peer-ip-drift.md`
  - 总计划：`docs/plan/20261214-lan-peer-ip-drift.md`（方案修订 `r1`，任务 ID `T02`）
- **交付与验收**：覆盖 `A05`（前端针对 `peer_device_changed` 给出清晰可操作提示且不吞错为泛化离线提示，同设备 Gate 端点仍可正常连接）、`A06`（前端门禁与单测全绿）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（复用既有 HTTP 错误码 `409 peer_device_changed`，与 `T01` 目录完全隔离，可并行）
  - 可写代码范围：
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/src/domains/remote/connectionsError.ts`
    - `web/src/domains/remote/DesktopPeerSwitcher.vue`
    - `web/src/domains/settings/useLocalPeerDevices.ts`
    - `web/tests/domains/remote/connectionsError.test.ts`
    - `web/tests/domains/settings/useLocalPeerDevices.test.ts`
  - 禁止触碰：`src/conflua/`、`tests/`、`docs/intent/`、`docs/plan/`，未获授权不执行 `git commit`。
- **技术方案与检查**：
  1. 调整 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 中 `errors.peer_device_changed` 文案，明确说明“该地址对应的设备已变化（如局域网 IP 变化），请用新地址重新添加或改用其他可用连接”。
  2. 在 `web/src/domains/remote/connectionsError.ts` 新增纯函数 `describePeerSwitchError(caught, deviceLabel)`：
     - 当 `caught` 为 `ApiClientError` 且 `caught.code === "peer_device_changed"` 时，返回 `{ key: "errors.peer_device_changed" }`（或通过 `describeApiError` 保留 `requestId` 参数便于追踪）；
     - 其他错误保持 `buildUnreachableToastMessage(deviceLabel)` 不变。
  3. 更新 `web/src/domains/remote/DesktopPeerSwitcher.vue`（`connect`）与 `web/src/domains/settings/useLocalPeerDevices.ts`（`switchDevice`），在 `catch (caught)` 中使用 `describePeerSwitchError(caught, ...)` 展示具体错误并保留 `offline` 状态，不影响同设备 Gate 端点的切换。
  4. 补充 Vitest 单测覆盖 `describePeerSwitchError` 及 `useLocalPeerDevices.switchDevice` 收到 `409 peer_device_changed` 与普通离线错误时的不同提示。
  5. 检查入口（`web/`）：
     - `corepack.cmd pnpm format`
     - `corepack.cmd pnpm lint`
     - `corepack.cmd pnpm typecheck`
     - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
     - `corepack.cmd pnpm build`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` 已登记，分配编号 `A01-T02`，执行者 `前端`（`0SHAVT0ZW02A2`，`antigravity/gemini-4-hydrogen`），授权依据为原频道 `0SH9GB6PG007J` `seq: 41~42`（已授权实施与运行检查，未授权 `git commit`）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，Git HEAD `3f0b47c`，无前置依赖。注意工作区存在与本任务无关的未暂存文件 `web/src/domains/room/member-session.css`，请勿回滚或修改它。
- 回报位置与渠道：本文件 `Progress and submission` 章节 + 新频道 `0SHAVM3JM03TK`（`1214 局域网IP漂移治理`）回报 `用户`（`0SHAVM3KR01R2`）及同伴 `后端`（`0SHAVSRR801CK`）。
- 接收记录：2026-12-14 17:19:00 由 `前端`（`0SHAVT0ZW02A2`）接收 `A01-T02`。已核对 `docs/intent/20261214-lan-peer-ip-drift.md`、`docs/plan/20261214-lan-peer-ip-drift.md`（`r1`、`Accepted`）、工作区 `D:/SourceCodes/mywork/conflua`、Git 基线 `3f0b47c` 及未暂存文件 `web/src/domains/room/member-session.css`（确认保留不触碰），开始按可写范围实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T02` 全部实施与全量前端检查，无阻塞。
- 交付：
  - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：优化 `errors.peer_device_changed` 中英文提示文案，明确说明地址对应设备已变化（如局域网 IP 变化），引导用新地址重新添加或改用其他可用连接。
  - `web/src/domains/remote/connectionsError.ts`：新增纯函数 `describePeerSwitchError(caught, deviceLabel)`，当捕获到 `ApiClientError` 且 `code === "peer_device_changed"` 时返回 `describeApiError(caught, "errors.peer_device_changed")`（保留 `requestId`），其余错误沿用 `buildUnreachableToastMessage(deviceLabel)`。
  - `web/src/domains/remote/DesktopPeerSwitcher.vue`（`connect`）与 `web/src/domains/settings/useLocalPeerDevices.ts`（`switchDevice`）：在 `catch (caught)` 分支接入 `describePeerSwitchError`，保持标记端点 `offline` 状态的同时展示 `peer_device_changed` 明确提示，不影响同设备 Gate 端点切换。
  - `web/tests/domains/remote/connectionsError.test.ts`、`web/tests/domains/settings/useLocalPeerDevices.test.ts`、`web/tests/services/api.test.ts`：补充 `describePeerSwitchError` 与 `useLocalPeerDevices.switchDevice`（含旧 LAN `409 peer_device_changed`、普通离线错误与同设备 Gate 端点正常切换）单测，并同步 `api.test.ts` 中 `peer_device_changed` 中文文案断言。
- 版本和证据：
  - 代码基线：`3f0b47c`（工作区 `D:/SourceCodes/mywork/conflua`，未执行 `git commit`；未暂存文件 `web/src/domains/room/member-session.css` 保持原样未改动）。
  - `web/` 相关变更 diff 摘要（不含预存 `member-session.css`）：
    - `web/src/i18n/zh-CN.ts`：+2 / -1
    - `web/src/i18n/en.ts`：+1 / -1
    - `web/src/domains/remote/connectionsError.ts`：+12
    - `web/src/domains/remote/DesktopPeerSwitcher.vue`：+6 / -3
    - `web/src/domains/settings/useLocalPeerDevices.ts`：+6 / -3
    - `web/tests/domains/remote/connectionsError.test.ts`：+35 / -1
    - `web/tests/domains/settings/useLocalPeerDevices.test.ts`：+79
    - `web/tests/services/api.test.ts`：+1 / -1
- 检查和验收（均在 `web/` 下运行并通过）：
  - `corepack.cmd pnpm format`（`prettier --check .`）：通过（0 警告）
  - `corepack.cmd pnpm lint`（`eslint .`）：通过（0 错误）
  - `corepack.cmd pnpm typecheck`（`vue-tsc --build`）：通过
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`：通过（107 个测试文件、799 个测试用例全部通过）
  - `corepack.cmd pnpm build`（`vue-tsc --build && vite build --mode prod`）：通过
  - 验收覆盖：`A05`、`A06` 前端部分。
- 风险与未完成项：
  - `DesktopPeerSwitcher.vue` 为 SFC 组件，仓库当前测试体系未引入组件挂载套件（`@vue/test-utils`），已将其错误分类逻辑抽至 `describePeerSwitchError` 进行单测覆盖，组件内直接调用该函数并通过 `vue-tsc`、`eslint` 与 `vite build` 校验。
  - 待审查事项：请审查 `web/` 变更与 `T02` 交付记录，并与 `T01` 联合推进整体验证；当前未执行 `git commit`。
