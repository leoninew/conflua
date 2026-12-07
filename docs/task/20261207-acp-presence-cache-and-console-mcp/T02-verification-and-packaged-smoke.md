# Task T02 / 任务 T02：独立全量测试、隔离实机打包冒烟与验收报告

最后修改时间: 2026-12-07 16:22:00

## References / 引用

- Intent: `docs/intent/20261207-acp-presence-cache-and-console-mcp.md`
- Plan: `docs/plan/20261207-acp-presence-cache-and-console-mcp.md`
- 依赖任务：`T01`、`R01`

## Scope and ownership / 范围与职责

- 负责人：`测试`
- 覆盖验收标准：`A04`（及对 `A01`–`A03` 的独立终验）
- 输出文档：
  - `docs/verification/20261207-acp-presence-cache-and-console-mcp.md`
  - 回填本文档「进展与交付」小节
- 严禁事项：
  - **绝对禁止对 `dist/conflua` 执行 PyInstaller 构建或删除操作**（用户本机桌面端与当前协作会话正运行于 `dist/conflua/conflua.exe`）。
  - 验收打包必须输出到隔离目录（例如 `build/verify-dist` + `build/verify-pyinstaller`），并在完成后彻底清理临时目录，确保 `git status` 无临时残留。
  - 不修改业务源码、不改动用户主目录（`~/.gemini`、`~/.codex`、`~/.conflua`）、不执行 `git commit` / `git push`。

## Verification checklist / 验收项

1. **全量后端质量门禁与测试**：
   - `uv run --locked --no-sync mypy src tests`
   - `uv run --locked --no-sync mypy migrations`
   - `uv run --locked --no-sync ruff check .`
   - `uv run --locked --no-sync ruff format --check .`
   - `uv run --locked --no-sync pytest`
   - `git diff --check`
2. **隔离目录实机 Windows 打包与冒烟验证**：
   - 确认 `web/dist` 已存在（无需重复改写前端；若需检查则只读核对）。
   - 执行隔离构建：
     `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath build/verify-dist --workpath build/verify-pyinstaller packaging/conflua.spec`
   - 执行打包校验与全链路冒烟：
     `uv run --locked --no-sync python scripts/binary.py --package build/verify-dist/conflua --smoke`
   - 独立核验隔离产物目录结构与关键行为：
     - 顶层 `build/verify-dist/conflua/` 仅存在 `conflua.exe`、`conflua.com` 与 `_internal/`（无第二份顶层 `.exe`）。
     - PE 子系统实测：`conflua.exe` 为 `2`（`IMAGE_SUBSYSTEM_WINDOWS_GUI`），`_internal/conflua-cli.exe` 为 `3`（`IMAGE_SUBSYSTEM_WINDOWS_CUI`）。
     - `_internal/resources/plugins/conflua/` 存在 `.mcp.json`、`plugin.json`、`.codex-plugin/plugin.json`、`.claude-plugin/plugin.json` 与 `skills/`，且**不存在** `mcp_config.json`。
     - 通过 `build/verify-dist/conflua/conflua.com --version` 与 `build/verify-dist/conflua/_internal/conflua-cli.exe --version` 实测同步标准输出与退出码 `0`。
3. **Antigravity 插件校验**：
   - 执行 `agy plugin validate plugins/conflua`（若本机 `agy` 可用），确认移除 `mcp_config.json` 后插件清单校验通过。
4. **清理与落盘**：
   - 删除 `build/verify-dist` 与 `build/verify-pyinstaller`。
   - 产出 `docs/verification/20261207-acp-presence-cache-and-console-mcp.md` 并回填本文档「进展与交付」。

## Progress and delivery / 进展与交付

- 2026-12-07 按频道 `#92` 接手 `#25`，验收基线为 `develop@71b5a70` 上 `#23` 的工作区交付与 `#24` 审查结果。
- mypy 两组、Ruff 两项、`git diff --check` 通过。默认 pytest 928 项通过，集成与并发测试另有 24 项通过。Windows 隔离构建与 CLI、stdio MCP 冒烟通过，PE 子系统为 GUI `2`、CUI `3`，两个版本入口均输出 `conflua, version 0.128.3` 并退出 `0`。`agy` 校验通过，识别 3 个技能、0 个插件 MCP 服务。
- 命令与逐项证据见 `docs/verification/20261207-acp-presence-cache-and-console-mcp.md`。
- 已确认隔离包进程退出，`build/verify-dist` 与 `build/verify-pyinstaller` 均已删除，`git status` 无构建临时项。A01–A04 均通过。
