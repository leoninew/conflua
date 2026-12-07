# Intent / 意图：android-dual-mode-access

最后修改时间: 2026-12-07 10:44:20

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：在「3 客户端 × 2 模式」体系中，用户已在 Android 手机安装独立 Conflua APK（`cn.preflite.conflua`），外出时希望走公网 HTTPS Gate，回到公司或家中局域网时希望直接切换连接局域网 PC（`http://<LAN_IP>:<lan_port>`），获得更低延迟、无网关依赖的原生全屏体验。
- **问题**：
  1. `mobile/android/app/src/main/java/cn/preflite/conflua/GateUrlPolicy.java` 硬性只接受 `https://` Origin，输入 `http://192.168.x.x:9082` 会直接报非法地址。
  2. `mobile/capacitor.config.ts` 与 Android 默认网络安全策略禁止明文 HTTP，无法连接局域网 PC。
  3. 当前切服入口（`GateOfflinePage`）仅在 Gate 加载失败时出现，正常连上公网 Gate 后用户无法主动切换到局域网 PC，也不支持保存多条服务器地址（例如 1 个公网 Gate + 多台局域网 PC）。
- **目标**：作为三阶段演进的**阶段 2**（前置依赖阶段 1 `20261207-lan-direct-access`），将 Android Capacitor 壳升级为 **Gate + LAN 双模客户端**：
  - 精确放行 RFC1918 私网 IP / `.local` / 回环地址的明文 `http://`，同时继续严格拦截公网明文 `http://`；
  - 支持在 App 内常驻管理与切换多台服务器（公网 Gate 与多台局域网 PC），复用独立 `CookieManager` 持久化各 Origin 授权态（Gate 与 LAN 各自独立授权）；
  - 兼容阶段 1 局域网直连的 `/` → `/static/` 导航、相册上传、系统返回键与外链拦截。

## Scope / 范围

### 本阶段包含

1. **Android 原生双模策略与多服务器切换（`mobile/`）**：
   - 升级 `GateUrlPolicy.java`：支持公网/私网 `https://`，以及**仅限私网 IPv4（`10/8`、`172.16/12`、`192.168/16`）、私网 IPv6（`fc00::/7`、`fe80::/10`）、回环与 `.local` 主机**的明文 `http://`；严禁公网明文 `http://`；
   - 升级 `GateWebViewClient.java` 与 Android 网络安全配置：确保明文流量仅限当前通过策略校验的私网目标，同源 `/static/*` 与 `/` 重定向不误判为外部链接，非当前目标域名外链仍拉起系统浏览器；
   - 升级 `MainActivity.java` 与原生覆盖页（`mobile/www/`）：支持保存多条服务器书签（名称、Origin、模式标识），提供常驻切服面板（新建、切换、删除、恢复默认 Gate、离线重试），保留各自 Origin 的持久 Cookie；
   - 暴露轻量且最小权限的只读唤起钩子给当前受信任目标页，用于在 App 正常在线时从前端菜单呼出原生「切换服务器」面板。
2. **Web 前端轻量 Capacitor 切服入口与文档（`web/` + `mobile/README.md`）**：
   - 仅在检测到 Capacitor Android 壳提供切服钩子时，于应用菜单（`AppMenu`）展示「切换服务器」入口；非 Android 壳（桌面端、普通浏览器）不显示、零回归；
   - 更新 `mobile/README.md` 补充局域网直连调试、私网安全策略与真机双模验证指南。

### 明确边界（不在本阶段）

- 不改动被控端 PC 的 LAN 协议与鉴权（由阶段 1 完成）；
- 不涉及 PC 桌面端连其他 PC（归属阶段 3：`20261207-desktop-remote-peer-proxy`）；
- 本轮不引入重型原生相机扫码 SDK（避免引入大型 MLKit/ZXing 依赖膨胀 APK，可通过粘贴/编辑链接快速添加，二期再按需评估轻量扫码）；不引入 mDNS 与推送通知。

## Acceptance criteria / 验收标准

- **A01（双模 URL 与安全策略）**：`GateUrlPolicy` JUnit 单测覆盖并验证：`https://` 合法地址通过；`http://192.168.x.x:9082`、`http://10.x.x.x:9082`、`http://172.16.x.x:9082`、`http://pc.local:9082` 通过；`http://example.com` 等公网明文 HTTP 被明确拒绝；非目标域外链仍跳转系统浏览器。
- **A02（Android × LAN 完整闭环）**：在 Android 壳内切换到已开启阶段 1 LAN 访问的 PC 地址后，可完成 `/` 跳转、6 位短确认码配对、持久 Cookie 免重批冷启动、消息/WS 实时推送、图片相册上传与系统分层返回键；撤销该设备后立刻退回配对页。
- **A03（多服务器常驻切换与双模隔离）**：App 可保存多个服务器（公网 Gate + 至少一台局域网 PC），在线状态下通过菜单「切换服务器」随时呼出原生面板并在 Gate 与 LAN 之间切换；切回已授权的 Gate 或 LAN 主机均保留各自持久化 Cookie、互不串号；断网时仍展示友好离线页并支持一键切换。
- **A04（构建与回归门禁）**：Android Debug APK 编译通过且 `aapt2 dump badging` 校验正常；Android JUnit 单测、`web/` 全套门禁（`format`/`lint`/`typecheck`/`test`/`build`）与 `git diff --check` 全通过；桌面端与普通浏览器零回归。

## Workload and decomposition / 工作量与拆分

- 按 `mobile/` 与 `web/` 目录自然拆分为 **2 个零文件冲突的并行实施子任务 + 1 个独立验收子任务**：
  - `T01`：`android-lan-policy-and-server-switcher`（`mobile/android/**`、`mobile/capacitor.config.ts`、`mobile/www/**`）；
  - `T02`：`web-capacitor-server-switch-hook-and-docs`（`web/src/**` 常驻切服菜单钩子及单测 + `mobile/README.md`，与 T01 并行）；
  - `T03`：`android-dual-mode-verification`（Gradle APK 构建、JUnit 单测、`web` 回归与双模真机验收清单，依赖 T01/T02）。

## Questions and decisions / 未决问题与决定

1. **Android 9+ 明文流量控制策略**：Android `network-security-config` 原生 XML 不支持按 RFC1918 CIDR 网段配置通配规则，因此采用「`network_security_config.xml` 允许应用层可控明文 + `GateUrlPolicy` 与 `GateWebViewClient` 双重硬守卫严格限制仅私网/回环/`.local` 可用 `http://`（拦截一切公网明文请求与混合内容）」，兼顾任意局域网段可用性与公网 HTTPS 强约束。
2. **原生切服唤起方式**：通过极简单向触发桥（如 `window.__confluaAndroidShell?.openServerSwitcher()`，仅触发原生覆盖层展示，不暴露读写本地文件或系统敏感权限），防止给远端 Web 页面引入不必要攻击面。

## Risks and review / 风险与审查记录

- **前置依赖**：真机端到端验证依赖阶段 1（`20261207-lan-direct-access`）合流完成；但 T01/T02 的静态开发与单测可在契约锁定后推进。
- **阶段授权**：频道 `0SEYT29PW0113` `#7` 授权建档并拆分任务；当前状态 `Draft`，待阶段 1 完成且用户授权后进入实施。
