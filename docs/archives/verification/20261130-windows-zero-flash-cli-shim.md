# Verification / 验证：Windows 无黑窗闪动 GUI 与同步 CLI 转发垫片

最后修改时间: 2026-11-30 13:12:39

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

按已接受的方案 2 交付 Windows 图形子系统 `conflua.exe` 和同步控制台转发器 `conflua.com`。首屏可见时机、主题与语言缓存及品牌链接焦点处理覆盖本任务追加的 A04。[意图](../intent/20261130-windows-zero-flash-cli-shim.md)

## Plan alignment / 计划对齐

基线为 `fa7d9aa`。保留前置的桌面单实例和端口自动发现。构建脚本在 Windows 编译并校验转发器，桌面入口在 Windows 冻结态 CLI 缺少标准流时按需附着父控制台。PyWebView 按初始主题设置底色，页面加载后显示窗口，3 秒定时器兜底。前端用缓存初始化外观，挂载后刷新偏好。[计划](../plan/20261130-windows-zero-flash-cli-shim.md)

## Task deliveries and integration / 子任务交付与集成

不适用。本任务按单任务交付。

## Actual diff summary / 实际差异摘要

- Windows 桌面制品使用 GUI 子系统。`conflua.com` 同步等待同目录 `conflua.exe`，转发命令行、标准流和退出码。打包冒烟覆盖两个入口的 CLI 及 `conflua.exe` 的 stdio MCP。
- 启动时隐藏 WebView，设置主题底色，页面加载或超时后显示。启动时清除品牌链接的自动焦点，键盘导航仍有可见焦点样式。
- 前端立即挂载，并缓存上次确认的主题与解析后的语言。新增和更新相关单测。

## Expected vs actual changed files / 预期与实际修改文件对比

- 14 个实施文件与计划一致，包含 `packaging/` 下 2 个文件、`scripts/binary.py`、Python 入口与引导模块各 1 个、Python 测试 3 个和 6 个前端文件。
- 文档为本任务的意图、计划与本验证报告。品牌链接焦点修复属于 A04，使用已列入计划的桌面引导与样式文件。

## Acceptance criteria checklist / 验收标准检查清单

| 验收项 | 已有证据 |
| --- | --- |
| A01 Windows 无控制台启动 | `seq: 142` 记录无参 `ShellExecute` 只显示 Conflua 主窗口，并在首选端口被占时顺延。`seq: 157` 记录包含首屏调整的制品同样正常显示，API 返回 HTTP 200。 |
| A02 同步 CLI 与 MCP | `seq: 142` 记录 `conflua.com` 体积为 6,144 字节。`cmd.exe` 中省略后缀执行帮助返回 `0`，错误选项返回 `2`，CLI 查询自动命中实际端口。`seq: 160` 记录最终制品的 `.exe` CLI/MCP 和 `.com` CLI 冒烟通过。 |
| A03 质量检查与制品 | `seq: 160` 记录后端 807 项、前端 47 文件共 350 项通过，静态检查通过，Windows ZIP 重建后通过冒烟。 |
| A04 首屏与焦点 | `seq: 157` 记录延后显窗及偏好缓存的实现和真机启动。用户于 `seq: 158` 报告品牌链接黑色焦点框，架构于 `seq: 160` 修复并重建制品，用户在 `seq: 161` 确认外观。 |

## Test / command results / 测试 / 命令结果

- 沿用 `seq: 142`、`seq: 157` 和 `seq: 160` 的证据。按 `seq: 164` 用户指示，本轮核对实现差异与已有结果，测试沿用实施阶段记录。
- 后端 `uv run --locked --no-sync pytest` 807 项通过，`mypy` 检查 326 个文件，`ruff check .`、`ruff format --check .`、`git diff --check` 通过。
- 前端 `vue-tsc --build`、`eslint .`、`prettier --check .`、`vitest run` 和 `vite build --mode prod` 通过。
- `scripts/binary.py --check-version` 返回 `0.87.1`。PyInstaller 重建和 `scripts/binary.py --smoke` 通过。核对的制品为 `dist/conflua-0.87.1-windows-x64.zip`，SHA-256 为 `1debef3dbb783278d631745073b4d797cd85eac071056d21117e5258e6910bfa`。

## Missed or expanded scope / 遗漏或扩大的范围

实施文件与已接受的计划一致。另案 `help/`、`README.md` 和 `.gitignore` 的工作区改动独立于本任务。

## Risks / 风险

- Windows 构建依赖可用的 `.NET Framework 4.x` C# 编译器。交互式终端需要同步等待时使用不带后缀的 `conflua`，显式调用 `.exe` 仍遵循 Windows GUI 子系统的等待规则。
- 原生初始底色按显式 `dark` 偏好选用暗色，其余偏好用亮色。前端在系统主题模式下由 `prefers-color-scheme` 决定首屏主题。

## Incomplete items / 未完成事项

已查阅的验收记录以可见窗口、实际 CLI 结果和制品冒烟为证据。未附目标进程内 `GetConsoleWindow()` 返回值、参数引号的专门实测或 macOS 制品实跑记录。

## Conclusion / 结论

用户在 `seq: 161` 确认外观，并在 `seq: 164` 授权进入验证、暂存和提交。依据现有 Windows 实测与质量检查记录收口，保留上述证据边界。
