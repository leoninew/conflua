# Task / 子任务 T02：external-ide-integration

最后修改时间: 2026-12-26 20:58:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261225-workspace-file-workbench.md](../../intent/20261225-workspace-file-workbench.md)
  - 总计划：[20261225-workspace-file-workbench.md](../../plan/20261225-workspace-file-workbench.md)（修订 5 · 全量只读工作台）
  - 频道任务：`T3`（ID `0SMXZ35RR07F2`，父任务 `T1` / `0SMXZ0Z4M05P7`）
- **交付目标与验收**：
  - 在后端偏好设置中扩展可选外部编辑器配置，并在桌面端本地接口补齐 `POST /local/desktop/workspace/editor`，支持按项目主目录或指定多根工作区节点（`rootId` / `channelId`，含 Worktree）安全唤起本机外部 IDE 并定位到指定文件及行/列号，承接全部实际编辑诉求，覆盖验收 **`A05`、`A07`**。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `T01`、`T03` 并行）。
  - 可写文件边界：
    - 修改 `src/conflua/application/dto/preferences.py`、`src/conflua/application/preferences/`、`src/conflua/infrastructure/preferences/`（新增可选 `externalEditor` 与 `externalEditorCommand`，向后兼容旧 `preferences.json`）
    - 修改 `src/conflua/bootstrap/desktop/host/shell_actions.py`、`src/conflua/bootstrap/desktop/host/desktop_api.py`（新增外部 IDE 命令解析、`rootId`/`channelId` 解析、`relativePath` 沙箱校验、`open_in_editor` 与 `POST /local/desktop/workspace/editor` 路由）
    - 新增/更新 `tests/unit/application/preferences/`、`tests/unit/infrastructure/preferences/` 与 `tests/unit/bootstrap/desktop/host/` 相关单元测试
  - 共享约束：严禁修改 `workspace_files` 模块、`middleware.py`、`routes.py` 及 `web/` 文件；拉起外部进程一律使用参数列表 `shell=False`（禁止 shell 拼接防注入）。
