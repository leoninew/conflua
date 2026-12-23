# Task / 子任务 T02：desktop-host-sidecar

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 1，D02 / D09）；频道任务不适用。
- 交付目标与验收：
  - 提供无窗口桌面宿主模式 `conflua desktop-host`，供 Tauri 外壳以 sidecar 方式拉起，完成握手、单实例协作、看门狗与优雅关闭（A07）。
- 可写范围与前置依赖：
  - 可写：`src/conflua/bootstrap/desktop/host/sidecar.py`（新增）、`src/conflua/interfaces/cli.py`（注册隐藏子命令）、`src/conflua/bootstrap/desktop/host/` 内与宿主启动编排相关的模块（从 `pywebview/app.py` 抽出可复用的启动 / 收尾编排时同步调整 PyWebView 调用方）、对应 `tests/`。
  - 不可写：`web/`、`desktop/`、`packaging/`、`host/update/`（版本区分归 T05）。
  - 前置：T01（令牌、事件端口与 `/local/desktop/*` 路由）。
- 实施步骤与检查入口：
  1. **宿主编排复用**：把 `run_desktop` 中与窗口无关的启动 / 收尾步骤（日志、macOS shell 环境补全、设置加载、`DesktopInstanceLock`、`LocalApiServer`、远程运行时、更新管理器、插件同步、`runtime.json` 写入与清理、激活路由）抽到 `host` 层的宿主上下文，PyWebView 与 sidecar 共用；PyWebView 行为不变。
  2. **CLI 子命令**：`conflua desktop-host --shell tauri --parent-pid <pid>`，在帮助中隐藏；参数校验失败以非零退出。
  3. **握手协议**：stdout 每行一个 JSON 对象，`ready` / `error` / `activate` / `stopped` 四类事件，字段按计划 D02；日志只写文件，不写 stdout，避免污染协议；stdout 使用 UTF-8 且逐行 flush。
  4. **单实例协作**：获取 `desktop.lock` 失败时调用 `request_existing_instance_activation`，成功则以退出码 `3` 退出，失败则输出 `error`（复用 `_format_startup_notice` 的本地化文案）。
  5. **激活转发**：`/local/desktop/activate` 在 sidecar 模式下改为输出 `activate` 事件，由外壳负责窗口置前。
  6. **看门狗与关闭**：后台线程每秒检查父进程存活（复用 `is_process_alive`）；父进程消失、stdin EOF 或收到 `POST /local/desktop/shutdown` 时执行同一优雅关闭路径（可选下线通知 → 关闭远程运行时与更新管理器 → 停止服务 → 清理 `runtime.json` → 输出 `stopped`）。
  7. **测试**：协议序列化与字段完整性；锁冲突退出码 `3`；看门狗触发关闭；stdin EOF 关闭；关闭路径幂等；`error` 事件文案本地化。以子进程方式运行 `python -m conflua desktop-host` 的线程 / 集成测试，标注合适的 pytest marker。
  8. **检查**：`make check`、`make test`；手动运行 `uv run conflua desktop-host --shell tauri --parent-pid <当前 shell PID>` 观察握手输出，并用浏览器访问 `ready.url` 验证页面可用。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
