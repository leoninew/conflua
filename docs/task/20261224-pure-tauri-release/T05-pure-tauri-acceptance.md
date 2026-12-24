# Task / 子任务 T05：pure-tauri-acceptance

最后修改时间: 2026-12-24 09:09:45

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261224-pure-tauri-release.md`、`docs/plan/20261224-pure-tauri-release.md`（修订 1），对应频道任务 `T6`（负责人：`验收`）。
- **交付目标与验收**：对 `T01`–`T04` 全部交付与主责前置配置执行独立实质审查与全量验证，逐条核验 `A01`–`A06` 并产出 `docs/verification/20261224-pure-tauri-release.md`。
- **前置依赖与可写边界**：
  - 前置依赖：`T2`（`T01`）、`T3`（`T02`）、`T4`（`T03`）、`T5`（`T04`）全部完成并经主责通知启动；
  - 验收阶段**仅可撰写/更新** `docs/verification/20261224-pure-tauri-release.md` 与本任务文档，不得擅自修改业务实现或测试代码，不得执行 `git commit` / `git push`；发现缺陷按级别（P0/P1/P2）附文件、行号与复现证据汇报主责。
- **核心核验清单**：
  1. **真实 diff 与范围审计**：核对 `git status --short`、`git diff --stat` 与关键源码变更，确认 `mobile/` 零改动、`desktop/tauri.conf.json` 含有效非空 minisign `pubkey`；
  2. **A01 零残留扫描**：全仓扫描 `pywebview`、`pythonnet`、`conflua_com`、`pyi_rth_shared_pyz`、`desktop-tauri-`、`src/conflua/desktop.py`（排除防回归黑名单与历史记录 `docs/{archives,intent,plan,task,verification,design}`、`RELEASE*.md`），确认 `pyproject.toml` 与 `uv.lock` 无 `pywebview`；
  3. **A02 密钥与零泄露审计**：核对 `desktop/tauri.conf.json` 公钥格式有效、`gh secret list` 含 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`，全仓扫描零私钥、口令或个人绝对路径泄露；
  4. **A03 升级不断链与 11 项资产契约**：核对 `scripts/release.py`（11 项必填）、`.github/workflows/build-desktop.yml`（9 项桌面资产含 `-tauri` 命名与 `.sha256`、`release.needs`、无 PyWebView 与 Windows ZIP）、结合 `v0.237.1`（`a49d3cf0`）的 `extract_desktop_release_candidate` 验证第二跳升级可精准命中 Windows `-tauri-setup.exe` 与 macOS `-tauri.zip`；核对 macOS `desktop_update` 原地替换与 Windows `portable-migration.json` 读取/消除单测；
  5. **A04 CI 门禁与本地打包冒烟**：YAML 与 Python 3.12 动态导入检查 `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`，确认三平台 `make check`/`make test` 零缺失；在隔离 `HOME` 下实跑 `make desktop-build` + `make desktop-smoke`（macOS arm64）与 `make -n desktop-restart`、`scripts/desktop_build.py --check-version`；
  6. **A05 全仓质量门禁**：运行全量 `make check`、`make test`、`cd web && corepack pnpm build`、`git diff --check`；
  7. **A06 文档与归档**：核对指南/帮助/README 收敛与相对链接零断链、核对 `docs/archives/{intent,plan}/20261223-macos-persistent-codesigning.md` 归档完整，以及 `help` 站点构建；如实记录 Windows NSIS 实机与远端 CI 受限待补验项。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，分支 `develop`，起始基线 `a49d3cf0`（最终未提交工作区含 `T01`–`T04`、主责前置 `desktop/tauri.conf.json` 公钥及补修，共 94 处已跟踪变更 `16 D / 76 M / 2 R100`，`+1537 / -7698`；`mobile/` 零改动）。严格仅更新 `docs/verification/20261224-pure-tauri-release.md` 与本任务文档，未修改业务实现/测试/配置代码，未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - 落盘完整验收报告 [20261224-pure-tauri-release.md](../../verification/20261224-pure-tauri-release.md)（`Review status: Accepted`），逐条覆盖 `A01`–`A06` 实测证据、两轮缺陷闭环记录与环境受限待补验项。
  - 验收结论：**通过（0 P0 / 0 P1；首轮检出的 2 项 P2 文档项已全部修复并经二轮定向复验关闭）**：
    - **P2-1（已关闭）**：`docs/plan/20261224-pure-tauri-release.md:12,61` 与 `docs/task/20261224-pure-tauri-release/{T01:40, T02:35, T04:40}` 共 5 处开发机绝对路径已替换为“主工作区仓库根目录”，二轮扫描 8 份 `/flow` 文档及 94 个已跟踪改动文件零真实个人绝对路径；
    - **P2-2（已关闭）**：`migrations/README.md:10` 已更新为纯 Tauri 路径（Windows `conflua-cli.exe migrate`，macOS `Conflua.app/Contents/Resources/backend/conflua-cli migrate`），`git diff --check` 通过。
