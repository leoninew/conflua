# Plan / 计划：macos-persistent-codesigning

最后修改时间: 2026-12-23 14:25:00

## Review status / 审查状态

Draft

## Intent basis / 意图依据

- 意图文档：[20261223-macos-persistent-codesigning.md](../intent/20261223-macos-persistent-codesigning.md)（`Review status: Draft`）
- 纳入范围：
  - `T01`：macOS 固定代码签名证书环境变量契约、`packaging/macos/entitlements.plist`、`packaging/conflua.spec`、`scripts/desktop_build.py`、`scripts/desktop_restart.py` 及跨平台打包单元测试；
  - `T02`：`.github/workflows/build-desktop.yml` 可选 `.p12` 临时钥匙串签名接入与 `if: always()` 安全清理，新增 `docs/guide/macos-signing.md` 并同步更新 `docs/guide/releases.md` 与 `docs/guide/macos-desktop.md`；
  - `T03`：全仓质量门禁（`make check`、`make test`、`git diff --check`）、真实 macOS 主机连续两次构建的签名与 TCC 持久授权复验，以及验证文档收口。
- 明确排除：Apple 公证（`notarytool` / stapler）、DMG 安装器制作、Windows Authenticode 代码签名、业务运行时或数据库 Schema 变更。
- 对应验收编号：`A01`、`A02`、`A03`、`A04`、`A05`。

## Technical decisions / 技术设计与决策

### 1. 现状调研结果

- `packaging/conflua.spec`（`EXE(...)` 与 `BUNDLE(...)`）当前未传入 `codesign_identity` 或 `entitlements_file`，PyInstaller 在 macOS 上默认执行 `ad-hoc` 签名（`Signature=adhoc`、`Internal requirements count=0`）。
- `scripts/desktop_build.py` 的 `validate_package()` 仅校验产物存在性与 `smoke_cli` / `smoke_mcp`，未核验钥匙串签名身份、未执行 `codesign --verify --deep --strict` 或 Designated Requirement 稳定性检查。
- `scripts/desktop_restart.py` 的 `build_toolchain_env()` 继承进程环境变量并整理 `PATH`，但日志中未明示本次重建采用的签名模式，也未在签名缺失时做前置失败拦截。
- `.github/workflows/build-desktop.yml` 的 `macos-15-intel` / `macos-15` 构建矩阵当前直接执行 `uv run python scripts/desktop_build.py`，无临时钥匙串证书导入步骤；`docs/guide/releases.md` 仍描述"当前 macOS 仅使用 ad-hoc 签名"。

### 2. 统一环境变量契约（`T01` 与 `T02` 共享事实源）

| 环境变量 | 语义与默认值 |
| --- | --- |
| `CONFLUA_MACOS_CODESIGN_IDENTITY` | macOS 钥匙串中的代码签名身份名称或 SHA-1 指纹（如 `Conflua Local Code Signing` 或 `Developer ID Application: ...`）。默认空字符串（回退 `adhoc`）。 |
| `CONFLUA_MACOS_REQUIRE_SIGNED` | 布尔门禁（`1`/`true`/`yes` 不区分大小写），默认关闭。开启后若未提供 `CONFLUA_MACOS_CODESIGN_IDENTITY` 或钥匙串中查无该身份或最终产物非证书锚定签名，构建立即 Fail-Fast 退出。 |
| `CONFLUA_MACOS_ENTITLEMENTS_FILE` | 可选自定义 entitlements plist 路径；当启用 Hardened Runtime 且未显式指定时，自动使用仓库内置的 `packaging/macos/entitlements.plist`。 |
| `CONFLUA_MACOS_HARDENED_RUNTIME` | 布尔开关（`1`/`true`/`yes` 或 `0`/`false`/`no`）。未显式设置时：若身份前缀为 `Developer ID Application:` 则自动开启，本机自签名证书默认关闭（避免离线无时间戳服务时被硬性阻断）。 |

### 3. 核心实现边界与设计选择

1. **最小权限 `packaging/macos/entitlements.plist`**：
   - 仅声明 PyInstaller + Python 原生扩展（`psycopg`、`cryptography`、`pyobjc` 等）在 Hardened Runtime 下运行所需的最小权限：
     - `com.apple.security.cs.allow-unsigned-executable-memory` (`true`)
     - `com.apple.security.cs.disable-library-validation` (`true`)
2. **前置 Fail-Fast 与后置门禁双保险（`scripts/desktop_build.py`）**：
   - **前置检查**：在 macOS 平台下，解析签名配置并打印明确的签名模式（`certificate:<identity>` 或 `adhoc`）；若 `require_signed=True` 但身份为空直接抛出清晰指引错误；若指定了身份，调用 `/usr/bin/security find-identity -v -p codesigning` 核实身份存在且有效，避免漫长构建后才因证书名拼错或钥匙串缺失失败。
   - **签名透传**：向 PyInstaller 子进程透传整理后的 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与（开启 Hardened Runtime 时的）`CONFLUA_MACOS_ENTITLEMENTS_FILE`，由 `packaging/conflua.spec` 在 `is_darwin` 分支分别传给 `EXE(...)` 和 `BUNDLE(...)`。若启用 Hardened Runtime 且 PyInstaller 未覆盖到顶层 bundle 的 `--options runtime` 标志，在构建后补齐 `--force --options runtime --timestamp`（对 Developer ID）或相应重签并立即校验。
   - **后置强校验**：在 `validate_package()` 中针对 macOS `.app` 调用：
     - `/usr/bin/codesign --verify --deep --strict --verbose=2 <Conflua.app>` 验证签名完整性；
     - `/usr/bin/codesign -dv --requirements - <Conflua.app>` 解析签名元数据与 Designated Requirement：
       - 当配置了固定身份时，断言输出不含 `Signature=adhoc`，且 Designated Requirement 同时包含 `identifier "io.github.leoninew.conflua"` 与证书锚定（`certificate`），拒绝纯 `cdhash` 需求；
       - 保留现有 `smoke_cli` 与 `smoke_mcp` 检查，确保签名与 entitlements 未破坏运行时加载。
