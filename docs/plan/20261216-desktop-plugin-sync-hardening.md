# Plan / 计划：desktop-plugin-sync-hardening

最后修改时间: 2026-12-16 08:09:30

## Review status / 审查状态

Accepted（依据 2026-12-16 Conflua 频道 `0SHQWAJKG02B9` `seq: 33` 用户连续推进授权，同步接受本计划及 `T01` 子任务方案）

## Intent basis / 意图依据

- 关联意图：[20261216-desktop-plugin-sync-hardening.md](../intent/20261216-desktop-plugin-sync-hardening.md)（`Accepted`）
- 历史依据与已补记修订索引：[20261130-packaged-skill-mcp-readiness.md](../archives/plan/20261130-packaged-skill-mcp-readiness.md)、[T03-startup-skill-mcp-version-sync.md](../archives/task/20261130-packaged-skill-mcp-readiness/T03-startup-skill-mcp-version-sync.md)
- 覆盖验收标准：`A01`–`A06`

## Technical decisions / 技术设计与决策

### 1. 子进程错误摘要（A02）
- 在 `src/conflua/bootstrap/plugin_sync.py` 新增 `_summarize_output(stderr: str | None, stdout: str | None) -> str`（复用 `codex/rpc.py` 的精炼风格：优先 `stderr`，为空回退 `stdout`，清洗空白行并压缩行内空白，最多保留 3 行以 `" | "` 拼接，总长度上限 300 字符）。
- `HostCli.run()` 非零退出时抛出 `RuntimeError(f"{' '.join(args[:3])} exited with status {completed.returncode}: {detail}")`（无输出时维持原格式），既提升日志可诊断性，又为 `agy` Windows 锁错误识别提供可靠信号。

### 2. `agy` Windows 目录锁重试与原地文件同步回退（A01）
- 抽取 `_agy_install(host: HostCli, plugin: Path, installed: dict[str, Any] | None, enabled: bool | None) -> None`：
  1. 先执行 `host.run("plugin", "validate", str(plugin))`。
  2. 尝试 `host.run("plugin", "install", str(plugin))`；若失败且满足 Windows 瞬态锁特征（`sys.platform == "win32"` 且错误文本小写包含 `"access is denied"` 或 `"being used by another process"`）：
     - 在 `host.deadline` 剩余预算允许前提下，短退避重试至多 `AGY_LOCK_RETRIES = 3` 次（退避 `0.25 * attempt` 秒，调用 `time.sleep`，若剩余时间不足以等待并执行命令则直接跳出重试进入回退）。
     - 若重试仍遇锁且 `installed` 非空，校验 `installed_path = _normalize_reported_path(installed.get("path"))`：
       - 必须为绝对路径、存在且为普通目录（非符号链接/Windows junction，复用 `os.lstat` + `is_symlink` / `is_junction` / `FILE_ATTRIBUTE_REPARSE_POINT` 判断）；
       - 目录名 `installed_path.name == "conflua"` 且 `(installed_path / AGY_PLUGIN_MANIFEST).is_file()` 且 JSON `name == "conflua"`；
       - 通过核验后调用 `_sync_directory_in_place(plugin, installed_path)` 并记录 `logger.warning(...)`。
     - 不满足锁条件或目录安全核验不通过时，原样抛出原异常，绝不越界写未知目录。
  3. `_sync_directory_in_place(source: Path, destination: Path)`：
     - 不跟随符号链接遍历 `source`（`os.walk(..., followlinks=False)`），仅拷贝普通文件；
     - 对目标文件先对比字节内容，**字节一致直接跳过**（减少对被占只读文件的写接触）；
     - 变更文件先写同目录随机临时文件再 `tmp.replace(dest)`（遇 `PermissionError` 做短退避重试 `WINDOWS_LOCK_RETRIES = 5`）；
     - 自底向上清理 `destination` 中不再存在于 `source` 的残留文件（同样做短退避重试）和已变空的子目录。
  4. 安装或原地同步完成后，保留原有 `enabled` 恢复逻辑与最终 `_installed_plugin(host)` 版本确认。

