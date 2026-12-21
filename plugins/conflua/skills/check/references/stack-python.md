# Python 质量门禁与 uv Makefile 工作流参考

## 1. uv 锁定环境与只读检查

遵循项目实际声明的工具与包管理器；采用 **uv + `uv.lock`** 的项目只使用 uv，不混用 Poetry 或裸 `pip`：

- `deps`：`uv sync --all-groups --locked`（同步锁定依赖与当前项目）；
- `check` / `test`：使用 `uv run --locked --no-sync`（环境缺失或 lock 漂移即失败，绝不隐式安装/升级）；
- 典型只读检查链（按项目实际启用工具删减）：

```bash
uv run --locked --no-sync ruff format --check src tests
uv run --locked --no-sync ruff check src tests
uv run --locked --no-sync mypy src
uv run --locked --no-sync pytest
```

- 扫描范围仅覆盖手写维护的 Python 源码与测试；生成物、vendor 与非交付文档用精确路径隔离，不靠宽泛 `.` + 全局 ignore 掩盖核心源码。

## 2. uv Python Makefile 公共入口标准

| Target | 职责 | 默认是否改源码 |
| --- | --- | --- |
| `make` (`help`) | 打印帮助（`.DEFAULT_GOAL := help`） | 否 |
| `make deps` | `uv sync --all-groups --locked`（混合项目叠加前端 frozen install） | 写环境目录 |
| `make install` | 安装可编辑全局 CLI（如 `uv tool install --editable .`）；若项目独立通过 `scripts/agent.py` 管理插件则按其声明显式 `check`/`apply` | 写用户目录 |
| `make check [fix=1]` | 聚合已启用只读质量检查（不拆出冗余 `lint`/`format` 子 target）；`fix=1` 为唯一自动修复开关 | 否（`fix=1` 例外） |
| `make test [cov=1]` | 默认只跑单元测试；`cov=1` 只追加覆盖率输出，不改变范围 | 否 |
| `make release` | 仅可分发 Python 包时用 `uv build` 生成 `dist/` 制品，禁隐式上传/同步 | 只写 `dist/` |
| `make clean` | 删除显式列出的构建/缓存目录 | 是（显式调用） |

硬性要求：
- 所有命令型 target 声明进 `.PHONY`；
- 产品 CLI 必须在 `[project.scripts]` 声明稳定命令名；Makefile 内维护脚本（如 `scripts/agent.py`）不算对外 CLI；
- 仅在项目确实需要该能力时保留对应 target，不为套模板造空 `install` / `release`。
