# Intent / 意图：desktop-plugin-sync-hardening

最后修改时间: 2026-12-16 07:55:00

## Review status / 审查状态

Accepted（依据 2026-12-16 Conflua 频道 `0SHQWAJKG02B9` 消息 `seq: 31` 核查需求、`seq: 32` 实机审计报告及 `seq: 33` 用户指令「更新之前的设计文和任务文档，拉起成员 agy + neon 派发修复任务、统筹和验收」直接推进）

## Background and goals / 背景与目标

- **历史背景与演进**：
  - 冻结态桌面端启动同步内置 `conflua` 插件（Skill + MCP）最初设计于归档记录 [20261130-packaged-skill-mcp-readiness.md](../archives/intent/20261130-packaged-skill-mcp-readiness.md) 与 [T03-startup-skill-mcp-version-sync.md](../archives/task/20261130-packaged-skill-mcp-readiness/T03-startup-skill-mcp-version-sync.md)，后续陆续扩展至 Codex、Antigravity（`agy`）、Claude Code、Grok Build 四端，并在 [20261207-acp-presence-cache-and-console-mcp.md](../archives/intent/20261207-acp-presence-cache-and-console-mcp.md) 中明确 Windows 冻结态统一使用 `_internal/conflua-cli.exe`、以及 `agy` 插件按设计移除 `mcp_config.json`（托管会话由 ACP 动态注入 MCP，避免双开）。
- **2026-12-16 实机审计暴露的问题**：
  1. **`agy` Windows 升级被目录锁拦死（高，已在本机实锤复现）**：本机 `0.186.0` 启动同步时 Codex 与 Grok 成功，但 `agy` 失败并卡在旧版 `0.180.0`。复现报错为 `moving the installed plugin C:\Users\...\plugins\conflua aside: rename ... Access is denied.`。原因是 Windows 上只要有 Antigravity IDE / `agy` 会话 / `language_server` 持有目录句柄，`agy plugin install` 尝试重命名旧目录就会被拒。同仓 `scripts/agent.py` 已实现 Windows 锁重试 + 原地文件同步回退，但 `src/conflua/bootstrap/plugin_sync.py` 尚未具备。
  2. **子进程 `stderr` 被吞掉（中）**：`HostCli.run()` 失败仅抛出 `exited with status N`，导致 `conflua.log` 看不到真实错误原因（如 `Access is denied`），排障困难。
  3. **同版本移动绿色包目录导致 MCP 路径失效无法自愈（中）**：`plugin_sync.py` 在 `installed_version >= bundled_version` 时直接跳过；若用户搬迁绿色包目录且版本号未变，Codex / Claude / Grok 中已登记的绝对路径 `mcp.json` 会继续指向已被删除的旧路径。
  4. **Codex 旧 marketplace 目录被删除时无容错（中）**：`_codex_install()` 更新前无条件调用 `_check_marketplace(old_stage)`（未像 Claude 先判断 `old_stage.exists()`），一旦历史 `plugin-stage` 或旧仓库目录被删会直接抛 `FileNotFoundError` 阻塞同步。
  5. **Grok 同步升级未保留禁用状态（低）**：`_sync_host()` 跳过了 `grok` 的禁用态检测与恢复，若用户主动在 Grok 禁用 `conflua` 插件，升级后会被重新启用。
- **目标**：在不破坏现有四端契约、不越权修改非 `conflua` 插件、不引入不必要写入的前提下，系统性补齐 `src/conflua/bootstrap/plugin_sync.py` 的上述 5 项可靠性缺陷，并通过单元测试与隔离宿主实测完成验收。

## Scope / 范围

- **范围内**：
  - 补齐并更新历史归档文档索引与本轮活跃 SpecFlow 文档（`docs/intent/`、`docs/plan/`、`docs/task/`、`docs/verification/`）。
  - 修改 `src/conflua/bootstrap/plugin_sync.py` 与 `tests/unit/bootstrap/test_plugin_sync.py`。
  - 使用隔离目录对 Codex / Claude Code / Grok Build 与 Windows `agy` 锁回退路径进行实测验证，并运行后端质量门禁。
- **范围外（Non-goals）**：
  - 不改变 `agent.json` 中 `agy` MCP 为 `null` 的既有架构决策（`agy` 插件仅分发 Skill，Conflua 托管会话由 `AcpRuntimeAdapter` 动态注入 `conflua-cli.exe mcp`）。
  - 不改变“仅冻结态 GUI 启动触发 `start_plugin_sync()`、源码开发态不触发”的边界。
  - 不自动删除 `~/.conflua/plugin-stage/` 历史目录（避免误删仍被未同步/失败宿主引用的旧目录）。
  - 不改动前端（`web/`）、Android（`mobile/`）、Go Gate（`gate/`）、数据库迁移、`packaging/conflua.spec` 或 `scripts/agent.py`。
  - 测试与验收过程严禁污染用户真实 `~/.codex`、`~/.claude`、`~/.grok`、`~/.gemini` 配置目录；未经用户明确授权不执行 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- **A01（`agy` Windows 目录锁重试与原地同步回退）**：在 Windows（`sys.platform == "win32"`）上，当 `agy plugin install` 因 `Access is denied` 或 `being used by another process` 失败时，先在剩余超时预算内执行有限次短退避重试；若仍失败且已安装目录通过安全核验（绝对路径、非符号链接/联接点、目录名为 `conflua` 且包含有效的 `.antigravity-plugin/plugin.json` 且 `name == "conflua"`），则回退至原地文件同步（跳过内容一致文件、原子替换变更文件、清理过期文件与空目录、不跟随符号链接），记录告警日志并继续完成启用态保留与版本确认。