### 3. 同版本失效 MCP 路径自愈（A03）
- 抽取 `_needs_same_version_mcp_repair(host_name: Host, installed: dict[str, Any], executable: Path) -> bool`：
  - 仅在 `installed_version == bundled_version` 且 `host_name != "agy"` 时调用；
  - 先核验当前将要写入的 `expected_cli = resolve_frozen_cli_executable(executable.absolute())` 确实存在于磁盘（`expected_cli.is_file()`），避免在单测虚拟路径或异常态下误触发修复；
  - 零子进程开销读取已安装插件的 `conflua` MCP `command`：
    - `claude`：优先读 `installed.get("mcpServers", {}).get("conflua", {}).get("command")`，缺失时尝试从 `readFromFolder` 或 `installPath` 下的 `.claude-plugin/mcp.json` 读取；
    - `codex`：读 `(installed.get("source") or {}).get("path")`，若为绝对路径且目录已不存在则直接判定需要修复，否则读该目录下 `.codex-plugin/mcp.json` 的 `mcpServers.conflua.command`；
    - `grok`：优先读 `installed.get("path")` 下的 `.claude-plugin/mcp.json`（若 `path` 目录缺失也判定需修复），读取 `mcpServers.conflua.command`；
  - 仅当读出的 `command` 为绝对路径（`Path(command).is_absolute()`）且磁盘上不再存在（`not Path(command).is_file()`）时返回 `True`；其余情况（裸命令名 `"conflua"`、路径存在、缺失字段、读取异常等）一律返回 `False` 维持只读跳过。
- 触发同版本自愈时的各端安装动作：
  - **Claude**：`_claude_install` 新增 `same_version_repair: bool = False`、`enabled: bool | None = None`。重指 marketplace 后，若 `same_version_repair=True`，执行 `plugin uninstall conflua@conflua-local --scope user` + `plugin install conflua@conflua-local --scope user`（因为 `plugin update` 在同版本号时不会重写缓存），并在 `enabled is False` 时补调 `plugin disable conflua@conflua-local --scope user`（实施时在隔离 `CLAUDE_CONFIG_DIR` 实测 `disable` 命令格式与行为）。
  - **Codex**：在隔离 `CODEX_HOME` 实测修改 `marketplaces.conflua-local.source` 后执行 `codex plugin add conflua@conflua-local --json` 是否会刷新同版本缓存中的 `.codex-plugin/mcp.json`；若不会刷新，则在 `same_version_repair=True` 时先 `plugin remove conflua@conflua-local --json` 再 `plugin add`（并在 `finally` 保持 `enabled=False` 恢复预算与语义）。
  - **Grok**：因新 `stage` 的 `sha256(exe)` 必然与旧路径不同，现有 `_grok_install` 已走 `uninstall --confirm --keep-data` + `install --trust`，天然刷新缓存。

### 4. Codex 缺失 `old_stage` 目录容错（A04）
- `_codex_install()` 中将 `if old_stage != stage: _check_marketplace(old_stage)` 改为：
  ```python
  if old_stage != stage:
      if old_stage.exists():
          _check_marketplace(old_stage)
      _codex_edit(host, f"marketplaces.{MARKETPLACE}.source", str(stage))
  ```
- 同时在隔离 `CODEX_HOME` 验证：若 `config.toml` 中 `marketplaces.conflua-local.source` 指向已删除目录时，`codex plugin list --marketplace conflua-local --json` 与 `codex plugin marketplace list --json` 的实际行为；若 Codex 原生命令本身因失效 `conflua-local` 报错，记录并在安全边界内（仅限 `conflua-local`）评估是否需要进一步兜底。

### 5. Grok 禁用状态保留（A05）
- 实施阶段先在隔离 `GROK_HOME` 实测 `grok plugin disable conflua` 后 `grok plugin list --json` 返回的精确结构（如 `"status": "disabled"` 或 `"enabled": false`）。
- 封装 `_installed_enabled(host_name: Host, installed: dict[str, Any]) -> bool | None`：
  - `codex` / `agy` / `claude`：保持原有严格布尔校验 `installed.get("enabled")`；
  - `grok`：根据实测字段解析禁用态（如 `enabled` 布尔或 `status == "disabled"` / `"installed"`）；
- 若同步前 Grok 处于禁用态，在 `_grok_install` 完成安装后调用 `host.run("plugin", "disable", "conflua")`，并在最终回查断言中同时确认版本、source 与禁用态一致。

### 6. 回滚与恢复
- 仅修改 `plugin_sync.py` 与单元测试，不涉及数据库 Schema、打包规范或外部接口契约，异常时可通过 Git 直接回退。
- 所有写操作仍限于 `conflua` 自身插件与专属 `conflua-local` marketplace，四宿主线程彼此异常隔离，绝不阻塞桌面 GUI 启动。

