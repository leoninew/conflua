# Intent / 意图：tauri-updater-migration

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状**：
  - 桌面更新由 `src/conflua/bootstrap/desktop_update/` 实现：查询 GitHub Release、下载平台 ZIP 并校验 `.sha256`，再生成 PowerShell / sh 更新脚本在旧进程退出后原地替换安装目录（Windows 依赖 PyInstaller `_internal` 布局，macOS 依赖 `.app` 位置并识别 App Translocation）。
  - [tauri-desktop-shell](20261223-tauri-desktop-shell.md) 首期决定 Tauri 版本**继续沿用** `desktop_update`（D05），以便与 PyWebView 版本共用发布流程。
- **问题**：自研 ZIP 原地替换缺少更新包签名、依赖 PyInstaller 目录布局、Windows 需 PowerShell 脚本协调进程退出，难以适配 Tauri 外壳 + sidecar 的双进程结构，也无法利用 Tauri 生态的安装包与签名校验能力。
- **目标**：Tauri 版本最终过渡到 **Tauri updater 插件**：使用更新签名密钥校验更新包、通过 `latest.json` 类更新清单分发、以安装包形态完成升级；前端更新界面与交互保持不变，仅更换 `ShellBridge` 背后的实现；PyWebView 版本在并行期内继续使用 `desktop_update`。

## Scope / 范围

- **纳入范围**：
  1. Tauri 版本接入 `tauri-plugin-updater`：检查、下载进度、取消、安装与重启，映射到现有应用更新状态模型（`AppUpdateSnapshot`）。
  2. 更新签名密钥生成、CI Secrets 管理与轮换流程文档。
  3. `build-desktop.yml` 产出带签名的更新包与更新清单并上传到 GitHub Release，保持现有 Draft Release 流程。
  4. Windows 安装包形态（NSIS 或 MSI，按用户级安装）与 sidecar 一并安装 / 替换。
  5. **过渡升级**：沿用 `desktop_update` 的 Tauri 版本（ZIP 形态）能升级到首个 Tauri updater 版本，用户数据目录与配置保持可用。
  6. 安装前通知后端优雅关闭（完成下线通知），安装失败时旧版本仍可运行。
- **不纳入范围**：
  - PyWebView 版本的更新机制（并行期内维持 `desktop_update`，随 PyWebView 下线一并退役）。
  - Android 应用内更新（`mobile/` 自有 GitHub Release APK 更新链路）。
  - macOS 更新包签名与公证（依赖 [macos-tauri-signing](20261223-macos-tauri-signing.md)，就绪后再纳入）。

## Acceptance criteria / 验收标准

- A01：Windows Tauri 版本通过 Tauri updater 完成检查、下载（含进度与取消）、安装与重启，前端更新界面状态与现有一致。
- A02：签名不匹配或被篡改的更新包被拒绝安装，并给出可读错误。
- A03：CI 为 Windows 产出签名更新包与更新清单，上传至 GitHub Release，Draft / Published 流程不变；签名私钥仅存在于 CI Secrets。
- A04：从最后一个使用 `desktop_update` 的 Tauri 版本升级到 Tauri updater 版本的路径经实测通过，并记录在验证文档中。
- A05：升级前后用户数据目录、偏好、窗口状态、远程访问配置与数据库保持可用；安装前后端完成下线通知，不遗留旧 sidecar 进程。
- A06：安装失败或中断时旧版本仍可启动；发布与密钥轮换文档同步更新；Rust / Python / Web 质量门禁通过。

## Workload and decomposition / 工作量与拆分

- 依赖 `tauri-desktop-shell` 在 Windows 上交付后启动。初步按“updater 接入与前端映射”“CI 签名与清单发布”“过渡升级与回退验证”三部分规划，Plan 阶段确定是否拆分子任务。

## Questions and decisions / 未决问题与决定

- **D01（路线，已决定）**：先保持 `desktop_update`，最终过渡到 Tauri updater；本意图单独记录与推进。
- **Q01（安装包形态，待决定）**：Windows 采用 NSIS（按用户安装、免管理员）还是 MSI？是否继续提供便携 ZIP？
- **Q02（更新清单托管，待决定）**：使用 GitHub Release 静态 `latest.json`，还是由自有服务（如 Gate / Portal）提供动态端点以支持灰度或渠道？
- **Q03（PyWebView 退役时点，待决定）**：`desktop_update` 是否随 PyWebView 版本下线同时移除？

## Risks and review / 风险与审查记录

- **风险**：
  - 签名私钥泄露或丢失将导致已发布客户端无法再接收更新，需要备份与轮换预案。
  - 便携 ZIP 切换到安装包形态时安装路径变化，可能导致旧安装目录残留或快捷方式失效。
  - 更新期间 sidecar 进程占用文件导致安装失败。
- **用户授权与来源**：用户在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd`（2026-12-23 10:30）答复第 1 项：最终过渡到 Tauri updater，先保持现有 `desktop_update`，另立 flow 意图记录。
- 2026-12-23 11:14，用户在同一会话中要求“采纳处理意见，每个意图文档的任务项都要拆分出来”，本意图据此接受并进入 Plan；Q01、Q02 转为计划决策门 G01、G02，实施前确认。