- 检查结果：
  - **diff 与边界审计**：93 处已跟踪变更均在授权范围内，`mobile/` 0 改动；`desktop/tauri.conf.json` `pubkey` 校验为有效 minisign Ed25519 公钥（`key_id=75550CB3E0FBE1F2`）。
  - **A01 零残留扫描**：8 处待删目录/文件已清除，`pyproject.toml` 与 `uv.lock` 零 `pywebview`/`pythonnet` 残留，全仓（除历史文档与 `RELEASE*.md`）仅余防回归黑名单、负向测试断言、退役/迁移说明及上述 `migrations/README.md:10`（P2-2）。
  - **A02 密钥与零泄露**：`gh secret list --repo leoninew/conflua` 含 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；工作树零私钥/证书/口令泄露；检出 P2-1 5 处绝对路径。
  - **A03 资产与升级链**：`scripts/release.py`（11 项）== `build-desktop.yml`（9 项）+ Android（2 项）；加载基线 `a49d3cf0`（`v0.237.1`）更新器对模拟 `v0.238.0` 11 项资产实测 6/6 精准命中；`test_update.py` + `test_api.py` + `test_release.py` `78 passed in 2.80s` 零警告。
  - **A04 CI 与 macOS 本地构建冒烟**：`build-desktop.yml` 与 `.gitlab-ci.yml` YAML 及 Python 3.12 内嵌动态导入验证通过；`scripts/desktop_build.py --check-version` 输出 `0.237.1`；`make -n desktop-*` 展开正确且 `desktop-tauri-build` 已移除；隔离 `HOME` 实跑 `make desktop-build` + `make desktop-smoke` 通过（1m25s，产出 `dist/Conflua.app`、`dist/conflua-0.237.1-macos-arm64-tauri.zip` 42M + `.sha256`；`shasum -a 256 -c`、`codesign --verify --deep --strict --verbose=2`、`lipo -archs` 双 `arm64`、`validate_desktop_archive`、CLI/MCP/sidecar 握手及零令牌泄露全部通过；隔离 `HOME` 已自动清理）。
  - **A05 全仓门禁**：`make check`（含补充 `mypy scripts/release.py`）全绿；`make test` 全绿零警告（`pytest` 1604 passed / 2 skipped、`vitest` 183 files / 1181 passed、`cargo test --locked` 45 passed）；`cd web && corepack pnpm build` 通过（5.02s）；`git diff --check` 与 `git diff --cached --check` 退出码 0。
  - **A06 文档与归档**：14 份改动文档 47 条相对/内部链接 0 断链；2 份过时草案按原样 `R100` 归档至 `docs/archives/`；`cd help && corepack pnpm run build` 通过（5.95s）。
- 风险与阻塞：无阻断（`A01`–`A06` 本地可核验项全通过）。Windows NSIS 签名打包、Windows 实机跨壳升级与远端 GitHub Actions 3 平台 CI 为本机 macOS arm64 环境受限待补验项，待获授权提交推送后在 CI 与 Windows 实机闭环。
