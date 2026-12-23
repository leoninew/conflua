# Task / 子任务 T02：macos-signing-and-release-scripts

最后修改时间: 2026-12-23 22:45:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-1`）
  - 对应频道任务：`T3`（`0SM9WZJQM0EB9`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 交付对齐 Android 范式的 macOS `data/*.p12`（回退 `~/.conflua/data/`）临时钥匙串签名与规范 `ad-hoc` 签名校验链，打通 Rust/Tauri 版本同步与 Release 资产门禁，并将 Rust 门禁与 Tauri 重启接入本地开发脚本。
  - 对应意图验收标准：`A02`、`A03`、`A05`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `2e7bdc0d`）。
  - **可写文件边界**：
    - `src/conflua/bootstrap/config.py`
    - `packaging/macos/entitlements.plist`（新增）
    - `packaging/pywebview/conflua.spec`
    - `scripts/desktop_build.py`
    - `scripts/desktop_restart.py`
    - `scripts/version_calc.py`
    - `scripts/release.py`
    - `.gitignore`
    - `.env.example`
    - `Makefile`
    - `tests/unit/bootstrap/test_config.py`
    - `tests/unit/packaging/test_desktop_build.py`
    - `tests/unit/packaging/test_desktop_restart.py`
    - `tests/unit/packaging/test_version_calc.py`
    - `tests/unit/packaging/test_release.py`
  - **共享约束**：不得修改 `.github/workflows/`、`docs/guide/`、`help/`、`desktop/src/`、`web/`；任何代码、异常或日志不得打印 `.p12` 密码或私钥内容；默认无证书且未开启 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 时平滑使用规范 `ad-hoc` 签名。
- **实施步骤与检查入口**：
  1. **配置白名单与安全忽略**：
     - 在 `src/conflua/bootstrap/config.py` 的 `_CLIENT_ENVIRONMENT_VARIABLES` 增加 `CONFLUA_MACOS_SIGNING_P12_PATH`、`CONFLUA_MACOS_SIGNING_P12_PASSWORD`、`CONFLUA_MACOS_CODESIGN_IDENTITY`、`CONFLUA_MACOS_REQUIRE_SIGNED`、`CONFLUA_MACOS_HARDENED_RUNTIME`、`CONFLUA_MACOS_ENTITLEMENTS_FILE`，并在 `tests/unit/bootstrap/test_config.py` 补充回归测试；
     - 在 `.gitignore` 追加 `*.p12` 与 `*.pfx`，在 `.env.example` 参照 Android 区块补充 macOS 签名变量注释；
     - 新增 `packaging/macos/entitlements.plist`（最小集合：`com.apple.security.cs.allow-unsigned-executable-memory`、`com.apple.security.cs.disable-library-validation`）。
  2. **macOS `.p12` 临时钥匙串 + 规范 `ad-hoc` 签名与强校验（`scripts/desktop_build.py`、`packaging/pywebview/conflua.spec`）**：
     - 参考 `scripts/android_run.py` 实现 `.env.prod`/终端环境变量合并与 `.p12` 路径解析（优先显式路径 / 仓库 `data/conflua-macos-codesign.p12`，回退 `~/.conflua/data/conflua-macos-codesign.p12`）；
     - 实现一次性临时钥匙串上下文管理器：创建临时钥匙串 → `security import` + `security set-key-partition-list -S apple-tool:,apple:,codesign:` → 用 `security find-identity -p codesigning`（不带 `-v`）解析/核实唯一身份 → `codesign --keychain <tmp>` 由内而外签名（嵌套 `.dylib`/`.so`/可执行文件 → sidecar `conflua-cli` → `Contents/MacOS/conflua` → 外层 `Conflua.app` 且显式 `--identifier io.github.leoninew.conflua`）→ `finally` 销毁临时钥匙串；
     - 兼容无 `.p12` 但已配 `CONFLUA_MACOS_CODESIGN_IDENTITY` 的本机钥匙串模式，以及无证书时的规范 `ad-hoc` bundle 签名；
     - 自签证书使用 `--timestamp=none`，`Developer ID Application:` 或 `CONFLUA_MACOS_HARDENED_RUNTIME=1` 自动附加 `--options runtime --timestamp --entitlements`；
     - 在 `validate_package()` 对 macOS `.app`（Tauri 与 PyWebView 均覆盖）执行 `codesign --verify --deep --strict --verbose=2`；固定证书模式下额外校验 `codesign -dv --requirements -` 非 `adhoc`、含 `identifier "io.github.leoninew.conflua"` 与 `certificate` 锚定。
  3. **版本同步与发布门禁（`scripts/version_calc.py`、`scripts/release.py`、`scripts/desktop_build.py`）**：
     - `version_calc.py` 同步原子更新 `desktop/tauri.conf.json`、`desktop/Cargo.toml`（仅 `[package]` 段）与 `desktop/Cargo.lock`（仅 `conflua-desktop` 包段），失败时整体回滚；
     - `desktop_build.py` 的 `project_version()` 校验 `desktop/tauri.conf.json` 与 `desktop/Cargo.toml` 版本与 `__version__` 一致；
     - `release.py` 将三份 `desktop/` 清单加入 `VERSION_BUMP_FILES`，并将 `conflua-<ver>-windows-x64-tauri.zip`、`conflua-<ver>-macos-{amd64,arm64}-tauri.zip` 及 `.sha256` 纳入 `expected_release_asset_names()`。
  4. **开发门禁与桌面重启（`Makefile`、`scripts/desktop_restart.py`）**：
     - `Makefile` 将 `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings` 纳入 `make check`，将 `cd desktop && cargo test --locked` 纳入 `make test`；修正 `make help` 中 `desktop-tauri-build` 仅写 Windows 的文案；
     - `scripts/desktop_restart.py` 新增 `--edition {pywebview,tauri}`（兼容既有默认与 `Makefile` 传参 `edition=`），支持 `dist/tauri/{conflua,Conflua.app}` 锁进程清理、重建与重启，透传 `CONFLUA_MACOS_*` 并打印当前签名模式。
  5. **跨平台单测与必跑检查**：
     - 补全 `tests/unit/packaging/{test_desktop_build,test_desktop_restart,test_version_calc,test_release}.py` 全部跨平台单测；
     - 必跑：`uv run --locked --no-sync mypy src tests scripts/desktop_build.py scripts/desktop_restart.py scripts/version_calc.py scripts/release.py`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit/packaging tests/unit/bootstrap/test_config.py`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-tauri` worktree，分支 `conflua/tauri`（基线 `2e7bdc0d`，未执行 `git commit`）。
- 实际变更与偏差：
  - `src/conflua/bootstrap/config.py`：`_CLIENT_ENVIRONMENT_VARIABLES` 新增 6 个 `CONFLUA_MACOS_*` 键。
  - `.gitignore`：追加 `*.p12`、`*.pfx`。
  - `.env.example`：参照 Android 区块补充 macOS 签名变量注释。
  - `packaging/macos/entitlements.plist`（新增）：包含 `com.apple.security.cs.allow-unsigned-executable-memory` 与 `com.apple.security.cs.disable-library-validation`。
  - `scripts/desktop_build.py`：
    - `project_version()` 增加 `validate_tauri_versions()`，校验 `desktop/tauri.conf.json` 与 `desktop/Cargo.toml` `[package]` 版本同 `__version__` 一致；
    - 实现 `build_macos_signing_env()`（终端环境变量 > `.env.prod`）、`resolve_macos_p12_file()`（显式路径或 `data/conflua-macos-codesign.p12` → `~/.conflua/data/conflua-macos-codesign.p12`）、`resolve_macos_signing_config()`（支持 `p12` / `keychain` / 规范 `adhoc` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1` Fail-Fast）、`describe_macos_signing_config()`；
    - 实现 `parse_codesigning_identities()`（解析 `security find-identity -p codesigning` 无 `-v` 输出并在 `Valid identities only` 截断去重）、`select_codesigning_identity()`、`temporary_macos_keychain()`（临时目录创建随机口令钥匙串 → `import` → `set-key-partition-list` → `find-identity` 无 `-v` → `finally` `delete-keychain` 与目录清理，全程 `repr=False` + 异常/输出脱敏）；
    - 实现 `discover_macos_signing_targets()`、`build_codesign_command()`、`sign_macos_app_bundle()`，由内而外签名嵌套 Mach-O/bundle → `conflua-cli`（Tauri）→ `Contents/MacOS/conflua` → `Conflua.app`（显式 `--identifier io.github.leoninew.conflua`）；自签默认 `--timestamp=none` 且关闭 Hardened Runtime，`Developer ID Application:`（含 `.p12` 自动识别 SHA-1 对应标签）自动开启 `--options runtime --timestamp --entitlements`；无证书且非严格模式执行规范 `ad-hoc`；
    - 接入 `build_desktop_package()`（PyWebView）与 `build_tauri_package()`（Tauri）；
    - `validate_package()` 接入 `verify_macos_code_signature()`，始终执行 `codesign --verify --deep --strict --verbose=2`，固定证书模式额外校验 `codesign -dv --requirements -` 非 `Signature=adhoc`、含 `identifier "io.github.leoninew.conflua"` 与 `certificate` 锚定。
  - `packaging/pywebview/conflua.spec`（未修改，偏差说明）：已设置 `bundle_identifier="io.github.leoninew.conflua"`；若在 spec 内提前传 `codesign_identity`，会在 `.p12` 导入临时钥匙串前失败，因此保留默认 `codesign_identity=None` 并统一由 `scripts/desktop_build.py` 在 `BUNDLE` 完成后执行由内而外 `--force` 重签。
  - `scripts/version_calc.py`：原子更新并回滚 `desktop/tauri.conf.json`、`desktop/Cargo.toml`（仅 `[package]` 段）、`desktop/Cargo.lock`（仅 `conflua-desktop` 包段）。
  - `scripts/release.py`：`VERSION_BUMP_FILES` 纳入三份 `desktop/` 清单；`expected_release_asset_names()` 纳入 `windows-x64-tauri.zip`、`macos-{amd64,arm64}-tauri.zip` 及各自 `.sha256`（共 14 项）。
  - `Makefile`：`make check` 纳入 `cd desktop && cargo fmt $(CARGO_FMT_ARGS) && cargo clippy --all-targets -- -D warnings`，`make test` 纳入 `cd desktop && cargo test --locked`，新增 `edition ?= pywebview` 传入 `desktop-restart`，修正 `desktop-tauri-build` / `check` / `test` / `desktop-restart` help 文案。
  - `scripts/desktop_restart.py`：新增 `--edition {pywebview,tauri}`，支持 `dist/tauri/{conflua,Conflua.app}` 路径与 detached 参数透传，macOS 下合并 `CONFLUA_MACOS_*`（终端 > `.env.prod`）并打印脱敏签名模式，向 `desktop_build.py` 透传 `--edition` 与环境。
  - 单测：`tests/unit/bootstrap/test_config.py`、`tests/unit/packaging/{test_desktop_build,test_desktop_restart,test_version_calc,test_release}.py` 补全跨平台纯单测（零真实钥匙串/子进程，仅替身注入；`test_desktop_build.py` 的 fixture 补充 `sys.modules[spec.name] = module` 以兼容 Python 3.12 `dataclass` + `from __future__ import annotations`）。
- 检查结果：
  - `plutil -lint packaging/macos/entitlements.plist`：`OK`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`：`0.228.0`
  - `uv run --locked --no-sync python scripts/version_calc.py --version 0.228.0 --dry-run`：`version: 0.228.0` / `android_version_code: 228000`
  - 真实 `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}` 内存 `prepare_*` 干检：`real desktop manifest dry-check OK`
  - `uv run --locked --no-sync mypy src tests scripts/desktop_build.py scripts/desktop_restart.py scripts/version_calc.py scripts/release.py`：`Success: no issues found in 538 source files`
  - `uv run --locked --no-sync ruff check .`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check .`：`1320 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit/packaging tests/unit/bootstrap/test_config.py`：`204 passed in 3.74s`（零警告）
  - `make -n check`、`make -n test`、`make -n desktop-restart edition=tauri`：命令展开均符合预期；`git diff --check` 无空白错误。
- 风险与阻塞：无代码阻塞；真实 macOS `.p12`/ad-hoc `codesign` 端到端实测归属 `T05`（`T6`），`build-desktop.yml` 与指南文档归属 `T04`（`T5`）。
- 边界声明：仅修改 T02 可写范围内文件，未触碰 `.github/`、`docs/guide/`、`desktop/src/`、`web/` 与 `host/update/`，未执行 `git commit`。
