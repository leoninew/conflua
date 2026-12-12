# Verification / 验证：macos-desktop-shell-env

最后修改时间: 2026-12-12 11:14:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261212-macos-desktop-shell-env.md`
- 计划文档：`docs/plan/20261212-macos-desktop-shell-env.md`
- 代码基线：`033fb80`
- 实际变更文件：
  - `src/conflua/bootstrap/shell_env.py`（新增）
  - `src/conflua/bootstrap/desktop.py`
  - `src/conflua/infrastructure/acp/rpc.py`
  - `src/conflua/infrastructure/grok/driver.py`
  - `src/conflua/infrastructure/antigravity/dialect.py`
  - `tests/unit/bootstrap/test_shell_env.py`（新增）
  - `tests/unit/bootstrap/test_desktop.py`
  - `tests/unit/infrastructure/acp/test_rpc_and_session.py`
- 范围对齐：全部改动均在意图与计划范围内；注：工作区另有用户未提交的 `.gitignore` 变更，本轮未触碰。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/bootstrap/test_shell_env.py` 5 项单测全部通过，覆盖极简系统 `PATH` 以登录 Shell 优先合并、自定义 `PATH` 顺序保留、`-lic` 超时自动回退 `-lc`、探针失败时回退 `~/.local/bin` 与 `~/.grok/bin` 等目录、变量白黑名单与已有键保护，以及非 Darwin 平台无副作用。 |
| A02 | 通过 | `tests/unit/bootstrap/test_desktop.py::test_desktop_starts_plugin_sync_only_when_frozen` 验证仅当 `frozen=True` 且 `sys.platform == "darwin"` 时调用 `hydrate_macos_shell_environment()`，在 `configure_logging()` 后、`LocalApiServer` 与 `start_plugin_sync()` 前执行。 |
| A03 | 通过 | 逐一审计 `codex`/`claude`/`grok`/`agy`：四者均经 `child_environment(...)` 继承 `os.environ`；`claude` 已有 `~/.local/bin/claude` 回退；`tests/unit/infrastructure/acp/test_rpc_and_session.py::test_resolve_acp_command_falls_back_to_user_local_install_paths` 验证 `resolve_acp_command` 为 `grok`（`~/.grok/bin/grok`）与 `agy`（`~/.gemini/antigravity/bin/agy` 及 macOS Application Support 目录）回退生效；`grok/driver.py` 与 `antigravity/dialect.py` 已补齐 `stdin=subprocess.DEVNULL`。 |
| A04 | 通过 | 全量 `mypy`、`ruff`、`pytest tests/unit`（1019 passed）与 `pyinstaller` + `scripts/binary.py` + `--smoke` 通过；在 `env -i ... PATH=/usr/bin:/bin:/usr/sbin:/sbin` 模拟 LaunchServices 环境下实测：补全前 `shutil.which('codex')` 与 `shutil.which('claude')` 均为 `None`，补全后成功解析并执行 `codex --version`（`codex-cli 0.177.3`）与 `claude --version`（`2.1.337 (Claude Code)`）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过：`Success: no issues found in 406 source files` |
| `uv run --locked --no-sync mypy migrations` | 通过：`Success: no issues found in 8 source files` |
| `uv run --locked --no-sync ruff check .` | 通过：`All checks passed!` |
| `uv run --locked --no-sync ruff format --check .` | 通过：`928 files already formatted` |
| `uv run --locked --no-sync pytest tests/unit` | 通过：`1019 passed in 9.34s` |
| 模拟 LaunchServices 干净环境实测 `codex` 与 `claude` | 通过：补全后分别解析到 `/Users/hui/.vfox/sdks/nodejs/bin/codex`、`claude` 与 `node`，`--version` 退出码均为 0 |
| `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath dist --workpath build/pyinstaller packaging/conflua.spec && uv run --locked --no-sync python scripts/binary.py && uv run --locked --no-sync python scripts/binary.py --smoke` | 通过：生成 `dist/conflua-0.162.0-macos-arm64.zip`，`Packaged CLI and stdio MCP smoke checks passed` |
| 本机 `grok` / `agy` 真机启动与前端 `web` 检查 | 未运行：本机未安装 `grok` 与 `agy` 可执行文件（已由单元测试覆盖回退路径）；本次未修改 `web/` 目录 |

## Risks and conclusion / 风险与结论

- `A01`–`A04` 均已满足；`codex`、`claude`、`grok`、`agy` 四个运行时在 macOS 桌面构建制品下的 `PATH` / 环境变量缺失与用户目录回退一致性问题已统一修复。
- 待确认事项：
  1. 请将新构建的 `dist/Conflua.app` 覆盖安装到 `/Applications/Conflua.app` 后重启，在设置页复核 Codex / Claude CLI 启动与模型列表加载。
  2. `grok` / `agy` 的实机回退表现可在安装了对应 CLI 的环境中进一步确认。
- 建议提交信息：`fix(desktop): hydrate macOS login shell environment and align ACP CLI fallbacks`
