# Verification / 验证：desktop-shell-source-layout

最后修改时间: 2026-12-23 12:03:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261223-desktop-shell-source-layout.md](../intent/20261223-desktop-shell-source-layout.md)（`Accepted`，A01–A06）、[20261223-desktop-shell-source-layout.md](../plan/20261223-desktop-shell-source-layout.md)（`Accepted`，D01–D06）及三份子任务文档（[T01](../task/20261223-desktop-shell-source-layout/T01-python-desktop-host.md)、[T02](../task/20261223-desktop-shell-source-layout/T02-web-shell-adapter.md)、[T03](../task/20261223-desktop-shell-source-layout/T03-packaging-and-layout.md)），在分支 `conflua/tauri`（基线 `1baca124`，版本 `0.228.0`）上独立完成 T5 集成验收。
- **可写范围与变更纪律**：
  - T01（Python 桌面宿主分层）：15 个基线桌面模块经 `git mv` 迁入 `src/conflua/bootstrap/desktop/{host,pywebview}/` 并按 D01 拆出 `host/{dialog_paths,exit_flow}.py` 与 `pywebview/{launch,tray,window}.py`；三个 `__init__.py` 仅含单行包说明、无旧路径门面；仅更新 `src/conflua/{desktop.py,interfaces/cli.py,interfaces/client.py}` 导入及 11 个测试文件的导入/patch 目标，新增 `tests/unit/bootstrap/test_desktop_layering.py`。
  - T02（前端 shell 适配层）：新增 `web/src/services/shell/{shellKind,desktopBridge,pywebviewAdapter}.ts` 与 `web/tests/services/shell/shellKind.test.ts`；改造授权范围内 12 个文件（含 2026-12-23 11:36 主责补充授权的 `web/src/App.vue` 第 630/671 行，及 11:48 主责修正的 `web/src/services/pwa.ts` `shellKind() === "desktop"`）；现有 `web/tests/**` 与 `mobile/` 零改动。
  - T03（目录与构建约定）：`packaging/{conflua.spec,conflua_com.cs,pyi_rth_shared_pyz.py}` 经 `git mv` 移入 `packaging/pywebview/`；同步 `scripts/desktop_build.py` 与 `tests/unit/packaging/test_desktop_build.py`；新增 `desktop/README.md`，更新 `docs/guide/{windows,macos}-desktop.md`；`Makefile` 仅将第 49 行帮助标题 `Desktop:` 改为 `Desktop (PyWebView):`；`.github/workflows/build-desktop.yml` 零改动且继续复用 `make` 入口。
  - 全量变更严格落在 T01–T03 授权范围内，无越界文件，无数据库 Schema、`/api/*` 契约、文案或业务逻辑变更；未执行 `git commit`。
- **重命名保留核对**：
  - `git diff -M --cached --stat` 中 18 个 `git mv` 文件（3 个 `packaging/` + 15 个 Python 模块）100% 识别为重命名。
  - 工作区综合 `git diff -M --stat HEAD` 识别出 15 个重命名（3 个 `packaging/` + 12 个 Python 文件）；`desktop_bridge.py`、`desktop_startup.py`、`desktop_tray.py` 因按计划拆出大部分代码到 `pywebview/{window,launch,tray}.py` 导致综合 diff 相似度低于默认阈值，但在索引 `git status --short` 中均以 `RM` 保留重命名标记。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过（受限：自动化、静态与 Windows 制品已验；Windows GUI 交互人工冒烟与 macOS CI/真机待执行） | 1. 独立 AST 比对 15 个基线 Python 文件全部 179 个顶层符号：`identical=179`、`missing=0`、`changed=0`，无多余/缺失顶层符号（仅按 D01 删除原 `desktop.py` 的 `__all__`），全部 logger 名称保持 `conflua.desktop` / `conflua.desktop.update`。<br>2. 前端 9 个改造服务文件全部命名导出（49/10/11/11/9/16/9/2/9 项）与 `1baca124` 100% 一致；`DesktopShellBridge` 29 个方法名与 Python `DesktopExitBridge`/`DesktopPathBridge`/`DesktopWindowBridge` 的 `js_api` 方法完全对齐。<br>3. Windows `make desktop-build` 与 `make desktop-smoke` 通过：产出 `dist/conflua-0.228.0-windows-x64.zip`（42,196,966 bytes，932 项）；`dist/conflua/` 顶层仅含 `conflua.exe`（426,672 bytes）、`conflua.com`（6,144 bytes）与 `_internal/`，内置 `_internal/conflua-cli.exe`（431,728 bytes）、`_internal/conflua.pyz`（14,074,809 bytes，2,011 模块，完整包含全部 23 个新 `conflua.bootstrap.desktop.*` 模块与 `webview`/`pythonnet`/`clr_loader`/`psycopg`/`psycopg_binary` 且零旧模块残留）与 `_internal/webview/js/api.js`。<br>4. 隔离 `USERPROFILE` 下 `conflua.com --version` 输出 `conflua, version 0.228.0`，`_internal/conflua-cli.exe migrate -o json` 返回 `{"backend": "sqlite", "status": "migrated"}`；`validate_desktop_archive(zip, DesktopPlatformTarget(system='windows', architecture='x64'))` 通过，确认满足现有 `desktop_update` 原地升级归档契约。<br>5. 未覆盖项：计划所列 Windows 打包产物 GUI 交互人工冒烟（窗口尺寸/位置恢复、重复启动唤起置前、托盘显示与未读、三种关闭行为与退出确认、原生目录/文件选择、资源管理器与终端打开、远程访问设置页、检查更新）及 macOS 真机/CI 构建未在当前无 GUI Windows 终端内执行，需人工与 CI 补验。 |
