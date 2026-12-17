# Verification / 验收报告：desktop-window-and-shell-ux

最后修改时间: 2026-12-17 16:52:00

## Verdict / 验收结论

**Accepted**

## Links / 关联文档

- Intent: [20261217-desktop-window-and-shell-ux.md](../intent/20261217-desktop-window-and-shell-ux.md)
- Plan: [20261217-desktop-window-and-shell-ux.md](../plan/20261217-desktop-window-and-shell-ux.md)
- Tasks: `UX3-T01`–`UX3-T06`（全部 `done`，协作零 Lead 直接改码）

## Acceptance criteria checklist / 验收标准逐项核对

| 编号 | 验收标准 | 结果 | 证据 |
| --- | --- | --- | --- |
| A01 | 窗口尺寸/位置/最大化持久化与多屏坐标越界主屏回落 | 通过 | `desktop_window_state.py` 原子持久化 `desktop-window.json`、校验标题栏与屏幕重叠并回落主屏居中（最大化不覆写普通几何、忽略 `<= -10000` 最小化离屏坐标）；`test_desktop_window_state.py` 5/5 通过 |
| A02 | 单实例重复启动自动唤起置前已有窗口，不重复拉起第二份后端 | 通过 | `desktop_runtime.py` 写入随机 `activationToken`（`0o600`）并提供环回 `request_existing_instance_activation`（绕过系统代理）；`desktop_server.py` 挂载环回+非远程+常量时间令牌校验的 `POST /local/desktop/activate`；`desktop.py` `main()` 激活成功以退出码 `0` 静默返回，失败回落既有提示 |
| A03 | 系统托盘显示/隐藏/退出与未读指示、关闭行为设置与优雅降级 | 通过 | `desktop_tray.py` 基于 WinForms `NotifyIcon` + 内置 `Pillow` 生成正常/未读点 `.ico` 与截断 `<= 63` 字符的 Tooltip，无图形/非支持环境优雅降级 `NullTrayController`；`DesktopExitBridge` / `DesktopExitDialog.vue` / `DesktopShellSettingsCard.vue` 完整覆盖「每次询问 / 最小化到托盘 / 直接退出」，`App.vue` 通过 `initDesktopShellUnreadBridge` 订阅未读摘要自动同步托盘 |
| A04 | 支持 `Ctrl/Cmd + +/-/0` 与外观设置 85%–130% 缩放档位持久化 | 通过 | `uiZoom.ts`（10 档步进、`localStorage` `conflua:client:ui-zoom`、避让快捷键录制态/IME/移动端/Android 壳）+ `AppearanceSettingsCard.vue` PC 缩放行 + `App.vue` 生命周期挂载与卸载清理 |
| A05 | 安全红线 D01：仅本机桌面壳按数据库白名单打开已登记项目/Worktree 目录 | 通过 | `desktop_shell_actions.py` 仅接受 `room_id` / `channel_id` 查库解析路径并校验 `is_dir()`，全部外部进程 `shell=False` 且终端通过 `cwd` 启动杜绝命令注入；前端 `RoomSwitcher`/`RoomOverviewItem`/`ChannelBar` 严格以 `canOpenLocalDesktopWorkspace && !mobile` 守卫（纯浏览器、移动端、远程控制 `activePeer` 均不显示） |
| A06 | Python 与 Web 全量质量门禁及中英文帮助文档同步通过 | 通过 | 见下方独立实测门禁结果；4 篇中英文帮助文档（`settings-updates.md`、`projects-channels.md` 及 `en/` 版本）已同步更新 |

## Review catches resolved / 审查发现与闭环

1. **`UX3-T03` 与 `UX3-T01` 跨端目录打开返回状态对齐**：审查发现两端初稿均使用了 `status: "opened"`，与 Plan §3 冻结的 `status: "ok" | "not_found" | "missing_path" | "unsupported" | "error"` 不一致；分别打回 `@前端开发-1` 与 `@桌面端开发` 统一修正为 `"ok"` 并补齐单测断言后通过复核。

## Independent verification commands / 独立全量门禁实测

### Python 全量门禁
- `uv run pytest`：**1375 passed in 39.30s**（含新增 `test_desktop_window_state.py`、`test_desktop_shell_actions.py`、`test_desktop_tray.py` 及扩展后的 `test_desktop_runtime.py`、`test_desktop.py`）
- `uv run mypy src`：**Success: no issues found in 355 source files**
- `uv run ruff check src tests`：**All checks passed!**
- `uv run ruff format --check src tests`：**490 files already formatted**

### Web 全量门禁与生产构建
- `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 errors）**
- `pnpm --dir web lint`（`eslint .`）：**通过（0 errors, 0 warnings）**
- `pnpm --dir web format`（`prettier --check .`）：**All matched files use Prettier code style!**
- `pnpm --dir web test`（`vitest run`）：**161 test files / 1056 tests passed**
- `pnpm --dir web build`（`vue-tsc --build && vite build --mode prod`）：**built in 7.71s**
- `git diff --check`：**通过（exit code 0）**
