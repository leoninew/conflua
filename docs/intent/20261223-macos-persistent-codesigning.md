# Intent / 意图：macos-persistent-codesigning

最后修改时间: 2026-12-23 14:23:00

## Review status / 审查状态

Draft

## Background and goals / 背景与目标

- **背景与痛点**：
  - 当前 `packaging/conflua.spec` 在 macOS 构建 `Conflua.app` 时未传入任何 `codesign_identity`，PyInstaller 默认执行 `ad-hoc` 签名（`Signature=adhoc`、`TeamIdentifier=not set`、`Internal requirements count=0`）。
  - macOS TCC（完全磁盘访问权限、`~/Documents` 文件夹权限等）对 `ad-hoc` 应用无法使用稳定的证书锚定 Designated Requirement，只能按二进制 `cdhash` 校验。
  - 每次执行 `make desktop-build` / `make desktop-restart` 重新构建并覆盖 `/Applications/Conflua.app` 后，新二进制的 `cdhash` 必然改变，导致既有 TCC 授权立即失效（`tccd` 报错 `Failed to match existing code requirement`），在锁屏无人值守场景下直接引发 `Conflua` 及其托管的 Agent 子进程访问受保护目录超时失败，解锁后也必须反复在系统设置中删旧重勾。
- **预期目标**：
  1. 为 macOS 桌面构建链（`packaging/conflua.spec`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`）提供标准化、可验证的固定代码签名证书支持，同时兼容：
     - **方案 A（零成本本地/自用）**：macOS 钥匙串中创建的长期自签名 Code Signing 证书（支持导出 `.p12` 在多台 Mac 与 GitHub Actions 之间共享，确保本地构建与 Release 下载包拥有完全一致的 TCC 身份）；
     - **方案 B（正式分发）**：Apple Developer ID Application 证书（自动配合 Hardened Runtime 与 PyInstaller 所需 entitlements）。
  2. 构建完成后自动校验签名完整性与 Designated Requirement 稳定性（拒绝静默回退到 `adhoc` 或仅 `cdhash` 需求），确保覆盖升级 `Conflua.app` 后既有 macOS TCC 授权持续生效。
  3. 同步支持 GitHub Actions `build-desktop.yml` 可选导入 `.p12` 证书签名（未配置 Secrets 时平滑回退 `adhoc`，不影响 fork / PR CI），并补齐清晰可复现的 macOS 证书创建与签名指南。
- **核心约束**：
  - 证书私钥、`.p12` 文件及密码严禁提交进代码仓库或写入构建日志；
  - 默认未配置签名环境变量时保持原有 `adhoc` 行为，不破坏无证书开发机与公开 fork 构建；提供显式严格门禁开关 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 防止需要签名时静默退回 `adhoc`；
  - 严禁通过修改 TCC 数据库或绕过 SIP/TCC 方式处理权限问题，完全遵循苹果原生代码签名与 Designated Requirement 机制。

## Scope / 范围

- **纳入本轮范围**：
  1. **构建与签名契约（`T01`）**：
     - 统一环境变量契约：`CONFLUA_MACOS_CODESIGN_IDENTITY`、`CONFLUA_MACOS_REQUIRE_SIGNED`、`CONFLUA_MACOS_ENTITLEMENTS_FILE`、`CONFLUA_MACOS_HARDENED_RUNTIME`；
     - 新增 `packaging/macos/entitlements.plist`（满足 PyInstaller + Python 原生扩展在 Hardened Runtime 下的最小运行需求）；
     - 改造 `packaging/conflua.spec`、`scripts/desktop_build.py` 与 `scripts/desktop_restart.py`：前置校验钥匙串签名身份存在、传递签名配置、对最终 `Conflua.app` 执行 `codesign --verify --deep --strict` 与 `codesign -dv --requirements -` 校验，并输出清晰签名状态日志；
     - 补全 `tests/unit/packaging/test_desktop_build.py` 与 `tests/unit/packaging/test_desktop_restart.py` 跨平台单测（在 Windows / Linux / macOS 均可运行）。
  2. **CI 集成与操作文档（`T02`）**：
     - 扩展 `.github/workflows/build-desktop.yml` 的 macOS 构建 job：当配置 `MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY` Secrets 时，创建临时钥匙串导入证书并启用 `CONFLUA_MACOS_REQUIRE_SIGNED=1`，`if: always()` 彻底清理临时钥匙串；未配置时回退 `adhoc` 并在摘要中提示；
     - 新增 `docs/guide/macos-signing.md` 并更新 `docs/guide/releases.md` 与 `docs/guide/macos-desktop.md`（覆盖本地自签 Code Signing 证书创建与信任、`.p12` 导出/多机共享、Developer ID 切换及 TCC 持久授权核验步骤）。
  3. **全量门禁与 macOS 真机双构建验收（`T03`）**：
     - 运行全仓 `make check`、`make test` 与 `git diff --check`；
     - 在真实 macOS 主机上用同一张固定自签 Code Signing 证书连续两次构建 `Conflua.app`，验证两次产物的 Designated Requirement 均锚定同一证书且覆盖升级后既有 TCC 授权不丢失。
- **明确不纳入本轮范围**：
  - Apple 公证（`notarytool` / stapler）与 DMG 安装器制作（留待正式接入付费 Apple Developer Program 后按需扩展）；
  - Windows Authenticode 代码签名改造；
  - 修改任何业务运行时逻辑或数据库 Schema。

## Acceptance criteria / 验收标准

- **A01（环境变量与零配置兼容）**：未设置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 且 `CONFLUA_MACOS_REQUIRE_SIGNED` 未启用时，`make desktop-build` 与 `make desktop-restart` 保持原有 `adhoc` 行为且明确打印签名模式为 `adhoc`；当设置 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 但未提供签名身份或钥匙串中找不到该身份时，构建在打包前 Fail-Fast 报错并给出明确修复指引。
- **A02（固定证书签名与 Designated Requirement 校验）**：配置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 后，构建出的 `Conflua.app` 通过 `codesign --verify --deep --strict`，`codesign -dv --requirements -` 确认非 `adhoc` 签名且 Designated Requirement 包含 `identifier "io.github.leoninew.conflua"` 与证书锚定（非纯 `cdhash`）；若配置了 `Developer ID Application:` 或显式开启 `CONFLUA_MACOS_HARDENED_RUNTIME=1`，自动附加 `packaging/macos/entitlements.plist` 与 `--options runtime` 并通过 CLI + stdio MCP 冒烟检查。
- **A03（脚本单测与跨平台可测性）**：`tests/unit/packaging/test_desktop_build.py` 与 `tests/unit/packaging/test_desktop_restart.py` 完整覆盖签名配置解析、钥匙串身份查找成功/缺失、严格门禁 Fail-Fast、`codesign` 校验输出解析（证书签名通过 / `adhoc` 拒收 / 纯 `cdhash` 拒收）以及 `desktop_restart` 环境变量透传，且在 Windows/macOS/Linux 均 100% 通过。
- **A04（CI 临时钥匙串安全接入与文档齐全）**：`.github/workflows/build-desktop.yml` 支持可选 `.p12` 临时钥匙串导入、签名验证与 `if: always()` 清理，未配置 Secrets 时不阻塞 CI；`docs/guide/macos-signing.md` 与 `docs/guide/releases.md` 步骤完整，读者可独立完成自签证书创建、导出共享及 Developer ID 切换。
- **A05（全仓门禁与 macOS 真机复验）**：`make check`、`make test`、`git diff --check` 全绿；真实 macOS 主机使用固定自签证书连续两次构建 `Conflua.app`，验证新旧构建的 Designated Requirement 证书指纹一致且替换 `/Applications/Conflua.app` 后无需重新授予 TCC 权限（如受限于暂未解锁本机，将在验证文档中如实标明待真机解锁复验项）。

## Workload and decomposition / 工作量与拆分

- 拆分为 3 个顺序清晰、职责单一的子任务：
  - `T01`（无前置依赖）：`packaging/conflua.spec`、`packaging/macos/entitlements.plist`、`scripts/desktop_build.py`、`scripts/desktop_restart.py` 及打包单测；
  - `T02`（依赖 `T01` 环境变量与校验契约）：`.github/workflows/build-desktop.yml` 与 `docs/guide/macos-signing.md` / `releases.md` / `macos-desktop.md`；
  - `T03`（依赖 `T01`、`T02`）：全仓门禁核验、macOS 实测复验与 `docs/verification/20261223-macos-persistent-codesigning.md` 收口。

## Questions and decisions / 未决问题与决定

- **D01（自签证书与 Developer ID 统一接口）**：决定使用同一个 `CONFLUA_MACOS_CODESIGN_IDENTITY` 入口同时支持本机钥匙串自签 Code Signing 证书与 Apple Developer ID 证书；默认仅在身份以 `Developer ID Application:` 开头或显式设置 `CONFLUA_MACOS_HARDENED_RUNTIME=1` 时启用 `--options runtime` 与 `entitlements.plist`，避免本地自签证书在不联网/无时间戳服务时被硬性拦截。
- **D02（`.env` 读取与 `desktop_restart` 透传）**：待实施 `T01` 时确认是否支持从本地未追踪 `.env`（或仅从进程环境变量）读取 `CONFLUA_MACOS_CODESIGN_IDENTITY`，保持与 `scripts/android_run.py` 风格一致且绝不泄露任何密钥到日志。
- **D03（签名执行位置）**：在 `packaging/conflua.spec` 传入 `codesign_identity`（及必要时的 `entitlements_file`）使 PyInstaller 内部二进制与 bundle 一次签名到位，再在 `scripts/desktop_build.py` 的 `validate_package()` 中执行 `codesign --verify --deep --strict` 与 Designated Requirement 强校验作为最终门禁。

## Risks and review / 风险与审查记录

- **剩余风险**：
  - 本机自签名 Code Signing 证书仅解决**本机/已导入并信任同一证书的 Mac 之间的 TCC 持久授权**，无法通过陌生用户电脑的 Apple Gatekeeper 首次下载拦截（面向公网普通用户的无弹窗分发仍需后续接入付费 Apple Developer ID + 公证）。
  - macOS 钥匙串处于锁定状态时（如 SSH / 后台 LaunchAgent 下登录钥匙串已自动锁），`codesign` 可能提示钥匙串需要解锁；指南中需明确说明本机构建解锁钥匙串及 CI 临时钥匙串的 `security set-key-partition-list` 配置。
- **来源与授权**：`Conflua` 聊天室频道 `0SM6EDFER0BMW`（`1223 锁屏韧性与macOS签名`）消息 `seq: 22`（原登记于 `0SKTTH6F808VH` `seq: 139`）；当前全部文档状态为 `Draft`，待用户审查并授权后再进入 Implementation。
