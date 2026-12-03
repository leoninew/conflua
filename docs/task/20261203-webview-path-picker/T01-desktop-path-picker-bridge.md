# Task / 子任务 T01：desktop-path-picker-bridge

最后修改时间: 2026-12-03 23:16:00

## Review status / 审查状态

Accepted。`架构` 已逐行核对 `git diff` 并复验 `pytest`（49 项通过）、`mypy`、`ruff check` 与 `ruff format --check` 全通过。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-webview-path-picker.md)、[总计划](../../plan/20261203-webview-path-picker.md)（T01，频道任务 `T2` / `0SDVYV8P801B8`）。
- 交付与验收：交付 PyWebView 桌面端目录/文件原生选择 `js_api` 桥接与编辑态初始目录自动解析，对应意图 A01–A03、A05。
- 工作范围与直接依赖：
  - 可写文件：`src/conflua/bootstrap/desktop.py`、`tests/unit/bootstrap/test_desktop.py`。
  - 禁止修改：`web/` 目录、数据库模型与迁移、`src/conflua/domain/`、`src/conflua/interfaces/http/`。
  - 直接依赖：无。
- 技术方案与检查：
  1. 实现 `resolve_initial_directory(raw_path: str, *, resolve_command: bool = False) -> str`：去除首尾空白与成对引号；`resolve_command=True` 且为无分隔符裸命令名时先 `shutil.which` 解析可执行文件；沿路径及其父目录向上查找第一个存在的目录；均不存在或输入为空时回退 `str(Path.home())`。
  2. 实现 `DesktopPathBridge`（与 `DesktopExitBridge` 组合进统一 `js_api` 对象，保留 `confirm_exit` / `force_exit` / `cancel_exit` 对外方法名与行为）：
     - `pick_directory(initial_path: str = "") -> dict[str, str | None]`：以 `FileDialog.FOLDER`（兼容兜底 `20`）调用 `window.create_file_dialog`。
     - `pick_file(initial_path: str = "") -> dict[str, str | None]`：以 `FileDialog.OPEN`（兼容兜底 `10`）调用 `window.create_file_dialog`，Windows 传入可执行文件过滤项并保留 `*.*`。
     - 选中返回 `{"status": "selected", "path": result[0]}`，取消或空返回 `{"status": "cancelled", "path": None}`。
  3. 在 `tests/unit/bootstrap/test_desktop.py` 覆盖：目录选择/取消、文件选择/取消、目录直达、文件路径取父目录、命令名 `which` 解析、半截不存在路径父目录回溯、非法盘符/空值回退主目录，以及既有退出桥接兼容回归。
  4. 运行 `uv run pytest tests/unit/bootstrap/test_desktop.py`、`uv run mypy src tests` 与 `uv run ruff check src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop.py`。

## Handoff and reception / 交接与接收

- 分配与授权：频道 `0SDV56DAW02FP` 依据用户消息 `seq:7` 派发给 `中级开发`（`0SDV5ESWR01WK`），分配编号 `A01-20261203-T01`，对应频道任务 `T2`（`0SDVYV8P801B8`）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，`develop@1338840`，共享工作区（与 `T3` 修改范围隔离在 `src/`/`tests/` 与 `web/`）。
- 回报位置与渠道：写入本文件「Progress and submission」章节并调用 `message_publish` 在频道 `0SDV56DAW02FP` 定向 @ 架构（`0SDVVXQ6W00TQ`）回报。

## Progress and submission / 进展与交付

- 交付状态：已验收（原执行者 `中级开发` 在 Codex 离线前已完成全部代码与单测修改，未及发送频道回报；主责 `架构` 已完成 diff 审查、实跑验证并代为收口，对应频道任务 `T2` / `0SDVYV8P801B8`）。
- 交付清单：
  1. `src/conflua/bootstrap/desktop.py`：实现 `resolve_initial_directory`（去引号/空白、`shutil.which` 命令定位、父目录逐级回溯与 `Path.home()` 兜底）、`DesktopPathBridge`（`pick_directory` / `pick_file`、`FileDialog` 枚举兼容及 Windows 可执行文件过滤）与 `DesktopWindowBridge`（组合 `DesktopExitBridge` 与 `DesktopPathBridge`，保留既有退出方法）。
  2. `tests/unit/bootstrap/test_desktop.py`：新增路径解析、权限异常跳过、不可达回退、取消/选中返回、非 Windows 过滤、枚举与错误透传等 14 项单元测试。
- 实跑检查证据（基线 `develop@1338840` + 共享工作区变更）：
  - `uv run pytest tests/unit/bootstrap/test_desktop.py`：49 passed
  - `uv run mypy src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop.py`：Success: no issues found in 2 source files
  - `uv run ruff check src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop.py`：All checks passed!
  - `uv run ruff format --check src/conflua/bootstrap/desktop.py tests/unit/bootstrap/test_desktop.py`：2 files already formatted
