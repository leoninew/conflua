# Task / 子任务 T01：spec-and-build-signing

最后修改时间: 2026-12-23 14:23:30

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-macos-persistent-codesigning.md](../../intent/20261223-macos-persistent-codesigning.md)
  - 总计划：[20261223-macos-persistent-codesigning.md](../../plan/20261223-macos-persistent-codesigning.md)（`rev-1`）
  - 对应频道任务：`T7`（`0SM6AGMER09NT`，父任务 `T6` / `0SM6ACZ200A0C`）
- **交付目标与验收**：
  - 完成 macOS 固定代码签名证书在 PyInstaller spec 与本地构建/重启脚本中的全链路支持、前置钥匙串身份校验、签名后 `codesign --verify --deep --strict` 与 Designated Requirement 强校验，以及跨平台单元测试。
  - 覆盖意图验收标准：`A01`、`A02`、`A03`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `develop@272dfff7`）。
  - **可写文件边界**：
    - `packaging/conflua.spec`
    - `packaging/macos/entitlements.plist`（新增）
    - `scripts/desktop_build.py`
    - `scripts/desktop_restart.py`
    - `Makefile`（如需透传可选变量或补充 help 说明）
    - `tests/unit/packaging/test_desktop_build.py`
    - `tests/unit/packaging/test_desktop_restart.py`
  - **共享约束**：不得修改 `.github/workflows/` 或 `docs/guide/`（属 `T02`）；不得在代码或日志中输出任何证书密码或私钥；默认未配置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 时保持既有 `adhoc` 行为。
- **实施步骤与检查入口**：
  1. 新增 `packaging/macos/entitlements.plist`，声明 PyInstaller + Python 原生扩展在 Hardened Runtime 下运行所需的最小权限集（`com.apple.security.cs.allow-unsigned-executable-memory`、`com.apple.security.cs.disable-library-validation`）。
  2. 在 `scripts/desktop_build.py` 新增 macOS 签名配置解析与校验函数：
     - 解析环境变量：`CONFLUA_MACOS_CODESIGN_IDENTITY`（去空白）、`CONFLUA_MACOS_REQUIRE_SIGNED`（`1`/`true`/`yes`）、`CONFLUA_MACOS_ENTITLEMENTS_FILE`、`CONFLUA_MACOS_HARDENED_RUNTIME`（未显式设置时对 `Developer ID Application:` 自动启用，对本机自签证书默认关闭）；
     - Fail-Fast 前置检查：若 `require_signed=True` 且未指定身份直接报错；若指定了身份，在 macOS 下调用 `/usr/bin/security find-identity -v -p codesigning` 核实身份存在于有效代码签名身份列表，不存在则清晰报错退出；
     - 在 `build_desktop_package()` 透传整理后的签名环境变量给 PyInstaller，并在终端打印当前签名模式（`certificate:<identity>` 或 `adhoc`）；
     - 若需启用 Hardened Runtime 或确保嵌套 dylib/可执行文件签名一致，在 PyInstaller 产出后按需执行最终 `codesign` 校验（`codesign --verify --deep --strict --verbose=2 <Conflua.app>`），并解析 `codesign -dv --requirements - <Conflua.app>`：
       - 当配置了固定身份时，断言签名非 `Signature=adhoc`，且 Designated Requirement 包含 `identifier "io.github.leoninew.conflua"` 与证书锚定（`certificate`），而非纯 `cdhash`。
  3. 改造 `packaging/conflua.spec`：在 `is_darwin` 分支从环境变量读取 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `CONFLUA_MACOS_ENTITLEMENTS_FILE` 并传入 `EXE(...)` 和 `BUNDLE(...)`（未设置时传 `None`，保持既有行为）。
  4. 改造 `scripts/desktop_restart.py`：确保 `build_toolchain_env()` 保留所有 `CONFLUA_MACOS_*` 签名环境变量，并在日志中明确打印本次重建采用的签名模式；如 `--detach` 模式下仍能继承签名环境变量。
  5. 在 `tests/unit/packaging/test_desktop_build.py` 与 `tests/unit/packaging/test_desktop_restart.py` 补全跨平台单测：覆盖无签名默认 `adhoc`、严格门禁缺身份 Fail-Fast、钥匙串查找命中/未命中、`codesign` 校验输出解析（证书通过 / `adhoc` 失败 / 纯 `cdhash` 失败）、Developer ID 自动启用 entitlements、以及 `desktop_restart` 环境变量透传。
  6. 必跑检查：`uv run --locked --no-sync mypy scripts/desktop_build.py scripts/desktop_restart.py tests/unit/packaging/`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync pytest tests/unit/packaging/test_desktop_build.py tests/unit/packaging/test_desktop_restart.py`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施（基线 `D:/SourceCodes/mywork/conflua`，`develop@272dfff7`）
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：待用户审查并接受总意图与总计划后启动。
