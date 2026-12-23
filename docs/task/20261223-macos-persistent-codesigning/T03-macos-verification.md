# Task / 子任务 T03：macos-verification

最后修改时间: 2026-12-23 14:25:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-macos-persistent-codesigning.md](../../intent/20261223-macos-persistent-codesigning.md)
  - 总计划：[20261223-macos-persistent-codesigning.md](../../plan/20261223-macos-persistent-codesigning.md)（`rev-1`）
  - 对应频道任务：`T9`（`0SM6ANWS008QQ`，父任务 `T6` / `0SM6ACZ200A0C`）
- **交付目标与验收**：
  - 完成 `T01` 与 `T02` 集成后的全仓质量门禁检查、真实 macOS 主机固定证书连续两次构建的签名一致性与 TCC 持久授权复验，并沉淀 `docs/verification/20261223-macos-persistent-codesigning.md` 完成 Flow 收口。
  - 覆盖意图验收标准：`A05`（并对 `A01`–`A04` 做端到端最终核对）。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T01`（`T7`）、`T02`（`T8`）。
  - **可写文件边界**：
    - `docs/verification/20261223-macos-persistent-codesigning.md`（新建）
    - `docs/intent/20261223-macos-persistent-codesigning.md`（仅状态与验收收口更新）
    - `docs/plan/20261223-macos-persistent-codesigning.md`（仅检查与审查记录更新）
    - `docs/task/20261223-macos-persistent-codesigning/*.md`（仅交付证据与状态收口更新）
  - **共享约束**：不得在本任务中直接改动 `packaging/`、`scripts/`、`.github/` 或业务源码；若验证发现缺陷，应退回 `T01` 或 `T02` 修复后再复验。所有验证报告与命令输出不得包含私有域名、个人 IP、本机用户名路径或证书密钥内容。
- **实施步骤与检查入口**：
  1. **静态与全仓自动化门禁（开发机可执行）**：
     - 运行 `make check`（含 Python `mypy` / `ruff check` / `ruff format --check` 及前端类型/lint/format 检查，按仓库 `Makefile` 定义执行）；
     - 运行 `make test`（含 `tests/unit/packaging/test_desktop_build.py`、`tests/unit/packaging/test_desktop_restart.py` 与全量单元/脚本测试）；
     - 运行 `git diff --check` 并对本次全部变更做隐私/密钥关键词扫描。
  2. **真实 macOS 主机双构建签名与 TCC 持久授权复验**：
     - 依据 `docs/guide/macos-signing.md` 在真实 macOS 主机准备一张固定自签名 Code Signing 证书（或 Apple Developer ID 证书）并配置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1`；
     - **构建 #1**：执行 `make desktop-build`（或 `make desktop-restart`）生成并部署 `/Applications/Conflua.app`，执行：
       - `codesign --verify --deep --strict --verbose=2 /Applications/Conflua.app`
       - `codesign -dv --requirements - /Applications/Conflua.app`
       记录签名身份、证书指纹与 Designated Requirement（确认非 `adhoc`、包含 `identifier "io.github.leoninew.conflua"` 且锚定证书而非纯 `cdhash`）；
     - 在系统设置中为 `Conflua.app` 授予一次完全磁盘访问权限（或受保护目录权限）并验证访问成功；
     - **构建 #2**：做一次无害重新构建（产生不同 `cdhash`）并覆盖 `/Applications/Conflua.app`，再次执行 `codesign --verify --deep --strict` 与 `codesign -dv --requirements -`，核实：
       - 两次构建的 `cdhash` 不同，但 Designated Requirement 完全一致且锚定同一证书；
       - 无需在 macOS 系统设置中重新勾选授权，`Conflua.app` 及其托管子进程重启后直接访问受保护目录成功。
     - **零配置兼容抽查**：在未设置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 且关闭 `CONFLUA_MACOS_REQUIRE_SIGNED` 时确认仍能按 `adhoc` 正常构建，开启 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 且不传身份时确认 Fail-Fast 拦截。
     - 若验收时目标 macOS 处于锁屏/未解锁状态无法操作钥匙串或系统设置，需如实记录阻塞原因并在验证文档中明确标注"待真机解锁复验项"，绝不伪造通过。
  3. **验证文档与 Flow 收口**：
     - 通过 `create_document.py` 生成并填写 `docs/verification/20261223-macos-persistent-codesigning.md`，逐条对照 `A01`–`A05` 记录命令、结果、残余风险与回退说明。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施（依赖 `T01`、`T02` 完成后启动）
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：依赖 `T01`、`T02` 完成；真机 TCC 持久授权复验需要可交互解锁的 macOS 环境（钥匙串解锁 + 系统设置首次授权）。
