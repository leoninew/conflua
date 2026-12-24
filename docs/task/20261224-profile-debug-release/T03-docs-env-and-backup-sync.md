# Task / 子任务 T03：docs-env-and-backup-sync

最后修改时间: 2026-12-24 17:42:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261224-profile-debug-release.md](../../intent/20261224-profile-debug-release.md)、[20261224-profile-debug-release.md](../../plan/20261224-profile-debug-release.md)（修订 1），对应频道任务 `T4`。
- 交付目标与验收：同步配置模板、工程指南、本机未跟踪 `.env` 文件与外部知识库（Obsidian）凭据说明文档，保证零旧原语残留且本机加载通过；满足 `A04`、`A06`。
- 可写范围与前置依赖：无前置依赖。可写文件限定于：
  - `.env.example`
  - `desktop/README.md`、`mobile/README.md`
  - `docs/guide/{windows-desktop,macos-signing-release,android-signing-release,android-adb,releases,tsid-primary-keys}.md`
  - 本机未跟踪文件：`.env.dev` → `.env.debug`、`.env.prod` → `.env.release`
  - 外部知识库（Obsidian）`conflua/{windows,macos,android}/` 说明文档（仅同步 `.env.dev`/`.env.prod` 与 `profile`/`variant` 用法，不动密钥/口令）
  - 本任务文档。
- 实施步骤与检查入口：
  1. 更新 `.env.example` 与 8 份仓库文档中的 `profile`、`.env.debug`/`.env.release` 及 Android 移除 `variant` 后的命令。
  2. 将本机 `.env.dev` 重命名为 `.env.debug`、`.env.prod` 重命名为 `.env.release`，验证 `load_settings(profile="release")`、`build_android_env(..., "release")` 与 `resolve_windows_signing_config()` 通过（严禁输出或提交任何口令）。
  3. 同步更新外部知识库（Obsidian）对应说明文档。
  4. 运行全仓活动文件残留扫描与 `git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，基线 `a1ea9bfe`。
- 实际变更与偏差：无偏差，全部按计划完成：
  - 仓库模板与文档（10 个文件）：`.env.example`、`desktop/README.md`、`mobile/README.md`、`migrations/README.md`、`docs/guide/{windows-desktop,macos-signing-release,android-signing-release,android-adb,releases,tsid-primary-keys}.md` 全部同步至 `debug`/`release`、`.env.debug`/`.env.release` 并移除 `variant=`（审查首轮补齐 `migrations/README.md`）。
  - 本机未跟踪配置：仓库根 `.env.dev` 重命名为 `.env.debug`，`.env.prod` 重命名为 `.env.release`（不入库、未暴露口令）。
  - 外部知识库（Obsidian）`conflua/{windows,macos,android}/` 4 份凭据说明文档：同步 `.env.prod` → `.env.release`、`variant=debug|release` → `profile=debug|release` 以及 macOS 显式 `data/` 路径口径（未改动任何私钥/口令）。
- 检查结果：
  - 本机实测加载：`load_settings(profile="debug")` → `debug`，`load_settings(profile="release")` / 默认 → `release`，`resolve_windows_signing_config()` 命中 `signed` 模式，`build_android_env(..., "debug"|"release")` 均正常解析各自 keystore（输出已脱敏）。
  - 全仓活动文件与 Obsidian 目录残留扫描：零旧 `.env.dev`/`.env.prod`/`profile=dev`/`profile=prod`/`variant=` 残留。
  - `git diff --check` 通过；`/flow` 文档零本机绝对路径与凭据泄漏。
- 风险与阻塞：无。
