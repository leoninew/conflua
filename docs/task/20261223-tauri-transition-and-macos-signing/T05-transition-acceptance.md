# Task / 子任务 T05：transition-acceptance

最后修改时间: 2026-12-23 23:23:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-1`）
  - 对应频道任务：`T6`（`0SM9X1Q8M0EJD`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 对照 `A01`–`A06` 对 `T01`–`T04` 的真实 diff 执行独立集成验收、全仓三端门禁、两跳升级模拟、macOS 签名校验与文档洁净度核查，产出 `docs/verification/20261223-tauri-transition-and-macos-signing.md`。
  - 对应意图验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T01`（`T2`）、`T02`（`T3`）、`T03`（`T4`）、`T04`（`T5`）。
  - **可写文件边界**：
    - `docs/verification/20261223-tauri-transition-and-macos-signing.md`（新建）
    - `docs/task/20261223-tauri-transition-and-macos-signing/T05-transition-acceptance.md`
  - **共享约束**：验收任务不直接修改实现或测试代码；发现缺陷退回对应责任任务修复并复验；未经用户明确授权不执行 `git commit` / `git push` / `gh release`。
- **实施步骤与检查入口**：
  1. 逐项核对 `T01`–`T04` 真实 diff 与可写文件边界，核验 `mobile/` 零改动及零个人路径/密钥泄露。
  2. 运行全仓统一质量门禁：`make check`、`make test`、`git diff --check`。
  3. 验证 `A01`：运行更新器全量单测，并在隔离临时目录模拟 `v0.228.0`（PyWebView 规则）→ 过渡版 PyWebView → 模拟纯 Tauri（Windows ZIP / macOS `.app` ZIP）完整两跳升级与校验链路。
  4. 验证 `A02`：在本机 macOS 实跑 `make desktop-tauri-build`、`make desktop-tauri-smoke`、`make desktop-build`、`make desktop-smoke`：
     - 无证书下验证规范 `ad-hoc` 签名并通过 `codesign --verify --deep --strict --verbose=2`；
     - 使用隔离临时自签 `.p12`（若本机已准备固定 `.p12` 则优先实测）验证临时钥匙串签名、非 `adhoc` 与 `identifier "io.github.leoninew.conflua"` + `certificate` DR 锚定，并验证连续两次构建 DR 一致及临时钥匙串清理无残留；
     - 验证 `.env.prod` 含 `CONFLUA_MACOS_*` 时 `load_settings()` 正常加载。
  5. 验证 `A03` / `A04` / `A05` / `A06`：验证 `make version` 预览/隔离目录应用回滚、`desktop_build.py --check-version`、`release.py` 资产校验、macOS 原生弹窗与 `on_new_window` 行为实测、`build-desktop.yml` YAML 与文档链接核查。
  6. 使用 `/flow` 模板生成并填写真实验证文档 `docs/verification/20261223-tauri-transition-and-macos-signing.md`，如实记录每条验收项结果、命令证据与剩余环境受限项（如 Windows 打包/远端 GitHub Actions 6 平台 CI 待推送复核）。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`conflua-tauri` worktree，分支 `conflua/tauri`，起始基线 `2e7bdc0d`（仅维护本任务文档与验证文档，未修改任何源码/测试，未执行 `git commit`/`git push`）。
- **验证文档**：[20261223-tauri-transition-and-macos-signing.md](../../verification/20261223-tauri-transition-and-macos-signing.md)（状态：`Accepted`，最终结论：**通过**）。
- **两轮验收与复验闭环摘要**：
  - **首轮验收**：`A01`、`A04`、`A05` 通过，检出 1 项 P0（`scripts/desktop_build.py` `temporary_macos_keychain` 未将临时钥匙串加入用户搜索列表）、1 项 P1（`.github/workflows/build-desktop.yml:366-373` 动态加载缺少 `sys.modules[spec.name] = mod`）与 2 项 P2（`T01`–`T04` 4 处本机绝对路径、`docs/guide/windows-desktop.md:17` 旧口径）。
  - **二轮定向复验（全部通过）**：
    - **P0（`A02`）**：未改动 `scripts/desktop_build.py` 消费临时自签 `.p12` + `CONFLUA_MACOS_REQUIRE_SIGNED=1`，异常路径钥匙串恢复与删库通过；Tauri 与 PyWebView 完整 `Conflua.app` 各连续 2 次执行 `sign_macos_app_bundle` + `validate_package` 全通过，`codesign --verify --deep --strict --verbose=2` 通过、`codesign -dv --requirements -` 无 `Signature=adhoc`、4 次 DR 完全一致（`identifier "io.github.leoninew.conflua" and certificate leaf = H"34e6b901a1fd54ae16ce2a6e0db1d8272de011d8"`）、`security list-keychains` 与 `-d user` 前后完全一致、临时目录与密钥零残留；
    - **P1（`A03`）**：`.github/workflows/build-desktop.yml:366-374` YAML 解析与 Python 3.12 动态导入复测通过；
    - **P2（`A06`）**：全仓新增/修改文档与源码扫描零个人路径泄露，`docs/guide/windows-desktop.md:17` 已对齐 `macos-desktop.md:17`；
    - **受影响质量检查**：`ruff check`、`ruff format --check`、`mypy`、`pytest tests/unit/packaging/test_desktop_build.py`（86 passed）与 `git diff --check` 全绿。
- **剩余受限项与收口**：环境受限待补验项（Windows 实机、远端 GitHub Actions 6 平台 CI、macOS 真实 GUI 人工抽检）已完整记录于验证文档；全部临时证书、钥匙串与隔离目录已清理，频道任务 `T6` 置为 `done`。
