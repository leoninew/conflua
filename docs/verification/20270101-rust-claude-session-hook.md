# Verification / 验证：rust-claude-session-hook

最后修改时间: 2027-01-01 01:16:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `9b76c758`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-claude-session-hook.md)（`A01`–`A03`、`D01`–`D03`）与 [计划文档](../plan/20270101-rust-claude-session-hook.md) 逐文件审查全部 5 个修改/删除文件与 3 个新增文件。
- **实际差异范围**：
  - Rust CLI：`crates/conflua-cli/src/commands/hook.rs`（新增）、`crates/conflua-cli/src/commands/mod.rs`、`crates/conflua-cli/src/main.rs`、`crates/conflua-cli/tests/hook_claude_session_start.rs`（新增）
  - 插件配置与清理：`plugins/conflua/.claude-plugin/hooks.json`、删除 `plugins/conflua/hooks/export_session_id.py`（及空目录 `plugins/conflua/hooks/`）
  - 测试与文档：`scripts/test_agent.py`、`docs/plan/20270101-rust-claude-session-hook.md`（新增）
- **红线核查（全部通过）**：
  - 主仓库工作区洁净（`git status --short` 为空）；
  - vendored `scripts/agent.py` 与 `src/conflua/` 零改动；
  - 顶层 `conflua --help` 不暴露 `hook` 与 `claude-session-start` 子命令，且 `hook` 执行路径跳过 tracing stderr 初始化以保持静默与低冷启；
  - `plugins/conflua/.claude-plugin/hooks.json` 零 Python（`python3`/`python`/`py`）引用，已彻底移除 `plugins/conflua/hooks/export_session_id.py`（除 `scripts/test_agent.py` 通用合成 demo 测试与历史归档文档外无任何生产引用）；
  - 打包态目录层级纠偏确认：实际打包布局为 `<sidecar_dir>/_internal/resources/plugins/conflua`（见 `scripts/desktop_build.py` 与 `crates/conflua-runtimes/src/plugin_sync.rs`），需上溯 4 级抵达 `<sidecar_dir>/conflua-cli[.exe]`，Plan 与 `hooks.json` 已正确采用 `${CLAUDE_PLUGIN_ROOT}/../../../../conflua-cli[.exe]`（纠正 Intent 文案中的 3 级笔误），并以 `case "$cand" in /../*|"") continue ;; esac` 防护空 `CLAUDE_PLUGIN_ROOT` 误击根目录；
  - `git diff --check` 无空白格式告警；T2 全部文档相对链接 0 断链、0 宿主机个人绝对路径泄露。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [crates/conflua-cli/src/commands/hook.rs](../../crates/conflua-cli/src/commands/hook.rs) 与 [crates/conflua-cli/tests/hook_claude_session_start.rs](../../crates/conflua-cli/tests/hook_claude_session_start.rs) 100% 行为对等复刻原 `export_session_id.py`：`Uuid::parse_str` 校验并规范化大写/紧凑 UUID 为小写连字符格式，自动创建父目录并以 LF 追加 `export CONFLUA_SESSION_ID='<uuid>'\n`；4 项单元测试 + 1 项子进程集成测试与独立实测验证空输入、非法 JSON、缺失/非字符串 `session_id`、单引号/换行/`$(whoami)` 等 9 类注入载荷、非 UTF-8 字节流、4 MiB 大 stdin、缺失 `CLAUDE_ENV_FILE` 及不可写父目录均以退出码 `0` 静默结束且零 stdout/stderr 输出。 |