- **A02（子进程失败错误摘要）**：`HostCli.run()` 在子进程非零退出时，提取精炼有界的 `stderr`（`stderr` 为空时回退 `stdout`，最多 3 行且截断在 300 字符内）附入 `RuntimeError` 消息，确保 `conflua.log` 清晰可见根因且不刷屏。
- **A03（同版本失效 MCP 路径自愈且不破坏只读快路径）**：当 `installed_version == bundled_version` 且宿主为 `codex` / `claude` / `grok` 时，若当前可执行文件存在且检测到已安装插件中 `conflua` MCP 配置的 `command` 为**磁盘上已不存在的绝对路径**（或 Codex 已安装插件 `source.path` 已不存在），则触发同版本自愈刷新（Codex 重指市场并刷新缓存、Claude 重指市场并 `uninstall` + `install` 且保留 `enabled`、Grok 走 `uninstall --confirm --keep-data` + `install --trust`）；当路径有效、命令为裸命令名（如 `"conflua"`）、版本更高或记录缺少路径字段时，仍严格保持只读跳过（不创建 `plugin-stage`、不调用写命令）。
- **A04（Codex 缺失 `old_stage` 目录容错）**：`_codex_install()` 在重定向 `conflua-local` 市场源前，仅当 `old_stage.exists()` 时执行 `_check_marketplace(old_stage)`（保留“不劫持含其他插件的自定义市场”安全守卫）；当 `old_stage` 已被删除时允许安全重定向至新 `stage`，不再因 `FileNotFoundError` 失败。
- **A05（Grok 禁用状态保留）**：同步前识别 Grok 插件是否处于禁用态（以真实 `grok plugin list --json` 字段为准），在升级或修复重装后按需执行 `grok plugin disable conflua` 还原禁用态并在回查校验中确认。
- **A06（质量门禁与隔离实测验收）**：后端 `mypy src tests`、`ruff check .`、`ruff format --check .`、`pytest tests/unit/bootstrap/test_plugin_sync.py` 及全量后端 `pytest tests/unit`、`git diff --check` 全绿；在隔离目录完成 Codex / Claude / Grok 真实 CLI 行为验证与 `agy` 原地同步回归验证，并落盘 `docs/verification/20261216-desktop-plugin-sync-hardening.md`。

## Workload and decomposition / 工作量与拆分

- 本次修复全部收敛于 `src/conflua/bootstrap/plugin_sync.py` 与 `tests/unit/bootstrap/test_plugin_sync.py` 两个核心文件，改动高内聚且无跨模块写冲突。按 `Lead` 协作约定拆为单实现子任务 `T01` 派发给 `agy + gemini-4-neon` 成员实施，由主责统筹审查 diff、独立复核测试并产出整体验证报告。

## Questions and decisions / 未决问题与决定

- **D01（历史文档处理方式）**：原始 `20261130-packaged-skill-mcp-readiness` 记录已于 2026-12-14 归档至 `docs/archives/`；本次同步在归档的 Intent/Plan/T03 末尾补充 2026-12-16 修订与续作索引，同时在活跃 `docs/{intent,plan,task,verification}/` 下以 `20261216-desktop-plugin-sync-hardening` 维护完整可执行 SpecFlow 记录，兼顾历史追溯与当前目录规范。
- **D02（同版本自愈触发条件）**：仅对“同版本 + MCP `command` 为已失效绝对路径”触发修复，绝不对“路径仍存在但位置不同”或“裸命令名 `conflua`”强行覆写，避免误伤开发者源码挂载或破坏既有只读不变量。
- **D03（不自动清理历史 `plugin-stage`）**：4 个宿主并发且可能部分跳过/失败，保守保留旧 `plugin-stage` 目录以免破坏其他尚未切换的宿主市场根。

## Risks and review / 风险与审查记录

- **风险 1（隔离测试误触真实 `agy` 目录）**：实测确认 `agy` CLI 忽略 `GEMINI_CONFIG_DIR`/`AGY_CONFIG_DIR`（读取 `USERPROFILE`）；实测中严禁直接对真实用户目录执行 `agy plugin install`，`agy` 锁冲突与原地同步通过单元测试与独立临时目录验证。
- **风险 2（Codex/Claude 同版本缓存覆盖行为）**：`claude plugin update` 与 `codex plugin add` 在版本号相同时可能跳过缓存更新，实施阶段须在隔离 `CLAUDE_CONFIG_DIR` / `CODEX_HOME` 实测确认并采用可靠的刷新命令序列。
- **授权来源**：Conflua 频道 `0SHQWAJKG02B9` 消息 `seq: 33`（用户明确要求更新 SpecFlow 文档、拉起 `agy + neon` 成员派发修复任务并由主责统筹验收）。
