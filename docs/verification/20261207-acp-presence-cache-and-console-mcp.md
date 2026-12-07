# Verification / 验证：ACP 摘要缓存、Windows 控制台入口与 Antigravity 插件

最后修改时间: 2026-12-07 16:22:00

## Review status / 审查状态

Accepted（主责架构终验审定通过，2026-12-07）

## Scope and integration / 范围与集成

- `#25`（`F-T02`）按频道 `#92` 对 `develop@71b5a70` 上 `#23` 的工作区变更执行独立验收，前置审查为 `#24`。验收依据为同名意图的 `A01`–`A04` 与任务文档 `T02-verification-and-packaged-smoke.md`。
- Windows x64、Python 3.12.12、PyInstaller 6.22.3。复用已有 `web/dist`，构建输出到 `build/verify-dist`，工作目录和 PyInstaller 缓存位于 `build/verify-pyinstaller`。冒烟及 `agy` 校验使用进程级隔离的用户目录变量，运行中的 `dist/conflua` 保持原状。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据 |
| --- | --- | --- |
| A01 | 通过 | ACP 单测覆盖离线摘要缓存命中、TTL 过期和显式刷新、并发合并、等待后取消，以及会话生命周期与实时 worker 活动行为。巡检频率按测试中的时钟与调用计数核验。 |
| A02 | 通过 | 实包顶层仅含 `conflua.exe`、`conflua.com` 和 `_internal/`。独立读取 PE 头得到 GUI 主程序子系统 `2`、`_internal/conflua-cli.exe` 子系统 `3`。两个控制台入口的 `--version` 同步返回 `conflua, version 0.128.3`，退出码均为 `0`，标准错误为空。包内 CLI 参数与 stdio MCP 冒烟通过。 |
| A03 | 通过 | 冻结资源中的 `.mcp.json`、`plugin.json`、`.codex-plugin/plugin.json`、`.claude-plugin/plugin.json` 和 `conflua`、`lead`、`specflow` 三个技能齐全。`mcp_config.json` 不存在。`agy` 校验通过，识别 3 个技能、0 个插件 MCP 服务。 |
| A04 | 通过 | mypy、Ruff、pytest、Git 差异检查和 Windows 隔离打包全绿。已清理两处隔离目录。 |

## Check results / 检查结果

| 实跑命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 388 个源文件，零错误。 |
| `uv run --locked --no-sync mypy migrations` | 8 个文件，零错误。 |
| `uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .` | 均退出 `0`，862 个文件符合格式。 |
| `uv run --locked --no-sync pytest` | `pyproject.toml` 默认发现 `tests/unit`，928 项通过，27.47 秒。 |
| `uv run --locked --no-sync pytest -q tests/integration tests/thread` | 补齐默认发现范围以外的两套测试，24 项通过，2.97 秒。合计 952 项。 |
| `git diff --check` | 退出 `0`。清理后 `git status --short --branch -uall` 仅见实施交付文件与验证文档。 |
| `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath build/verify-dist --workpath build/verify-pyinstaller packaging/conflua.spec` | 退出 `0`，约 68 秒，生成 Windows x64 隔离产物。PyInstaller 报告可选后端等隐藏导入的警告。 |
| `uv run --locked --no-sync python scripts/binary.py --package build/verify-dist/conflua --smoke` | 退出 `0`。GUI、shim、CUI 三个入口的帮助 stdout 与非法参数 stderr、退出码 `2` 检查通过。CUI 的 MCP `initialize`、`tools/list` 和关闭 stdin 后干净退出均通过。 |
| `agy plugin validate plugins/conflua` | 退出 `0`。校验提示 `.mcp.json` 不由 Antigravity 加载，符合插件去重后的预期。 |

## Risks and conclusion / 风险与结论

- `Get-CimInstance` 确认隔离包进程已退出。逐一按已核对的绝对路径清理，`Test-Path` 确认 `build/verify-dist` 与 `build/verify-pyinstaller` 均已删除。
- `#25` 的 A01–A04 均通过，报告交主责审定。