| A02 | 通过 | [plugins/conflua/.claude-plugin/hooks.json](../../plugins/conflua/.claude-plugin/hooks.json) 零 Python 调用，`plugins/conflua/hooks/export_session_id.py` 及空目录已删除；端到端实测真实 `hooks.json` + `target/debug/conflua-cli` 覆盖：① 含空格的 4 级打包布局优先命中打包 `conflua-cli`（忽略 `$PATH` 诱饵）；② 无打包二进制时回退 `$PATH` 上的 `conflua`；③ 空 `CLAUDE_PLUGIN_ROOT` 且无 CLI 时跳过 `/../*` 并静默退出 `0`；④ 无 `CLAUDE_ENV_FILE` 时直接短路退出 `0`。 |
| A03 | 通过 | `scripts/agent.py` 零改动；`pytest scripts/test_agent.py -v`（49 passed）全绿；派生清单核验仅 `.claude-plugin/plugin.json` 含 `hooks` 字段，`.codex-plugin/plugin.json` 与 `.antigravity-plugin/plugin.json` 零污染；本机 `claude plugin validate plugins/conflua`、`agy plugin validate plugins/conflua`（`hooks 0`）与 `grok plugin validate plugins/conflua` 均校验通过；`make check` 与 `make test` 全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 红线核查（主仓 `git status`、`git diff 9b76c758 -- scripts/agent.py src/conflua/`、`git diff --check`、`export_session_id` 残留检索） | 全部通过：主仓洁净；`scripts/agent.py` 与 `src/conflua/` 零 diff；`git diff --check` 零问题；生产代码与插件目录零 `export_session_id` 引用。 |
| `cargo test -p conflua-cli --locked` | 通过（46 passed, 0 failed：44 项单元测试含 `commands::hook::tests` 4 项 + `desktop_host_logging` 1 项 + `hook_claude_session_start` 1 项）。 |
| `uv run --locked --no-sync pytest scripts/test_agent.py -v` | 通过（49 passed，含 `test_claude_session_start_hook_uses_rust_cli_without_python`、`test_claude_session_start_hook_wrapper_exits_silently_when_env_or_binary_missing` 与 `test_claude_only_hooks_isolated_from_agy_codex_and_grok_packages`）。 |
| 真实端到端实测（`hooks.json` + `target/debug/conflua-cli`） | 全部通过：① 顶层 `--help` 隐藏 `hook`/`claude-session-start`；② 含空格 4 级打包布局优先命中 `conflua-cli` 并保留既有行以 LF 追加规范 UUID；③ 删打包二进制后回退 `$PATH` `conflua` 并创建嵌套目录；④ 空 `CLAUDE_PLUGIN_ROOT` + 干净 PATH 静默退出 `0`；⑤ 非 UTF-8 字节流静默退出 `0` 无 panic；⑥ 4 MiB 合法 JSON（64.0ms）与 4 MiB 垃圾字节（32.4ms）均静默完成无阻塞。 |
| 本机插件校验（`claude plugin validate plugins/conflua`、`agy plugin validate plugins/conflua`、`grok plugin validate plugins/conflua`） | 全部通过：`claude` 返回 `✔ Validation passed`（识别 `hooks: SessionStart` Rust 命令）；`agy` 返回 `✔ Validation passed`（`hooks 0`）；`grok` 返回 `Plugin manifest is valid.`。注：`scripts/agent.py check` 因宿主机安装态注册了桌面端旧版 staging marketplace 来源而未用于判定本 worktree，仓库派生一致性已由 `scripts/test_agent.py` 中 `sync.check_derived_drift` 校验通过。 |
| `make check` | 通过（exit 0）：`mypy src tests`（588 文件）、`mypy migrations`（12 文件）、`mypy` 7 个维护脚本、`ruff check` / `ruff format --check`（1536 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest tests/unit scripts/test_agent.py`（1771 passed, 2 skipped）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 449 passed, 0 failed）。 |
| 文档相对链接与个人绝对路径扫描 | 通过：T2 涉及的 `docs/{intent,plan,verification}/20270101-rust-claude-session-hook.md` 相对链接 0 断链、0 个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A03` 与 `D01`–`D03` 全部满足，无阻塞项；本验收未执行 `git commit` / `git push`）。
- **低优先级观察项（非阻塞，记录备忘）**：
  - 顶层 `Cli` 的 `--timeout` 绑定了全局环境变量 `CONFLUA_HTTP_TIMEOUT`（`Option<f64>`）：实测当外部 shell 意外将 `CONFLUA_HTTP_TIMEOUT` 设为空串或非法非数字时，clap 会在进入 `Commands::Hook` 前以 exit 2 返回参数解析错误（属既有全局 CLI 行为，正常环境不触发；后续如有需要可为 `hook claude-session-start` 增加最早期 fast-path）。
  - `hook.rs` 中 `reader.read_to_string` 未设字节上限（与原 `export_session_id.py` 的 `stream.read()` 对等，实测 4 MiB 负载 32–64ms 完成无阻塞）；后续若需额外防异常超大流内存放大，可增加合理上限（如 1 MiB）。
  - Windows 原生 Git Bash 下的 `hooks.json` 路径展开与 `.exe` 探测在 macOS 环境已完成 POSIX 语法、双引号保护与 LF 换行审查，后续由 Windows CI 实机持续保障。
