# Plan / 计划：rust-claude-session-hook

最后修改时间: 2027-01-01 00:58:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-claude-session-hook.md](../intent/20270101-rust-claude-session-hook.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T2`（`0SPX3SSMM0F9Z`）
- 验收标准映射：`A01`–`A03`、`D01`–`D03`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `9b76c758`）

## Technical decisions / 技术设计与决策

1. **Rust CLI 隐藏子命令 `conflua hook claude-session-start`（`A01` / `D01`）**：
   - 在 `crates/conflua-cli/src/commands/hook.rs` 新增子命令模块，并在 `crates/conflua-cli/src/main.rs` 的 `Commands` 枚举注册 `#[command(hide = true)] Hook(hook::HookArgs)`，保持顶层 `--help` 输出与既有 CLI 契约 100% 一致；
   - 实现与原 `plugins/conflua/hooks/export_session_id.py` 完全对等的纯函数与入口：
     - `extract_session_id(raw_stdin: &str) -> Option<String>`：解析 JSON 对象读取字符串字段 `session_id`，去首尾空白后使用 `uuid::Uuid::parse_str` 严格校验并输出小写连字符规范 UUID（`hyphenated().to_string()`），彻底拒绝注入字符与非法格式；
     - `append_session_env(env_file: &Path, session_id: &str) -> bool`：自动创建父目录，以追加方式写入 `export CONFLUA_SESSION_ID='<uuid>'\n`（固定 LF 换行，跨平台兼容 macOS/Linux/Windows Git Bash）；
     - 入口 `run_claude_session_start()`：读取 `CLAUDE_ENV_FILE`（空或缺失直接返回退出码 `0`）、读取 stdin；任何 JSON 解析失败、非 UUID、环境变量缺失或文件读写失败均**静默返回退出码 `0` 且零 stdout/stderr 输出**。
   - 补充 `crates/conflua-cli` 单元测试与子进程测试，覆盖大小写/紧凑 UUID 规范化、保留既有文件内容追加、全部 9 类非法/注入载荷、缺失 `CLAUDE_ENV_FILE`、以及只读目录静默失败。
2. **`plugins/conflua/.claude-plugin/hooks.json` 零 Python 包装与四级路径解析（`A02` / `D02`）**：
   - 删除 `plugins/conflua/hooks/export_session_id.py`（及空目录 `plugins/conflua/hooks/`）；
   - 更新 `plugins/conflua/.claude-plugin/hooks.json` 的 `SessionStart` 命令为纯 POSIX shell 包装（零 `python3`/`python`/`py` 引用，所有路径双引号保护空格）：
     1. `test -n "${CLAUDE_ENV_FILE:-}" || exit 0;`
     2. 优先探测打包桌面相邻 CLI（打包态 `${CLAUDE_PLUGIN_ROOT}` 位于 `<backend>/_internal/resources/plugins/conflua`，上溯 4 级即 `<backend>/conflua-cli[.exe]`）：依次检查 `"${CLAUDE_PLUGIN_ROOT}/../../../../conflua-cli"` 与 `"${CLAUDE_PLUGIN_ROOT}/../../../../conflua-cli.exe"`（`-x` 可执行文件）；
     3. 其次检查 `$PATH` 上的 `conflua`、`conflua-cli`（`command -v`）；
     4. 命中即 `exec "$bin" hook claude-session-start`，均未找到则静默 `exit 0`。
   - 核对并同步更新 `plugins/conflua/skills/` 或相关文档（如有引用 `export_session_id.py`）。
3. **测试与插件校验适配（`A03` / `D03`）**：
   - 保持 vendored `scripts/agent.py` 零改动；
   - 更新 `scripts/test_agent.py` 中原针对 `plugins/conflua/hooks/export_session_id.py` 的两个 Conflua Hook 测试：
     - 验证 `hooks.json` 不包含 `python`/`export_session_id.py`、包含 `hook claude-session-start` 与 `${CLAUDE_PLUGIN_ROOT}/../../../../conflua-cli`；
     - 在非 Windows 环境用含空格临时目录实测 `hooks.json` 包装命令的打包态优先解析、`$PATH` 回退解析、无 `CLAUDE_ENV_FILE` 静默退出与无可执行文件静默退出（不依赖提前 `cargo build`）；
     - 保留原有 `test_claude_only_hooks_isolated_from_agy_codex_and_grok_packages` 通用隔离用例不变；
   - 若本机已安装 `claude`/`agy`/`grok` CLI，验证插件清单合法性（或记录不可用项）。

## Implementation steps / 实施步骤

1. 在 `crates/conflua-cli/src/commands/hook.rs`、`commands/mod.rs`、`main.rs` 实现 `conflua hook claude-session-start` 及完整单元测试（含真实二进制子进程验证）；
2. 更新 `plugins/conflua/.claude-plugin/hooks.json`，删除 `plugins/conflua/hooks/export_session_id.py`（核查全仓无遗留引用）；
3. 更新 `scripts/test_agent.py` 对应 Conflua Hook 测试，运行全量门禁与单测。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make check`
  - `make test`
  - `cargo test -p conflua-cli --locked`
  - `uv run --locked --no-sync pytest scripts/test_agent.py -v`
  - `grep -rn "export_session_id" plugins/ crates/ scripts/ tests/`（除 `scripts/test_agent.py` 通用合成 demo 测试外无生产引用）
  - `git diff --check`
