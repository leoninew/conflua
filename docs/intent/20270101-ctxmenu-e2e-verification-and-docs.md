# Intent / 意图：ctxmenu-e2e-verification-and-docs

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段三 / Flow 3.2**（前置依赖：Flow 1.1–3.1 全部交付）。
- **目标**：在全部功能 Flow 独立实施与提交后，执行一次端到端的跨模块集成复核、全栈门禁验收（Rust / Tauri / Web）、跨端边界核查（PC GUI / PC Web / H5 / Android 零回归），同步中英文帮助文档与蓝图交付索引，产出终局验证报告，确保分支 `conflua/context-menu` 具备高质量合入 `develop` 的条件。

## Scope / 范围

- **纳入本轮范围**：
  1. **跨模块一致性与边界巡检**：
     - 核查所有右键菜单与对应 `...` 菜单的动作一致性、禁用/只读守卫、`.is-context-target` 清理与 `z-index` 层级（弹窗内、活动抽屉内、工作区 Diff 内）；
     - 核查桌面 Release 空白区拦截与 `Shift + 右键` / DEV / 输入框 / 选区 / Monaco 放行边界；
     - 核查移动端（`<= 720px`）与 Android 壳零回归、PC Web 浏览器空白区零劫持；
     - 核查 Rust 工作区沙箱测试覆盖（Windows `/select`、macOS `open -R`、路径穿越/符号链接拒斥）。
  2. **全栈质量门禁与构建验证**：
     - 运行全仓 `make check`、`make test`、前端 `pnpm run build`、Rust `cargo test --workspace`、`git diff --check`；
     - 如有轻微样式/文案/边界毛刺在验收范围内一并修复并复验。
  3. **文档收口**：
     - 更新 `help/` 中英文帮助文档（补充 PC 端右键菜单操作说明与快捷能力）；
     - 更新 [PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) 交付状态与提交哈希；
     - 产出终局验证报告 `docs/verification/20270101-pc-context-menu.md`。
- **明确不纳入范围**：
  - 不执行 `git merge` 回 `develop` 或远程推送/发版（由用户验收后单独授权）。

## Acceptance criteria / 验收标准

- **A01（全栈门禁全绿）**：`make check`、`make test`、`pnpm run build`、`cargo test --workspace` 与 `git diff --check` 全部通过且零新增告警。
- **A02（跨端边界无回归）**：PC GUI（Tauri）、PC Web、移动窄屏与 Android 行为全部符合蓝图约束。
- **A03（文档与证据闭环）**：`help/` 中英帮助文档、实施蓝图状态表与 `docs/verification/20270101-pc-context-menu.md` 均基于真实命令输出完成更新，独立成收口提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦终局审查、全栈验证与文档收口，独立提交。

## Questions and decisions / 未决问题与决定

- 无新增产品未决项，严格对照 `20270101-pc-context-menu-roadmap.md` 全部验收基线核验。

## Risks and review / 风险与审查记录

- **风险**：本机自动化测试覆盖单元/组件与 Rust 沙箱逻辑；跨 OS 真机行为（如 macOS `open -R` 与 Windows `explorer /select`）除单测验证命令构造外，验证报告须如实区分实机验证项与单测覆盖项。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
