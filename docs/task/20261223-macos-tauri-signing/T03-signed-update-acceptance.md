# Task / 子任务 T03：signed-update-acceptance

最后修改时间: 2026-12-23 16:30:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-macos-tauri-signing.md)、[计划](../../plan/20261223-macos-tauri-signing.md)（修订 2，D05）；频道任务不适用。
- 交付目标与验收：从浏览器下载的签名制品首次启动不被 Gatekeeper 拦截、不发生 App Translocation；应用内升级后签名与公证状态保持有效；文档与验证记录完备（A02、A03、A04）。
- 可写范围与前置依赖：
  - 可写：`help/`（macOS 安装说明）、`docs/guide/macos-desktop.md`、`docs/verification/20261223-macos-tauri-signing.md`；缺陷退回 `macos-tauri-shell` / T02，本任务不直接改实现。
  - 前置：T02。
- 实施步骤与检查入口：
  1. 首启验收：浏览器下载 ZIP → 解压 → 移动到 `/Applications` → 首次启动，记录 Gatekeeper 行为；检查 `desktop_update` 的安装能力检测不再返回 `macos_app_translocation`。
  2. 升级验收：已签名版本经 `desktop_update` 升级到下一签名版本，升级后重新执行三条签名校验命令。
  3. 双架构：amd64 与 arm64 制品分别完成上述验收（无对应硬件时注明替代证据）。
  4. 功能对等抽查与无残留 sidecar 进程检查。
  5. 编写验证文档，逐条核对 A01–A06 并记录未覆盖项。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
