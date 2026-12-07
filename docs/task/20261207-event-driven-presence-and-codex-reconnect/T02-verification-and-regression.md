# Task T02 / 任务 T02：独立全量质量门禁与多运行时回归验收

最后修改时间: 2026-12-07 17:33:34

## References / 引用

- Intent: `docs/intent/20261207-event-driven-presence-and-codex-reconnect.md`
- Plan: `docs/plan/20261207-event-driven-presence-and-codex-reconnect.md`
- 依赖任务：`T01`、`R01`

## Scope and ownership / 范围与职责

- 负责人：`测试`
- 覆盖验收标准：`A03`（及对 `A01`、`A02` 的独立终验）
- 输出文档：
  - `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md`
  - 回填本文档「进展与交付」小节
- 禁止事项：
  - 不修改业务源码、不触碰 `dist/conflua` 或用户主目录、不执行 `git commit` / `git push`。

## Verification checklist / 验收项

1. **全量后端静态检查与格式**：
   - `uv run --locked --no-sync mypy src tests`
   - `uv run --locked --no-sync mypy migrations`
   - `uv run --locked --no-sync ruff check .`
   - `uv run --locked --no-sync ruff format --check .`
   - `git diff --check`
2. **全量测试套件与专项回归核验**：
   - `uv run --locked --no-sync pytest`（`tests/unit` 全量）
   - `uv run --locked --no-sync pytest tests/integration tests/thread`
   - 核验重点场景测试均真实存在并全部通过：
     - ACP / Antigravity / Grok `include_offline=False` 离线零冷启与失活 worker 零冷启收敛 `offline`；
     - Claude `include_offline=False` 离线不扫 JSONL；
     - `MemberService.refresh_presence(full=False)` 静默跳过已离线、自动自愈陈旧非 `offline` 绑定；
     - `MemberPresenceRunner` 首扫 `full=True`、后续周期 `full=False`、`request_full_refresh()` 即时唤醒；
     - `PersistentProxyRpc` 意外断连触发一次（`close()`/`start()` 失败不触发）、`CodexDriver` 重连锁外补订回调；
     - 默认配置 `presence_interval_seconds == 30.0` 及 `config/conflua.yaml` 一致性。
3. **验证报告落盘**：
   - 产出 `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md` 并回填本文档「进展与交付」，确认 `git status` 无临时文件残留。

## Progress and delivery / 进展与交付

- 2026-12-07 按频道 `#110` 接收 `#28`，在 `develop@e84c56b` 工作区验收 `#26` 的交付及 `#27` 审查通过的版本。
- mypy 两组、Ruff 两项及 `git diff --check` 均通过。单测 936 项、集成与线程测试 24 项全部通过，另逐项复跑 16 项专项测试。
- 专项覆盖 ACP 与 Claude 的轻量巡检和失活收敛、同频道状态隔离、首扫失败重试和全量唤醒、Codex 断连回调及锁外补订，以及 30 秒默认周期。命令、用例与断言详见 `docs/verification/20261207-event-driven-presence-and-codex-reconnect.md`。
- A01–A03 通过。隔离测试目录已移除，`git status` 无测试临时文件。
