# Task / 子任务 T03：verification-and-review

最后修改时间: 2026-12-29 11:46:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261229-host-terminal-env-isolation.md](../../intent/20261229-host-terminal-env-isolation.md)（`Accepted`）
  - 总计划：[20261229-host-terminal-env-isolation.md](../../plan/20261229-host-terminal-env-isolation.md)（`Accepted`，Rev 1，对应频道任务 `T4`）
- **交付目标与验收**：待 `T01`（`T2`）与 `T02`（`T3`）完成后，对真实 `git diff` 执行独立代码审查、全量相关质量门禁实跑与验收标准 `A01`–`A05` 逐条核对，产出验收文档 `docs/verification/20261229-host-terminal-env-isolation.md`。
- **可写范围与前置依赖**：
  - 直接前置依赖：`T01`（`T2`）、`T02`（`T3`）；
  - 可写范围：`docs/verification/20261229-host-terminal-env-isolation.md` 与本任务文档（若审查发现缺陷，优先记录并交主责/原实现者修正后再复验，不擅自越界扩大改动范围）。
- **实施步骤与检查入口**：
  1. 审查 `git status` 与完整 `git diff`，核查：
     - `network.py`、`sidecar.rs`、`desktop_restart.py` 三处的剥离规则是否完全对齐（大小写不敏感 `ORCA_*` + 仅 Orca 时的 `TERM_PROGRAM*` + 重启脚本的 `MAKE_TERM*`）；
     - `src/conflua/` 内是否还有遗漏的 `subprocess.Popen` / `subprocess.run` 会直接向 Agent 或用户外部终端透传 `os.environ`；
     - `PATH`、代理、Conflua 业务变量及非 Orca 终端变量是否零误伤；
     - `test_layering.py` 等分层与安全约束是否通过。
  2. 实跑完整受影响质量门禁：
     - `uv run --locked --no-sync mypy src tests scripts/desktop_restart.py`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit`
     - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`
     - `git diff --check`
  3. 使用 Flow 脚本生成并填写 `docs/verification/20261229-host-terminal-env-isolation.md`，逐条给出 `A01`–`A05` 结论、检查命令与结果、剩余风险（如当前已运行的旧 Conflua 进程需重启/重建后生效）与待决策项（是否提交/重建桌面端）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `6e6b53a6`）
- 实际变更与偏差：
  - 使用 Flow 脚本生成并完整填写独立验收报告：[docs/verification/20261229-host-terminal-env-isolation.md](../../verification/20261229-host-terminal-env-isolation.md)；
  - 更新本子任务文档交付记录；
  - 严格遵守可写范围，未触碰业务代码与测试文件，未执行 `git commit` / `git push`；
  - 审查结论：**通过（0 项阻断缺陷）**，`A01`–`A05` 与 `C01`–`C03` 全部满足，三处剥离规则完全一致，全仓子进程调用点无遗漏；仅发现 2 项非阻断轻微项（`M01`：`tests/unit/infrastructure/claude/test_runtime.py:537,548` 冗余变量 `original_run`；`M02`：`tests/unit/infrastructure/runtimes/test_network.py:12-39` 可选补充非前缀 `ORCA` / `MY_ORCA_VAR` 边界断言），已记录交主责评估处理。
- 检查结果：
  - `uv run --locked --no-sync mypy src tests scripts/desktop_restart.py`：通过（`Success: no issues found in 555 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .`：通过（`1417 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1696 passed in 151.05s`，含 `test_layering.py` 无违规）
  - `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`：通过（`48 passed; 0 failed`）
  - `git diff --check`：通过（exit 0）
- 风险与阻塞：无阻断；剩余运行态生效前提与待决策项见验收报告 `Risks and conclusion` 章节。