| A02 | 通过 | 1. `tests/unit/bootstrap/test_desktop_layering.py` 存在且通过，以 AST 扫描 `src/conflua/bootstrap/desktop/host/**/*.py` 拦截 `webview`、`clr`、`System`、`AppKit`、`conflua.bootstrap.desktop.pywebview` 静态导入与 `import_module` 字符串调用。<br>2. 独立 AST 遍历 `host/` 全部 14 个模块共计 176 条导入语句：零外壳库依赖、零反向导入 `pywebview`、零动态 `import_module`/`__import__`。<br>3. 三个 `__init__.py` 无重导出；PyWebView 专属实现全部位于 `src/conflua/bootstrap/desktop/pywebview/`；静态 `rg` 确认 `src/`、`tests/`、`scripts/` 中旧路径零残留。 |
| A03 | 通过 | 1. 静态核对：`rg -n 'window\.pywebview\|pywebviewready' web/src` 仅命中 `web/src/services/shell/pywebviewAdapter.ts`（3 行）；`rg -n '__confluaAndroidShell' web/src` 仅命中 `web/src/services/shell/shellKind.ts` 与 `web/src/services/capacitorBridgeCore.ts`；`rg -n 'remoteContext\|capacitor' web/src/services/shell` 为 0 命中。<br>2. `web/tests/services/shell/shellKind.test.ts`（3/3 passed）覆盖桌面（`pywebview` 与预留 `__confluaDesktopShell`）、Android、浏览器三态与无缓存特性、仅 `__confluaAndroidShell` 时不得判定为桌面、双标记时桌面优先且 `getAndroidShell()` 返回 `undefined`，以及 `onDesktopShellReady` 退订后不再回调。 |
| A04 | 通过 | 1. `git status --short mobile/` 为空，`mobile/` 零改动；现有 `web/tests/**` 零改动，无任何断言删减或削弱，179 个测试文件 / 1,160 项测试全部通过（含 `remoteContext.test.ts`、`capacitorShell*.test.ts`、`pwa.test.ts`、`SettingsPage.test.ts` 等）。<br>2. 独立真值表核验：`remoteContext.isDesktopShell()`（`shellKind() === "desktop"`）、`capacitorBridgeCore.getAndroidShell()`（`shellKind() !== "android"` 返回 `undefined`）与 `pwa.registerServiceWorker()`（`shellKind() === "desktop"`，配合 `isCapacitorNative()` 保留原逻辑）与基线 `1baca124` 严格等价。 |
| A05 | 通过 | 1. `desktop/README.md` 已落位，记录 Tauri 2 预留结构、归属意图 `20261223-tauri-desktop-shell` 及预留 `desktop-tauri-{dev,build,smoke}` 目标。<br>2. `packaging/` 三个文件已迁至 `packaging/pywebview/`，`conflua.spec`、`scripts/desktop_build.py`、`tests/unit/packaging/test_desktop_build.py` 路径全部同步；排除历史与过程文档的全仓 `rg 'packaging[/\\]'` 仅命中 `packaging/pywebview/`。<br>3. `docs/guide/windows-desktop.md` 与 `docs/guide/macos-desktop.md` 已补充「源码结构」小节；`make help` 可见 `Desktop (PyWebView):` 分组及四个既有 `desktop-*` 目标且未提前加入未实现的 `desktop-tauri-*` 目标；`.github/workflows/build-desktop.yml` 通过 `make` 入口继续产出同名同布局的三平台制品（`conflua-<version>-{windows-x64,macos-amd64,macos-arm64}.zip`）。 |
| A06 | 通过 | 1. 全量 `make check`（`mypy`、`ruff check`、`ruff format --check`、Web `typecheck`/`lint`/`format`）、`make test`（Python 1,601 passed + Web 1,160 passed）与 `cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build` 全部通过；补全锁定 extras 后复跑 `make check` 仍全绿。<br>2. 逐行审查 11 个修改的 Python 测试文件 diff，全部仅迁移导入路径、字符串 patch 目标与格式折行，零断言削弱。<br>3. `git mv` 保留 18 个移动文件的重命名历史。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git status -sb` / `git diff -M --stat HEAD` / `git diff -M --cached --stat` | 通过（51 个跟踪文件变更，18 个 `git mv` 在索引为 100% 重命名、工作区综合 diff 识别 15 个重命名；零越界；`mobile/` 零改动） |
| AST 符号与导入独立审计（`ast_compare.py` + `host/` 全量 import / logger / 导出核对） | 通过（Python 179/179 顶层符号一致、logger 不变、`host/` 176 条 import 零外壳/反向依赖；TS 9 个服务导出与 29 个桥接方法 100% 对齐） |
| 静态 `rg` 核对（前端 `pywebview`/`__confluaAndroidShell`/`shell/` 依赖、Python 旧路径、全仓 `packaging/` 路径） | 通过（全部命中完全符合 A02/A03/A05 边界，零旧路径残留） |
| `make help`（Windows + GNU Make 4.4.1 via Cygwin64） | 通过（可见 `Desktop (PyWebView):` 及 `desktop-dev`/`desktop-build`/`desktop-smoke`/`desktop-restart`） |
| `make check`（初始环境及 `uv sync --all-groups --all-extras --locked` 后复跑） | 通过（`mypy src tests` 516 files / `migrations` 10 files / `scripts` 6 files 全 0 错；`ruff check` 通过；`ruff format --check` 1,274 files 通过；Web `vue-tsc --build` / `eslint .` / `prettier --check .` 全通过） |
| `make test` | 通过（`pytest tests/unit scripts/test_agent.py` **1,601 passed** in 64.87s；`vitest run` **179 files / 1,160 passed** in 18.57s） |
| `cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build` | 通过（lint / typecheck 通过；vitest **179 files / 1,160 passed** in 19.31s；`vite build --mode prod` 3,291 modules built in 10.86s） |
| `make desktop-build`（Windows x64） | 首次因新 worktree `.venv` 未安装锁定 extras 报 `webview/js/api.js` 缺失；执行 `uv sync --all-groups --all-extras --locked` 补齐 8 个锁定依赖后重跑**通过**，产出 `dist/conflua-0.228.0-windows-x64.zip`（42,196,966 bytes，932 项） |
| `make desktop-smoke`（Windows x64） | 通过（`Packaged CLI and stdio MCP smoke checks passed`） |
| 打包制品结构、`_internal/conflua.pyz` 模块清单、隔离 CLI/migrate 与 `validate_desktop_archive` 核验 | 通过（顶层仅 `conflua.exe`/`conflua.com`/`_internal/`；PYZ 含全部 23 个新 desktop 模块且零旧模块；`conflua.com --version` 输出 `0.228.0`；`conflua-cli.exe migrate -o json` 成功；更新器归档校验无异常） |
| Windows GUI 人工冒烟清单（窗口几何恢复、重复启动置前、托盘/未读、关闭确认、文件/目录对话框、打开资源管理器/终端、远程访问设置页、检查更新） | 未运行（当前为无 GUI 交互的自动化验收终端；核心逻辑已由单测覆盖，建议发布或切入下游前由人工在打包产物 `dist/conflua/conflua.exe` 上抽检一次） |
| macOS `arm64`/`amd64` 打包与真机冒烟 | 未运行（当前主机为 Windows x64；待推送分支触发 GitHub Actions `Build desktop` 工作流在 `macos-15` / `macos-15-intel` runner 上验证） |

## Risks and conclusion / 风险与结论

- **验收结论**：无阻断缺陷。A02、A03、A04、A05、A06 全部通过；A01 全部自动化、静态、Windows 打包/冒烟与更新器归档核验通过（仅余人工 GUI 交互冒烟与 macOS CI 构建两项环境受限项）。**满足阶段性提交条件**；2026-12-23 12:05 主责复核真实 diff 后接受本验证结论，按用户 2026-12-23 11:48 授权执行阶段性提交。
- **低风险观察项（非阻断，不改本轮代码）**：
  - `tests/unit/bootstrap/test_desktop_layering.py` 原先对相对导入仅检查 `module == "pywebview"` 或 `pywebview.*` 前缀，未拦截 `from .. import pywebview`（`node.module is None`）。**2026-12-23 12:05 主责已补强**：新增 `node.level >= 2 and not module` 时检查 `alias.name == "pywebview"` 的分支，守护测试、`ruff` 与 `mypy` 复跑通过。
  - 新建 worktree 仅运行默认 `uv sync` 不含 `[project.optional-dependencies]`（`desktop` / `postgres`），执行 `make desktop-build` 前须先执行 `make deps`（或 `uv sync --all-groups --all-extras --locked`），属既有工具链前提，与本次改动无关。
- **剩余未覆盖项**：
  - Windows 打包产物 GUI 交互人工冒烟（可直接使用本轮已构建的 `dist/conflua/conflua.exe` 完成）；
  - macOS `amd64` / `arm64` 构建与 `make desktop-smoke`（推送后由 GitHub Actions `Build desktop` 验证）。
