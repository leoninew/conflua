# Verification / 验证：windows-zip-autoupdate

最后修改时间: 2026-12-25 15:18:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对齐意图 [20261225-windows-zip-autoupdate.md](../intent/20261225-windows-zip-autoupdate.md)（`Accepted`）与计划 [20261225-windows-zip-autoupdate.md](../plan/20261225-windows-zip-autoupdate.md)（`Accepted`），实施范围与偏差核对如下：
  - **后端更新链路**（`src/conflua/bootstrap/desktop/host/update/{release,archive,installer,__init__}.py`）：恢复 Windows x64 目标识别与可写/非 NSIS 安装目录检测（含 `uninstall.exe` 保护，避免 `bridge` 误操作 NSIS 安装目录）；为 Windows x64 与 macOS `amd64`/`arm64` 统一实现双匹配（优先无后缀 `.zip`，回退 `-tauri.zip`）；恢复纯 Tauri 布局 Windows ZIP 校验、安全解压与 PowerShell 外部原子备份/跨卷暂存/重试替换/失败回滚脚本（无 PyWebView `conflua.com` 或 `_internal\conflua-cli.exe` 残留）。
  - **构建、发布与 CI**（`scripts/{desktop_build,desktop_restart,release}.py`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`）：Windows `make desktop-build` 同步产出 `dist/conflua/` 与 `dist/conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 并输出完整 `GITHUB_OUTPUT`；GitHub Release 必填资产更新为 13 项（桌面 11 项 + Android 2 项）；GitLab CI 同步发布 Windows 便携 ZIP 与 `.sha256`。
  - **测试与文档**（`tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/packaging/{test_desktop_build,test_desktop_restart,test_release}.py`、`docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md`、`README.md`、`README.en.md`、`help/content/{,en/}{getting-started/install,reference/settings-updates}.md`）：全量同步。
  - **独立审查与 P2 吸收**：独立验收成员 `验收`（`antigravity / gemini-4-neon / xhigh`，`0SMRZPC6C09M3`）于频道 `0SMRFKZGG0AC3` `seq:23` 给出**通过（0 P0 / 0 P1 / 4 P2）**结论；主责已顺手吸收全部 4 条 P2 建议（`installer.py` 对齐 `desktop/src/updater.rs` 同步检测目录及父目录 `uninstall.exe`/`Uninstall.exe` 并在 `Restore-Backup` 异常分支补充 `Write-Log`；`test_update.py` 补齐“双匹配首选 URL 不可信不降级”、“Windows 安装目录/父目录不可写”及父目录 `Uninstall.exe` 断言；`README.md` / `README.en.md` 补提 Windows 便携包 `-tauri.zip`）并完成复验。
  - **真机端到端模拟实测捕获并修复 P0 缺陷**：应用户要求于本机执行 5 场景真实打包 `.exe` 端到端模拟（隔离构建 `0.238.2` / `0.239.0` 便携包 + 独立 `identifier` 模拟 Tauri 外壳 + 进程级 `HTTPS_PROXY`/`SSL_CERT_FILE` 本地 mock GitHub Releases 服务，全程零修改生产代码、零触碰运行中 `dist/conflua/`）。实测在场景 4（文件锁回滚）捕获真实缺陷——Windows PowerShell `Move-Item -Force` 在目录内存在被锁文件时并非原子重命名，会先将 `conflua.exe`/`conflua-cli.exe` 移入 `.bak` 再抛错并导致后续重试将残留目录嵌套进 `.bak`，造成旧目录半损无法重拉起；已将 `installer.py` 中备份、换入与 `Restore-Backup` 全部切换为 Win32 原子操作 `[System.IO.Directory]::Move(...)`（并在失败退出前清理 `$StageParentDir`），同步加固 `test_update.py` 断言并复跑全部 5 场景 5/5 通过。
  - **后续缺陷根因修复（`C05` 工作目录隔离 + `C06` 外部更新失败落盘与前端「关于」错误反馈，`seq:51`）**：
    - `desktop/src/sidecar.rs` + `desktop/src/main.rs`：新增 `resolve_safe_working_dir` / `detach_cwd_from_install_dir`，仅在打包运行（未设置 `CONFLUA_DESKTOP_HOST_CMD`）且当前工作目录位于安装根目录（含 macOS `.app` bundle）内时将进程工作目录切离至安全目录（用户主目录 / 系统临时目录），避免 `conflua.exe`、`conflua-cli.exe` 及脱离 Job Object 的子 Agent / MCP 进程继承安装目录 CWD 句柄阻塞便携包替换；开发态保持仓库根目录 CWD 不受影响。
    - `src/conflua/bootstrap/desktop/host/sidecar.py`：在 `run_desktop_host()` 早期对冻结打包 sidecar（`sys.frozen`）执行同样的 `_detach_cwd_from_install_dir()` 兜底。
    - `src/conflua/bootstrap/desktop/host/update/{installer,state,manager,__init__}.py`：Windows 外部更新脚本重启 `conflua.exe` 时显式指定 `$LaunchWorkDir` 位于安装目录外，替换失败时额外记录占用安装目录的运行中进程并将结构化错误（`install_dir_locked` / `install_failed`）写入 `~/.conflua/updates/last-update-error.json`（macOS 更新脚本同步落盘并在成功后清理）；`DesktopUpdateManager` 启动时恢复持久化失败状态，静默自动检查（`manual=False`）不覆盖该错误态，用户手动检查/重试（`manual=True`）时清除错误标记并可复用已缓存完整更新包。
    - `web/src/components/AboutInfoContent.vue` + `web/src/i18n/{zh-CN,en}.ts`：补充 `install_dir_locked` 与 `install_failed` 中英文错误文案，告知用户关闭占用安装目录的程序或查看 `updater.log` 后重试。
  - **边界遵守**：本轮仅修改上述桌面外壳（`desktop/src/{main,sidecar}.rs`）、后端更新与 sidecar 启动链路、前端「关于」错误文案与三端单测，未触碰 `mobile/`、未覆写运行中 `dist/conflua/`、未执行 `git commit` / `git push`。
  - **环境说明**：当前会话运行于本机正在使用的 `dist/conflua/` Conflua 实例内部，为避免覆盖运行中可执行文件，未直接覆写运行中的 `dist/conflua/`，而是以只读方式对真实 `dist/conflua/` 执行了 `detect_install_capability` + `archive_package`（临时目录产出 47 MB ZIP + `.sha256`）+ `validate_desktop_archive` 回环实测，并在隔离临时目录执行了真实 Windows PowerShell 5.1 AST 语法校验与端到端原子目录替换演练。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_update.py` 覆盖 Windows x64 目标检测、便携目录/NSIS `uninstall.exe` 拒装/缺失布局判定、纯 Tauri ZIP 路径安全与目录结构校验、完整 `DesktopUpdateManager` 下载-校验-解压-双 PID 外部更新器启动闭环及纯 Tauri PowerShell 脚本内容；实机 Windows PowerShell 5.1 完成 `Parser::ParseFile` 语法校验（`PS5_AST_OK`）与隔离临时目录真实目录备份/原子换入/清理演练（`PS5_SWAP_EXEC_OK`）。 |
| A02 | 通过 | `expected_desktop_asset_names()` 与 `extract_desktop_release_candidate()` / `select_desktop_release_from_list()` 对 Windows x64、macOS `amd64`/`arm64` 均优先匹配无后缀 `.zip` 并在缺失时回退 `-tauri.zip`，同步绑定对应 `.sha256` 并拦截不可信域名、草稿及预发布版本（`test_update.py` 通过）；加载 `v0.237.1` 历史 `release.py` 对新 13 项 Release 实测全部 6 路旧版（`pywebview`/`tauri` × Win/macOS）6/6 精准命中无回归（`V0237_COMPAT_6_OF_6_OK`）。 |
| A03 | 通过 | `test_desktop_build.py`、`test_desktop_restart.py`、`test_release.py` 全绿；`expected_release_asset_names()` 返回精确 13 项必填资产，与 `.github/workflows/build-desktop.yml` `release_files`（11 项桌面）+ `build-android.yml`（2 项 Android）完全一致；`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 通过 `yaml.safe_load` 校验；对真实 `dist/conflua/` 执行 `archive_package` + `write_sha256_file` + `validate_desktop_archive` 回环通过（`REAL_DIST_ZIP_ROUNDTRIP_OK`，47,082,863 字节）。 |
| A04 | 通过 | 全仓 Python `mypy` / `ruff check` / `ruff format --check`、Web `typecheck` / `lint` / `format` / `vitest`（184 文件 1184 用例）、Rust `cargo fmt --check` / `cargo clippy --all-targets -- -D warnings` / `cargo test --locked`（45 用例）、Python `pytest` 全部通过（见下表详情）。 |
| A05 | 通过 | `docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md` 与 `help/content/{,en/}{getting-started/install,reference/settings-updates}.md` 已同步更新为 Windows 双制品 + 13 项 Release 资产 + 双匹配口径；`cd help && corepack.cmd pnpm build` VitePress 构建通过（28.98s）。 |
| A06 | 通过 | `desktop/src/sidecar.rs`（`detaches_packaged_working_dir_outside_install_root_only`，46 passed）与 `tests/unit/bootstrap/desktop/host/test_sidecar.py`（`test_detach_cwd_from_install_dir_moves_only_frozen_sidecar_inside_install_dir`）验证打包态（含 Windows 目录与 macOS `.app`）自动切离安装目录 CWD、开发态与目录外场景保持不变；`test_update.py` 与 Windows PowerShell 5.1 实测验证更新脚本使用安装目录外 `$LaunchWorkDir` 启动 `conflua.exe`。 |
| A07 | 通过 | `test_update.py`（`test_persisted_apply_error_roundtrip_and_manager_recovery`）与 `web/tests/components/AboutInfoContent.test.ts`（`install_dir_locked` / `install_failed` 中英双语渲染）全部通过；实机 PowerShell 5.1 实测验证安装目录被文件锁占用时原子回滚不损坏旧文件、写入 `last-update-error.json` 且可被 Python `read_last_update_error` 正确解析为 `install_dir_locked`，解锁后成功替换则自动删除该错误文件。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（522 source files，0 errors） |
| `uv run --locked --no-sync mypy migrations` | 通过（10 source files，0 errors） |
| `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py scripts/release.py` | 通过（7 source files，0 errors） |
| `uv run --locked --no-sync ruff check .` | 初次发现 7 处行长超 100 字符，修正后复跑通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 修正后复跑通过（`1331 files already formatted`） |
| `cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format` | 通过（`vue-tsc`、`eslint`、`prettier --check` 均 0 错误） |
| `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings` | 通过（0 warnings） |
| `uv run --locked --no-sync pytest tests/unit/bootstrap/desktop/host/test_update.py tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py tests/unit/packaging/test_release.py` | 通过（131 passed，0 warnings） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 与 `vitest`/`clippy` 并发高 CPU 负载下 1614 passed，1 例时间敏感 SSE 用例 `test_api.py::test_sse_event_bus_streams_events_and_closes_cleanly` 出现偶发超时；单独顺序复跑 `pytest tests/unit/bootstrap/desktop/host/test_api.py` 46 passed（2.87s） |
| `cd web && corepack.cmd pnpm run test` | 初次并发高负载下 `remoteAccessBridge.test.ts` 2 例超时；顺序复跑全部通过（184 test files，1184 passed，17.28s） |
| `cd desktop && cargo test --locked` | 通过（45 passed，0 failed） |
| `cd help && corepack.cmd pnpm build` | 通过（VitePress build complete in 28.98s） |
| YAML 语法检查（`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`） | 通过（`YAML OK`） |
| PowerShell 5.1 AST 语法解析 + 隔离目录端到端替换演练 | 通过（`PS5_AST_OK`、`PS5_SWAP_EXEC_OK`） |
| `v0.237.1` 旧版更新器 6 路跨壳兼容性实测（针对新 13 项 Release） | 通过（`V0237_COMPAT_6_OF_6_OK`） |
| 本机真实 `dist/conflua/` 只读归档 + `.sha256` + `validate_desktop_archive` 回环验证 | 通过（`REAL_DIST_ZIP_ROUNDTRIP_OK`，47,082,863 字节） |
| `git diff --check` | 通过（0 空白错误） |
| P2 吸收后复验（`mypy` / `ruff check` / `ruff format --check` / 核心 131 单测 / PowerShell AST 与实机换入 / `v0.237.1` 6 路兼容 / `git diff --check`） | 全部通过（10 source files 0 errors、`1331 files already formatted`、131 passed、`PS5_AST_OK`、`PS5_SWAP_EXEC_OK`、`V0237_COMPAT_6_OF_6_OK`） |
| 真机 5 场景端到端模拟（隔离 `0.238.2` → `0.239.0` 真实 `.exe` + 本地 HTTPS mock GitHub + 真实 PowerShell 脚本） | 捕获并修复 `Move-Item` 非原子锁文件破坏缺陷后，全量 5/5 通过：① `-tauri.zip` 截断流 HTTP Range 续传（`rangeResumeCount=1`）→ 双 PID 退出（`shellExitedCode=0`）→ 原地换入重启至 `0.239.0` 且清理 `.bak`/暂存；② 双匹配优先无后缀 `windows-x64.zip` 升级至 `0.239.0`；③ 真实 `dist/conflua-0.228.0-windows-x64.zip` 旧 PyWebView 包被 `verification_failed` 拦截；④ `_internal/` 文件锁下 `[System.IO.Directory]::Move` 原子失败、零文件受损、自动重新拉起旧版 `0.238.2`；⑤ 含 `uninstall.exe` 自动切 `updaterMode="tauri"` 且 GitHub 请求为 0；复验 `mypy` / `ruff` / `test_update.py` 全绿，临时模拟目录与进程已清空 |
| 真实 GitHub Actions `windows-latest` / `macos-*` runner 跑全量 CI | 未运行（需代码提交推送并触发远程 CI 后闭环） |
| `C05`/`C06` Python 静态门禁与定向单测（`ruff check .` / `ruff format --check .` / `mypy src tests` / `pytest tests/unit/bootstrap/desktop/host/test_update.py tests/unit/bootstrap/desktop/host/test_sidecar.py`） | 全部通过（`All checks passed!`、`1337 files already formatted`、`522 source files` 0 errors、**33 passed, 0 warnings**） |
| `C05`/`C06` Rust 静态门禁与单测（`cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`） | 全部通过（0 warnings、**46 passed, 0 failed**） |
| `C05`/`C06` Web 静态门禁与定向单测（`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm exec vitest run tests/components/AboutInfoContent.test.ts tests/services/appUpdate.test.ts tests/services/shell/tauriUpdater.test.ts`） | 全部通过（`vue-tsc`、`eslint`、`prettier --check` 0 errors、**3 files / 14 passed**） |
| `C05`/`C06` 实机 Windows PowerShell 5.1 探针（AST 解析 + 锁文件写入 `last-update-error.json` 与 Python 回读 + 解锁成功换入清理错误标记） | 全部通过（`CHECK_PS5_AST_OK`、`CHECK_PS5_LOCKED_WRITES_ERROR_JSON_OK`、`CHECK_PS5_CLEAN_SWAP_CLEARS_ERROR_JSON_OK`） |
| `C05`/`C06` `git diff --check` | 通过（0 空白错误） |

## Risks and conclusion / 风险与结论

- **结论**：全部 7 项验收标准（`A01`–`A07`）本地代码、三端单测、静态门禁、文档构建与实机 PowerShell / 归档回环验证均已通过，代码处于可审查与可提交状态。
- **剩余风险与后续待办**：
  1. 便携 ZIP 原地替换若仍遇**外部非 Conflua 进程**（例如 VS Code / 资源管理器 / 杀软）持久持有安装目录内句柄，虽无法强杀外部宿主进程，但现已确保不会因 Conflua 自身及托管子进程 CWD 继承触发自锁，且在 25 次重试安全回滚重启后会在「关于」页明确提示 `install_dir_locked` 及 `updater.log` 排查指引，避免静默回到“有新版本”。
  2. 当前 `dist/conflua/` 运行中二进制仍是旧构建（`0.238.2`），本次 CWD 隔离与失败落盘改动将在下一次重新构建/发布安装包后生效。
- **待用户决策**：请确认是否满意当前改动；若需提交（`/commit`）或发起审查请告知。