## Implementation steps / 实施步骤

1. 在隔离目录核实 3 个 CLI 实机行为（不触碰真实用户配置）：
   - `grok --no-auto-update plugin disable conflua` 后 `plugin list --json` 的精确字段；
   - `claude` 同版本切换 marketplace 源时 `uninstall` + `install` 与 `disable` 命令行为；
   - `codex` 同版本切换 marketplace 源时 `plugin add` 是否刷新缓存，以及 `old_stage` 目录被删时 `codex` 查询命令的真实表现。
2. 修改 `src/conflua/bootstrap/plugin_sync.py` 实现 `A01`–`A05`。
3. 扩充 `tests/unit/bootstrap/test_plugin_sync.py`，覆盖全部新逻辑及既有不变量（保持全套旧测试兼容）。
4. 执行项目后端检查、测试与隔离宿主验证；主责基于真实 `git diff` 审查并独立复验，落盘 `docs/verification/20261216-desktop-plugin-sync-hardening.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：修订 1；权威协调根 `D:\SourceCodes\mywork\conflua`（`docs/plan/20261216-desktop-plugin-sync-hardening.md`）；主责 `测试2（0SHQWQRNM00NA）`
- 阶段授权：用户在 Conflua 频道 `0SHQWAJKG02B9` 消息 `seq: 33` 授权更新文档、拉起 `agy + neon` 成员派发修复任务并完成统筹与验收（未授权 Git 提交/推送）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01-plugin-sync-reliability-fixes.md](../task/20261216-desktop-plugin-sync-hardening/T01-plugin-sync-reliability-fixes.md) | 无（基线 `develop` `79dbdb3e`） | 完成 `plugin_sync.py` 5 项可靠性修复、单元测试补充及隔离宿主实测证据；覆盖 `A01`–`A06` |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SHVENQN802ST`，`antigravity` / `gemini-4-neon` / `high`） | `T01-20261216-001` | 基线 `develop` `79dbdb3e` / 共享工作区交付（`plugin_sync.py`、`test_plugin_sync.py`） / 频道任务 `T1`（`0SHVEQJVM0076`） | 2026-12-16 08:09 主责审查真实 diff 并独立复跑 `mypy`/`ruff`/`pytest`(1188 passed) 与三端隔离 CLI E2E 全部通过，接受交付并落盘验证报告 |

- 集成顺序与责任：单一实现子任务 `T01` 在共享工作区执行（动态状态同步维护于频道任务 `T1`），完成后由主责 `测试2` 审查真实 `git diff`、独立复跑检查与隔离验证、落盘 `docs/verification/20261216-desktop-plugin-sync-hardening.md` 并向 `用户` 汇报。
- 分配历史：
  - 2026-12-16 07:56:00 | `T01` | `T01-20261216-001` | `后端开发（0SHVENQN802ST）` | 派发（assign） | 依据频道 `0SHQWAJKG02B9` `seq: 33` 用户指令拉起 `antigravity` + `gemini-4-neon`（`high`）会话（`085df428-42be-41ff-873e-0c736d0fb3cc`），创建频道任务 `T1`（`0SHVEQJVM0076`），以干净基线 `develop` `79dbdb3e` 派发。
  - 2026-12-16 08:09:30 | `T01` | `T01-20261216-001` | `后端开发（0SHVENQN802ST）` | 接受（accept） | 核对 `T01` 交付记录（`seq: 36`）、逐行审查 `git diff` 并独立复跑 `mypy`(454 files)、`ruff`、`pytest`(105 定向 / 1188 全量)、`git diff --check` 与 Grok/Claude/Codex 隔离 CLI E2E 全部通过；验证报告见 `docs/verification/20261216-desktop-plugin-sync-hardening.md`，频道任务 `T1` 已标记 `done`。

## Checks and review / 检查与审查记录

- 验收报告：[20261216-desktop-plugin-sync-hardening.md](../verification/20261216-desktop-plugin-sync-hardening.md)（`Accepted`）
- 2026-12-16 08:09 独立复验全通过：`mypy src tests`（454 文件）、`ruff check .`、`ruff format --check .`、`pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py -q`（105 passed）、`pytest tests/unit -q`（1188 passed）、`git diff --check`，以及独立临时 `GROK_HOME` / `CLAUDE_CONFIG_DIR` / `CODEX_HOME` CLI E2E 验证（均通过，未触碰真实用户配置）。
