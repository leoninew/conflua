# Plan / 计划：macos-desktop-shell-env

最后修改时间: 2026-12-12 11:10:43

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261212-macos-desktop-shell-env.md`
- 已确认范围：macOS 冻结桌面进程登录 Shell 环境补全、四大运行时 CLI 启动一致性排查与修复（`grok`/`agy` 回退路径及 `stdin=DEVNULL`）、单测与 macOS 制品重建验证。
- 验收编号：`A01`、`A02`、`A03`、`A04`。

## Technical decisions / 技术设计与决策

1. **新增 macOS 登录 Shell 环境补全模块（`src/conflua/bootstrap/shell_env.py`）**：
   - Shell 解析顺序：`environ["SHELL"]` → `pwd.getpwuid(os.getuid()).pw_shell` → `/bin/zsh` / `/bin/bash` / `/bin/sh`。
   - 探针命令使用外部工具 `/usr/bin/printf` + `/usr/bin/env` 包裹唯一标记 `_START_MARKER` / `_END_MARKER`，兼容 `zsh`、`bash`、`ksh`、`fish`、`sh`；在剥离 `PYTHONHOME`、`PYTHONPATH`、`DYLD_*`、`_PYI_*`、`_MEIPASS` 后的干净环境、以 `HOME` 为工作目录、设置 `stdin=DEVNULL` 与 `start_new_session=True` 执行。
   - 优先以 `-lic`（5s 超时）探针交互+登录环境，失败或缺少标记时回退 `-lc`（3s 超时）；任何异常仅记警告日志，不阻断桌面启动。
   - `PATH` 合并：当现行 `PATH` 仅包含 macOS 系统目录集合（`/usr/bin`、`/bin`、`/usr/sbin`、`/sbin`）时，按 `shell PATH → current PATH → 存在磁盘的常见回退目录` 去重合并；否则按 `current PATH → shell PATH → 回退目录` 合并以尊重调用方显式顺序。
   - 其他环境变量：仅导入 `key not in target_env` 且非忽略表/忽略前缀（`_`、`CONFLUA_`、`PYINSTALLER_`、`DYLD_`、`LD_`）的键。
2. **接入桌面启动入口（`src/conflua/bootstrap/desktop.py`）**：
   - 在 `run_desktop()` 中紧随 `configure_logging(active_user_root)` 后、配置加载与 `LocalApiServer` / `start_plugin_sync` 启动前，仅当 `sys.platform == "darwin" and getattr(sys, "frozen", False)` 时调用 `hydrate_macos_shell_environment()`。
3. **对齐 `claude` / `grok` / `agy` CLI 查找与子进程健壮性**：
   - 核查结论：`codex`、`claude`、`grok`、`agy` 全部通过 `child_environment(...)` 继承 `os.environ`，补全后均受益于完整 `PATH` 与环境变量；`claude` 已有 `~/.local/bin/claude` 回退。
   - 在 `src/conflua/infrastructure/acp/rpc.py` 中新增 `_fallback_acp_executable(command_name)`，当 `shutil.which(command[0])` 为空时，为 `grok` 回退 `~/.grok/bin/grok`，为 `agy` 回退 `~/.gemini/antigravity/bin/agy`（macOS 同时回退 `~/Library/Application Support/Antigravity/bin/agy`）。
   - 在 `src/conflua/infrastructure/grok/driver.py` 与 `src/conflua/infrastructure/antigravity/dialect.py` 的 `load_cli_models` 中显式补充 `stdin=subprocess.DEVNULL`，与 `codex`/`claude` 保持一致。
4. **兼容性与回滚**：
   - 不改动公开接口与持久化格式，不引入新依赖；回滚仅需撤销本次文件改动并重建制品。

## Implementation steps / 实施步骤

1. 新增 `src/conflua/bootstrap/shell_env.py` 并在 `src/conflua/bootstrap/desktop.py` 中接入。
2. 审校 `claude`、`grok`、`agy` 与 `plugin_sync.py`，在 `src/conflua/infrastructure/acp/rpc.py`、`src/conflua/infrastructure/grok/driver.py`、`src/conflua/infrastructure/antigravity/dialect.py` 及 `shell_env.py` 补齐 `grok`/`agy` 回退路径与 `stdin=DEVNULL`。
3. 新增 `tests/unit/bootstrap/test_shell_env.py`，更新 `tests/unit/bootstrap/test_desktop.py` 与 `tests/unit/infrastructure/acp/test_rpc_and_session.py`。
4. 运行 `mypy`、`ruff`、全量后端单元测试、干净环境实测 `codex`/`claude` 与 PyInstaller 重新打包 + `--smoke` 校验。

## Tasks and coordination / 子任务与协调

小变更在本计划直接记录实施与验证安排，不拆分子任务。

- 方案修订、权威协调根与主责：`/Users/hui/Documents/SourceCodes/conflua`（基线 `033fb80`），主会话直接完成排查、实施与验证。
- 阶段授权：主会话用户指令排查 Codex CLI 启动失败、审校 `claude`/`grok`/`agy` 同类问题并补齐 SpecFlow 任务记录。

## Checks and review / 检查与审查记录

- 检查入口：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`、LaunchServices 干净环境实测、`pyinstaller` + `scripts/binary.py` + `--smoke`。
- 审查结论：详见 `docs/verification/20261212-macos-desktop-shell-env.md`。