- **实施步骤与检查入口**：
  1. 在偏好模型与文件存储中扩展 `externalEditor`（`"auto" | "vscode" | "cursor" | "windsurf" | "custom"`，默认 `"auto"`）与 `externalEditorCommand`（默认 `""`），确保旧配置文件无字段时平滑回退默认值。
  2. 在 `DesktopWorkspaceActionService` 实现 `open_in_editor(room_id, channel_id=None, root_id=None, relative_path=None, line=None, column=None)`：
     - 支持多根工作区参数解析：`root_id="main"` 或两者皆空时解析 `room.workspace_path`；`root_id="channel:<id>"` 或传入 `channel_id` 时复用 `_resolve_workspace_directory` 解析对应频道 `working_path`（校验隶属同一 `room_id`）；
     - 传入 `relative_path` 时严格校验不越出工作区根目录且不允许 NUL/绝对路径/符号链接逃逸；
     - 支持 Windows 与 macOS/Linux 下自动探测 `code` / `cursor` / `windsurf` 或自定义命令，带文件/行号时对 VS Code 系列使用 `--goto <path>:<line>[:<column>]`。
  3. 在 `desktop_api.py` 暴露 `POST /local/desktop/workspace/editor`（受既有 `X-Conflua-Desktop-Token` 与 loopback 守卫保护），补齐桌面动作与偏好单元测试。
  4. 运行检查：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check src tests`
     - `uv run --locked --no-sync ruff format --check src tests`
     - `uv run --locked --no-sync pytest tests/unit`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）
- 实际变更与偏差：
  - **偏好设置向后兼容扩展**（严格对齐仓库实际模型 `Preferences` / `StoredPreferences` / `UpdatePreferences`）：
    - `src/conflua/application/dto/preferences.py`：新增 `ExternalEditorPreference`（`"auto" | "vscode" | "cursor" | "windsurf" | "custom"`，默认 `"auto"`）、`externalEditorCommand`（默认 `""`，拒绝 ASCII 控制字符 `< 32`、trim、上限 500 字符；空白字符串归一为 `""`），同步扩展 `Preferences`、`StoredPreferences`、`UpdatePreferences`（支持 camelCase alias）。
    - `src/conflua/application/preferences/ports.py`、`src/conflua/application/preferences/service.py`：透传与解析 `external_editor` / `external_editor_command`（旧文件缺失时回退默认值）。
    - `src/conflua/infrastructure/preferences/store.py`：在 `update()` 与 `update_remote_access()` 中持久化/保留新字段，清空 `externalEditorCommand` 时不写入空键（与 `userName` 语义一致）。
    - `src/conflua/interfaces/http/preferences/routes.py`：`PATCH /api/preferences` 透传 `externalEditor` / `externalEditorCommand`。
  - **桌面端多根外部 IDE 安全唤起**：
    - `src/conflua/bootstrap/desktop/host/shell_actions.py`：在 `DesktopWorkspaceActionService` 新增 `open_in_editor(room_id, channel_id=None, root_id=None, relative_path=None, line=None, column=None)`：
      - 支持 `rootId="main"`（或皆空）解析 `room.workspace_path`，`rootId="channel:<id>"` 或 `channelId` 解析同房间频道 `working_path`（跨房间拒绝，`rootId` 优先于 `channelId`，非法格式返回 `invalid_root`）。
      - `relativePath` 严格沙箱校验：拒绝控制字符（含 `\x00`/`\r`/`\n`）、前导 `/`/`\`、UNC、盘符、`..`、symlink/junction 逃逸（`resolve(strict=False).is_relative_to(root_resolved)`）与不存在目标。
      - `auto` 按 `vscode` → `cursor` → `windsurf` 探测（兼容 Windows `code.cmd`/`code`/`Code.exe` 与常见安装路径、macOS app bundle CLI 路径、Linux `PATH`），支持 `custom` 可执行路径（含空格）；全程参数列表 `shell=False`、`stdin/stdout/stderr=DEVNULL`、Windows 使用 `CREATE_NO_WINDOW`。
      - VS Code 系列（含自定义 VS Code 家族命令）带文件时使用 `--goto <absPath>[:<line>[:<column>]]`（附带打开工作区根）；非 VS Code 家族自定义编辑器仅传 `[executable, target_path]`；不可用时返回 `{"status": "unsupported", "code": "editor_unavailable", "editor": ..., "message": ...}`。
      - 读取偏好时兼容 `http_dependencies.preferences` 与 `app.state.preferences`，未挂载时默认 `("auto", "")`。
    - `src/conflua/bootstrap/desktop/host/desktop_api.py`：新增 `_WorkspaceEditorBody`（`extra="forbid"`, `strict=True`, `line/column >= 1`）、`DesktopShellService.open_workspace_in_editor` 与 `POST /local/desktop/workspace/editor`（沿用既有 `X-Conflua-Desktop-Token` + loopback 守卫及 `LanAccessAsgiGate` 拦截）。
  - **测试覆盖**：
    - `tests/unit/bootstrap/test_preferences.py`：更新旧文件默认快照断言，新增 `externalEditor`/`externalEditorCommand` 默认值回退、持久化、无关更新（含 `remoteAccess`）保留、清空及非法校验测试。
    - `tests/unit/interfaces/test_preferences.py`：新增 HTTP `GET/PATCH /api/preferences` 外部编辑器测试。
    - `tests/unit/interfaces/test_agent_setup_routes.py`：同步 `InMemoryPreferencesStore.update` 协议桩签名。
    - `tests/unit/bootstrap/desktop/host/test_shell_actions.py`：新增多根解析、跨房间拒绝、路径沙箱与 Windows Junction/POSIX symlink 逃逸、`auto`/`custom`/Windows 安装路径回退、VS Code `--goto` 参数、`shell=False`、`editor_unavailable` 提示测试。
    - `tests/unit/bootstrap/desktop/host/test_api.py`：将 `POST /local/desktop/workspace/editor` 纳入 4 类守卫违规与 LAN Gate 拦截矩阵，补齐成功契约、422 校验与 503 依赖缺失测试。
  - **偏差与边界**：未修改 `workspace_files`、`routes.py`、`middleware.py`、`web/` 与主仓 `D:/SourceCodes/mywork/conflua`，未执行 `git commit`/`git push`。
- 检查结果（均在 `D:/SourceCodes/mywork/conflua-file-workbench` 下使用 `--locked --no-sync` 实跑）：
  - 定向 `T02` 检查（16 个文件）：`ruff format --check`、`ruff check`、`mypy`、`pytest`（**109 passed in 5.78s**）全部通过（已修正初跑 4 处格式/E501、1 处未用 import 与 1 处多余 `type: ignore`，并在全量跑中复验通过）。
  - `git diff --check`（仅 T02 12 个文件）：通过（退出码 `0`）。
  - 全量 `uv run --locked --no-sync mypy src tests`：`T02` 文件零报错；退出码 `1`，唯一报错位于并行 `T01` 尚未收口的 `src/conflua/infrastructure/workspace_files/local_files.py:145`。
  - 全量 `uv run --locked --no-sync ruff check src tests`：`T02` 文件零报错；退出码 `1`，3 处报错均位于并行 `T01` 文件 `local_files.py`（L165、L240）与 `local_git.py`（L242）。
  - 全量 `uv run --locked --no-sync ruff format --check src tests`：`T02` 文件全部已格式化；退出码 `1`，2 个待格式化文件均位于并行 `T01`（`local_files.py`、`local_git.py`）。
  - 全量 `uv run --locked --no-sync pytest tests/unit`：**1594 passed, 1 failed in 58.20s**；唯一失败为本机 Windows 非提权环境既存用例 `tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc`（`WinError 1314` 无法创建文件符号链接），与 `T02` 无关。
- 风险与阻塞：无 `T02` 自身阻塞；全仓 `mypy`/`ruff` 需待并行 `T01` 收口 `workspace_files` 后由 `T05` 统一复验；Windows 非提权环境对 `test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` 有 `symlink` 权限限制。
