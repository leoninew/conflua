# Intent / 意图：rust-claude-session-hook

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段一 / Flow 1.2**。
- **目标定位（对等实现）**：将端侧运行期最后一个 Python 残片——Claude Code `SessionStart` 会话导出脚本 `plugins/conflua/hooks/export_session_id.py`——100% 行为对等收编进 `conflua-cli`，实现端侧运行零 `python3` 依赖并将 Hook 冷启从 ~170ms 压降至 ~6ms。
- **现状问题**：当前 `plugins/conflua/.claude-plugin/hooks.json` 在每次 Claude Code 会话启动时轮询宿主机 `python3`/`python`/`py -3` 执行 `export_session_id.py`；未安装 Python 的终端用户无法自动导出 `CONFLUA_SESSION_ID`，且存在额外进程启动开销。

## Scope / 范围

- **纳入本轮范围**：
  1. 在 `crates/conflua-cli` 新增隐藏子命令 `conflua hook claude-session-start`，完整复刻 `export_session_id.py` 的全部行为：读取 stdin JSON 的 `session_id`、严格按标准 UUID 校验并规范化为小写连字符格式、以 LF 换行向 `$CLAUDE_ENV_FILE` 追加 `export CONFLUA_SESSION_ID='<uuid>'\n`（父目录不存在时自动创建）；任何缺失环境变量、空/非法 JSON、注入字符、非 UUID 或 I/O 异常均静默退出码 `0` 且零 stdout/stderr 输出；
  2. 更新 `plugins/conflua/.claude-plugin/hooks.json` 调用 Rust CLI，删除 `plugins/conflua/hooks/export_session_id.py`（及空目录 `plugins/conflua/hooks/`）；
  3. 同步更新 `scripts/test_agent.py` 中对 Conflua Claude Hook 的端到端断言（保持 `scripts/agent.py` vendored 引擎零修改），确保 `claude`/`agy`/`grok` 插件清单派生与校验全绿；
  4. 在 `crates/conflua-cli` 补充覆盖合法 UUID、大小写规范化、9 类非法/注入 stdin、缺失 `CLAUDE_ENV_FILE` 与只读失败场景的 Rust 单元测试。
- **明确不纳入范围**：
  - 不改动 vendored `scripts/agent.py`；
  - 不改动 `conflua-cli` 顶层 `--help` 可见命令契约；
  - 不改动其他 Agent 运行时（Codex/Antigravity/Grok）的插件配置。

## Acceptance criteria / 验收标准

- **A01（100% 行为与安全对等）**：`conflua hook claude-session-start` 对合法 UUID（含大写/紧凑格式）写入规范小写 `export CONFLUA_SESSION_ID='<uuid>'\n`（LF），对空输入、非法 JSON、缺失/非字符串 `session_id`、含单引号/换行/命令替换的注入载荷、未设 `CLAUDE_ENV_FILE` 均零 stdout/stderr 且退出码 `0`。
- **A02（端侧零 Python 依赖与双模式可用）**：`plugins/conflua/.claude-plugin/hooks.json` 不再调用 `python3`/`python`/`py`；在开发安装态（`$PATH` 上有 `conflua`）与打包桌面态（`${CLAUDE_PLUGIN_ROOT}/../../../conflua-cli` 或 `.exe`，含空格路径）均可正确定位执行；`plugins/conflua/hooks/export_session_id.py` 已移除。
- **A03（插件隔离与校验全绿）**：`scripts/test_agent.py` 全绿；`claude`/`agy`/`grok` 插件派生清单中仅 Claude 插件携带 `hooks`，其余三端零污染；`make check` 与 `make test` 全绿。

## Workload and decomposition / 工作量与拆分

- 单一计划实施（改动聚焦 `crates/conflua-cli`、`plugins/conflua/.claude-plugin/hooks.json` 与 `scripts/test_agent.py`），不拆分 `docs/task/`。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（隐藏子命令命名）**：使用 `#[command(hide = true)]` 的 `conflua hook claude-session-start`，避免改变顶层 CLI `--help` 命令清单与契约测试。
- **D02（二进制查找顺序）**：`hooks.json` 壳命令按“存在 `$CLAUDE_ENV_FILE` → 优先 `${CLAUDE_PLUGIN_ROOT}/../../../conflua-cli`（及 `.exe`）→ 再查 `$PATH` 中的 `conflua` / `conflua-cli` → 找不到静默 `exit 0`”执行，同时覆盖打包桌面态与本地 CLI 安装态且兼容带空格路径。
- **D03（`scripts/agent.py` 冻结边界）**：保持 vendored `scripts/agent.py` 原样不动，仅同步 `scripts/test_agent.py` 尾部 Conflua 专用 Hook 回归用例。

## Risks and review / 风险与审查记录

- **风险**：Windows Git Bash 环境下路径包含反斜线或空格时，shell 包装命令须全程双引号引用变量，并在 `scripts/test_agent.py` 中用含空格临时目录实测验证。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段一 Flow 1.2，前置 Flow 1.1（或并行），无待定项。
