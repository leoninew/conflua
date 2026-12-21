---
name: check
description: 运行、设计或审查多语言项目的质量门禁（format、lint、typecheck、static analysis、test）与公共工作流入口（Makefile / Taskfile / package scripts）。适用于质量验证、工具链排障、ESLint/Prettier、golangci-lint v2、uv Python 或 .NET 门禁配置。
---

# 开发质量门禁与工具链治理

用于两类场景：① **运行项目已有质量门禁**并如实报告结果；② **设计或审查项目的质量工具链与公共入口**（Makefile / Taskfile / package scripts / ESLint / Prettier / golangci-lint / Ruff / dotnet format）。把仓库既有配置视为事实来源，不替项目强加工具、目录布局或包管理器。

## 一、通用执行原则

1. **先定范围，默认只读**：
   - 用户只要求某一类检查（如仅单测）时，不额外运行其他类；
   - 默认只读、离线、不安装或升级依赖、不自动写源码；只有用户明确要求 `--fix` / 格式化时才修改文件，修复后重跑只读检查并用 `git diff` 概述改动；
   - Monorepo 定位到受影响 package 的既有入口执行。
2. **发现入口的优先级**：
   1. 仓库或子目录的 `AGENTS.md` 与开发文档；
   2. CI 工作流、`Makefile`、`Taskfile.yml`、`justfile`；
   3. 构建清单与锁文件（`go.mod`、`pyproject.toml`/`uv.lock`、`package.json`/`pnpm-lock.yaml`、`*.slnx`/`*.csproj`、`pom.xml`）；
   4. 工具配置文件（`.golangci.yml`、`eslint.config.*`、`prettier.config.*`、`ruff.toml`、`.editorconfig`）。
3. **工具正交与工作流边界**：
   - Formatter 管机械风格、Linter 管风险与 import 解析、Type Checker 管类型契约、Tests 管业务行为，互不越界、互不打架；
   - 裸 `make` / `task` 只打印帮助且零副作用；`check` 默认只读，修复走显式开关（`fix=1` / `-- --fix` / `lint:fix`）；`test` 只跑默认安全单测，不混入破坏性外部操作或默认强制覆盖率；
   - 生成代码、vendor 与文档按最小精确范围声明纳入/排除策略，严禁用宽泛 ignore 掩盖手写源码。

## 二、按技术栈按需加载参考

执行排障、配置或审查工具链时，加载对应栈参考：

- **.NET / C#**（`dotnet format` / Analyzers / `TreatWarningsAsErrors` / EF 挂起模型检查）：[references/stack-dotnet.md](references/stack-dotnet.md)
- **Go**（`golangci-lint v2` / 离线门禁 / `GOTOOLCHAIN=local` / Go Taskfile 标准）：[references/stack-go.md](references/stack-go.md)
- **Python**（`uv` / Ruff / Mypy / Pyright / uv Python Makefile 标准）：[references/stack-python.md](references/stack-python.md)
- **Web / 前端**（ESLint 9 vs 10 闭合路线 / Prettier / Vue SFC / import 正反例探针 / Corepack）：[references/stack-frontend.md](references/stack-frontend.md)

## 三、结果报告与协作收口

如实报告每条**实际执行**的命令、工作目录、检查类别、退出状态（通过 / 发现问题 / 无法执行 / 未运行）与关键失败摘要：

- 不从 lint 通过推断测试通过；
- 未运行或被跳过的检查必须明确标明未运行；
- 缺少工具或缓存时报告真实阻塞原因与项目既有依赖安装约定，不擅自全局安装替代；
- 在 Conflua 频道中工作时，通过 `message_publish` 将核验结果发回频道（详见 [Conflua](../conflua/SKILL.md)）；可配合 [Lead](../lead/SKILL.md) / [Flow](../flow/SKILL.md) 验收，并在获用户授权后交由 [Commit](../commit/SKILL.md) 提交。