3. **`desktop_restart.py` 透传与可观测性**：
   - 确保 `build_toolchain_env()` 完整透传 `CONFLUA_MACOS_*` 环境变量（包括 `--detach` 后台重启链路），并在构建开始前输出当前生效的签名模式，便于运维排障确认本次重启是否保持了固定身份。
4. **GitHub Actions 可选安全签名（`.github/workflows/build-desktop.yml`）**：
   - 使用 3 个可选 Repository/Environment Secrets：`MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY`。
   - 仅当三者齐全时创建临时随机密码钥匙串 `build-signing.keychain-db`，导入 `.p12` 并执行 `security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k ...`，通过 `$GITHUB_ENV` 注入 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1`。
   - 若任一 Secret 缺失（如公开 fork PR 或暂未配置证书），不失败、平滑回退 `adhoc` 并在 `$GITHUB_STEP_SUMMARY` 写明签名状态。
   - 通过 `if: always() && matrix.platform == 'macos'` 清理临时 `.p12` 与临时钥匙串，杜绝密钥残留与日志泄露。
5. **回退策略**：
   - 所有签名能力均由环境变量显式开启，未配置环境变量时完全保持原有 `adhoc` 路径；若需回退，只需取消环境变量或 `git revert` 对应提交，不影响任何配置格式或数据文件。

## Implementation steps / 实施步骤

1. **执行 `T01`（构建与签名核心实现及单测）**：
   - 文件范围：`packaging/macos/entitlements.plist`、`packaging/conflua.spec`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`、`Makefile`（按需）、`tests/unit/packaging/test_desktop_build.py`、`tests/unit/packaging/test_desktop_restart.py`。
   - 完成条件：满足 `A01`、`A02`、`A03`，打包相关 `mypy`、`ruff`、`pytest` 全绿。
2. **执行 `T02`（CI 集成与签名操作文档）**：
   - 文件范围：`.github/workflows/build-desktop.yml`、`docs/guide/macos-signing.md`、`docs/guide/releases.md`、`docs/guide/macos-desktop.md`。
   - 完成条件：满足 `A04`，workflow YAML 合法、无敏感信息泄露、文档覆盖自签证书与 Developer ID 全流程。
3. **执行 `T03`（全仓门禁、macOS 真机复验与验证收口）**：
   - 文件范围：`docs/verification/20261223-macos-persistent-codesigning.md` 及 Flow 过程文档收口。
   - 完成条件：满足 `A05`，全仓 `make check` / `make test` / `git diff --check` 全绿，真实 macOS 主机完成双构建 Designated Requirement 与 TCC 持久授权复验（或如实记录环境阻塞项）。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：`rev-1`，工作目录 `D:/SourceCodes/mywork/conflua`（基线 `develop@272dfff7`），记录授权依据为 `Conflua` 聊天室频道 `0SM6EDFER0BMW` 消息 `seq: 22`（当前阶段仅完成记录与拆解，全部文档保持 `Draft`，待用户审查并授权后再进入 Implementation）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T7`（`0SM6AGMER09NT`，父 `T6` / `0SM6ACZ200A0C`） | [T01-spec-and-build-signing.md](../task/20261223-macos-persistent-codesigning/T01-spec-and-build-signing.md) | 无 | `packaging/macos/entitlements.plist`、`packaging/conflua.spec`、`scripts/desktop_build.py`、`scripts/desktop_restart.py`、跨平台打包单测；验收 `A01`、`A02`、`A03` |
| T02 | `T8`（`0SM6AJZH408DN`，父 `T6` / `0SM6ACZ200A0C`） | [T02-ci-workflow-and-signing-guide.md](../task/20261223-macos-persistent-codesigning/T02-ci-workflow-and-signing-guide.md) | `T01` | `.github/workflows/build-desktop.yml` 可选签名与清理、`docs/guide/macos-signing.md`、`docs/guide/releases.md`、`docs/guide/macos-desktop.md`；验收 `A04` |
| T03 | `T9`（`0SM6ANWS008QQ`，父 `T6` / `0SM6ACZ200A0C`） | [T03-macos-verification.md](../task/20261223-macos-persistent-codesigning/T03-macos-verification.md) | `T01`、`T02` | 全仓门禁验证、macOS 真机连续两次构建签名一致性与 TCC 授权保留复验、`docs/verification/20261223-macos-persistent-codesigning.md`；验收 `A05` |

- 集成顺序与责任：严格按 `T01 -> T02 -> T03` 推进。`T01` 锁定环境变量契约与校验脚本后，`T02` 对齐契约写入 CI 与指南，`T03` 在前两者均通过审查后执行全仓门禁与 macOS 真机验收；各子任务可写文件边界互不重叠。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - `uv run --locked --no-sync mypy scripts/desktop_build.py scripts/desktop_restart.py tests/unit/packaging/`
  - `uv run --locked --no-sync ruff check .` 与 `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py`
  - 全仓收口：`make check`、`make test`、`git diff --check`
  - macOS 真机专项：`codesign --verify --deep --strict --verbose=2 /Applications/Conflua.app`、`codesign -dv --requirements - /Applications/Conflua.app`（连续两次构建对比 Designated Requirement 与 TCC 持久授权）。
- **审查结论**：`rev-1` 为初始 `Draft`，待用户在 `Conflua` 聊天室频道 `0SM6EDFER0BMW` 确认计划与任务拆解后再流转为 `Approved` 并进入实施。
