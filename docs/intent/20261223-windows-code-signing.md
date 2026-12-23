# Intent / 意图：windows-code-signing

最后修改时间: 2026-12-23 14:31:51

## Review status / 审查状态

Draft

## Background and goals / 背景与目标

- **现状**：
  - Windows 桌面制品（PyWebView 版与 Tauri 版便携 ZIP）中的 `conflua.exe`、`conflua-cli.exe` 及 `_internal/` 内的 PyInstaller 引导程序与扩展模块均**未做 Authenticode 签名**。
  - [tauri-updater-migration](20261223-tauri-updater-migration.md) 计划把 Tauri 版切换为 NSIS 安装包并启用 Tauri updater。Tauri updater 的 minisign 签名只用于校验更新包完整性，**不能替代 Authenticode**，不影响 Windows SmartScreen 与杀毒软件的判断。
- **问题**：
  - 浏览器下载与首次运行未签名的 `exe` / 安装包会触发 SmartScreen“未知发布者”拦截，用户需要手动点“仍要运行”，切换到安装包形态后这一问题更明显。
  - PyInstaller 打包的未签名程序更容易被杀毒软件误报。
  - 企业环境中的应用控制策略（如 WDAC / AppLocker）可能直接阻止未签名程序运行。
- **目标**：为 Windows 桌面发布制品建立 Authenticode 代码签名与时间戳流程，覆盖 Tauri 版的全部可执行文件与安装包，并在 CI 中自动完成，降低 SmartScreen 拦截与误报。

## Scope / 范围

- **纳入范围**：
  1. **证书方案选型**：在云签名服务（如 Azure Trusted Signing、SignPath（开源项目计划）、DigiCert KeyLocker、SSL.com eSigner 等）与传统 OV / EV 证书（私钥需存放在硬件或云 HSM 中）之间选型，核对资格、成本、CI 集成方式与 SmartScreen 信誉积累方式（见 Q01）。
  2. **签名范围**：Tauri 版的 `conflua.exe`、`conflua-cli.exe`、`_internal/` 内的 `exe` / `dll` / `pyd`（按可行性与收益确定范围），NSIS 安装包与卸载程序，以及 Tauri updater 分发的更新包；全部使用 RFC 3161 时间戳。
  3. **流水线集成**：在 `scripts/desktop_build.py` 与 `.github/workflows/build-desktop.yml` 中加入签名步骤（PyInstaller 产物先签名再组装 / 打包；Tauri 通过 `bundle.windows.signCommand` 或证书指纹签名安装包），签名凭据只存在于 CI Secrets 或云签名服务中；本地无凭据时可构建未签名制品并给出清晰提示。
  4. **校验**：CI 中对所有已签名文件执行 `signtool verify /pa /all`（或等效工具）并在缺失签名时失败。
  5. **更新链路**：确保 `desktop_update` 原地替换与 Tauri updater 安装后的文件签名保持有效；评估是否在安装前校验下载文件的 Authenticode 发布者（见 Q03）。
  6. **文档**：`docs/guide/releases.md` 与 `docs/guide/windows-desktop.md` 记录证书来源、Secrets、到期与轮换流程；`help/` 更新安装说明。
- **不纳入范围**：
  - macOS 签名与公证（见 [macos-tauri-signing](20261223-macos-tauri-signing.md)）。
  - Android APK 签名（已有独立流程）。
  - Microsoft Store 上架。

## Acceptance criteria / 验收标准

- A01：CI 产出的 Windows Tauri 制品中，签名范围内的所有文件通过 `signtool verify /pa`，发布者名称正确，且带有效时间戳。
- A02：缺少签名或签名无效时 CI 失败；签名凭据不出现在仓库、日志与制品中。
- A03：从浏览器下载的已签名安装包 / 程序在 Windows 上显示正确的发布者信息；SmartScreen 表现符合所选证书方案的预期，并在验证文档中记录实测结果。
- A04：经 `desktop_update` 或 Tauri updater 升级后的文件签名仍然有效。
- A05：证书或签名服务到期与轮换流程有文档，并设置到期提醒；Python、Web、Rust 门禁通过。

## Workload and decomposition / 工作量与拆分

- 预计拆分为：证书方案选型与申请（含资格审核，周期不可控）、构建脚本与 CI 签名集成、签名校验与更新链路验证、文档。建议与 `tauri-updater-migration` 的 NSIS 切换同期或提前完成，避免安装包形态上线后出现大面积 SmartScreen 拦截。

## Questions and decisions / 未决问题与决定

- **D01（平台范围，已决定）**：只覆盖 Windows；macOS 由 `macos-tauri-signing` 负责。
- **Q01（证书方案，待决定）**：以个人还是组织身份申请？是否符合 Azure Trusted Signing 或 SignPath 开源计划的资格？可接受的年度成本？注意 SmartScreen 信誉需要随下载量积累，EV 证书已不再保证立即获得信誉，需以选定方案的实测为准。
- **Q02（PyWebView 版是否签名，待决定）**：建议只签名 Tauri 版，PyWebView 版按 [pywebview-retirement](20261223-pywebview-retirement.md) 退役；若退役周期较长，可复用同一签名步骤。
- **Q03（安装前发布者校验，待决定）**：是否在 `desktop_update` / 桥接安装前校验下载文件的 Authenticode 发布者，作为 SHA-256 与 minisign 之外的第三重校验？
- **Q04（`_internal/` 签名范围，待决定）**：是否签名 `_internal/` 下的全部 `dll` / `pyd`（误报率更低但耗时更长、第三方文件可能已有签名），还是只签名顶层可执行文件？

## Risks and review / 风险与审查记录

- **风险**：
  - 证书申请与资格审核周期不可控，可能阻塞 `tauri-updater-migration` 的安装包上线。
  - 签名服务故障或配额耗尽会阻塞发布，需要预案（如允许人工延迟发布）。
  - 签名大量 `_internal/` 文件会显著增加 CI 时长。
  - 证书到期未续会导致新版本无法签名，已签名且带时间戳的旧版本不受影响。
- **用户授权与来源**：用户于 2026-12-23 14:31 在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 要求“现在就把 PyWebView 退役和 Windows 代码签名先记成两份 flow 意图”。本意图为 Draft，待 Q01 证书方案确定后进入 Plan。
