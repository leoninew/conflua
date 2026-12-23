# Plan / 计划：tauri-updater-migration

最后修改时间: 2026-12-23 16:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[tauri-updater-migration](../intent/20261223-tauri-updater-migration.md)（Accepted），验收 A01–A06。
- 前置：[tauri-desktop-shell](20261223-tauri-desktop-shell.md) 在 Windows 上验收完成（Tauri 版已通过 `desktop_update` 发布至少一个正式版本）。
- 范围：本计划首期只覆盖 Windows；macOS 部分待 [macos-tauri-signing](20261223-macos-tauri-signing.md) 交付后以修订形式追加。

## Technical decisions / 技术设计与决策

- **决策门（2026-12-23 16:03 用户确认采纳全部建议默认值并接受本计划）**：
  - **G01（意图 Q01，安装包形态，已确认）**：Windows 采用 **NSIS、按用户安装（`installMode: currentUser`）**，免管理员权限，安装到用户目录，与当前便携 ZIP 的“无需管理员”体验一致；切换完成后 Tauri 版停止提供便携 ZIP。MSI 需要管理员权限且 Tauri 只支持按机器安装，不推荐。
  - **G02（意图 Q02，更新清单托管，已确认）**：使用 GitHub Release 的静态 `latest.json`（`https://github.com/leoninew/conflua/releases/latest/download/latest.json`）。与现有“Draft 发布 → 人工 Publish”流程天然一致：Draft 期间清单不可见，Publish 后客户端才会发现新版本。灰度或渠道需求出现后再评估自有端点。
  - **G03（意图 Q03，`desktop_update` 退役）**：不在本计划内决定，保持 PyWebView 版本继续使用 `desktop_update`。
- **D01（客户端实现）**：外壳集成 `tauri-plugin-updater` 与 `tauri-plugin-process`（重启）；前端 Tauri 适配器的 `app_update_*` 改为调用 updater 插件，状态映射到现有 `AppUpdateSnapshot`（检查中 / 有更新 / 下载中及进度 / 可安装 / 失败），前端更新界面不改。
- **D02（安装前收尾）**：安装前调用 `POST /local/desktop/shutdown`（发送下线通知、停止 sidecar），确认 sidecar 退出后再调用 updater 安装；Windows 上 NSIS 安装程序接管后外壳退出。
- **D03（签名与密钥）**：使用 Tauri 更新签名密钥对（minisign），公钥写入 `tauri.conf.json` 的 `plugins.updater.pubkey`，私钥与口令只存在于 GitHub Secrets（`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`）；离线备份私钥并记录轮换流程（轮换需要先发布一个同时信任新旧公钥的过渡版本）。
- **D04（过渡升级）**：发布一个“桥接版本”：该版本的 `desktop_update` 在 Tauri 版检测到新版本提供 NSIS 安装包时，下载安装包并校验 SHA-256，静默或半静默运行安装后退出；安装成功后新版本从用户安装目录启动，旧便携目录保留并在首次启动时提示可删除。安装失败则保持旧便携版本可用，并提供打开下载页的回退。
- **D05（回退）**：updater 安装失败时 NSIS 不会破坏已安装版本；出现严重问题时撤下 Release 中的 `latest.json` 即可阻止进一步更新。

## Implementation steps / 实施步骤

1. 用户确认 G01、G02。
2. T01 客户端 updater 接入与 T02 签名发布流水线并行开发。
3. T03 桥接版本与回退验证，依赖 T01、T02。
4. 编写验证文档，记录从 ZIP 版到安装版的实测升级路径。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`，基线 `40a7a4d3`）；用户于 2026-12-23 11:14 要求拆分任务，2026-12-23 16:03 在 Conflua 频道 `1223 tauri`（`0SM4EVTSR0A3Z`）接受本计划并确认 G01/G02 建议值。父频道任务 T18（产品），三线并行实施 T19（外壳）/ T20（前端）/ T21（后端与流水线），独立验收 T22（验收）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T19（外壳）、T20（前端）、T21（后端） | [T01-updater-integration](../task/20261223-tauri-updater-migration/T01-updater-integration.md) | `tauri-desktop-shell` 验收；G01（已确认） | updater/process 插件接入、状态映射、安装前收尾、防双源；A01、A02、A05 |
| T02 | T19（`tauri.conf.json`）、T21（脚本/CI/文档） | [T02-signed-release-pipeline](../task/20261223-tauri-updater-migration/T02-signed-release-pipeline.md) | `tauri-desktop-shell` 验收；G01/G02（已确认） | NSIS `currentUser` 打包、签名更新包、`latest.json`、密钥轮换文档；A03、A06 |
| T03 | T21（后端桥接）、T22（验收） | [T03-bridge-upgrade-and-rollback](../task/20261223-tauri-updater-migration/T03-bridge-upgrade-and-rollback.md) | T19、T20、T21 | 便携 ZIP→NSIS 桥接版本、旧目录提示标记、失败回退与升级实测；A04、A05、A06 |

- 集成顺序与责任：T01 修改 `desktop/src/`、`web/src/services/shell/`；T02 修改 `desktop/tauri.conf.json`、`scripts/desktop_build.py`、`Makefile`、`.github/workflows/`、`docs/guide/releases.md`；两者仅在 `desktop/Cargo.toml` 依赖声明上可能交叉，由 T01 负责依赖声明、T02 只改配置。T03 修改 `src/conflua/bootstrap/desktop/host/update/` 并负责端到端验证。

## Checks and review / 检查与审查记录

- **门禁**：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`；`make check`、`make test`；Web lint / typecheck / test / build；`make desktop-tauri-build` 产出签名更新包。
- **实测**：篡改更新包验证签名拒绝；断网或中途取消下载；安装失败（占用文件）后旧版本可运行。
- **风险**：私钥泄露或丢失；便携版到安装版的路径迁移导致旧快捷方式失效；NSIS 安装时 sidecar 未完全退出导致文件占用。
