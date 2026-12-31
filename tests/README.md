# 测试说明

- **Rust 后端与桌面宿主单测**：位于 `crates/*/src/` 与 `crates/*/tests/`（另见 `desktop/src/`），通过 `cargo test --workspace --locked` 运行。
- **打包与维护脚本单测**：位于 `tests/unit/packaging/` 与 `scripts/test_agent.py`，通过 `uv run --locked --no-sync pytest tests/unit/packaging scripts/test_agent.py` 运行（Python 侧不再维护后端业务单测）。
- **Web 前端单测**：位于 `web/tests/`，通过 `cd web && corepack pnpm run test` 运行。
- **Rust 黑盒契约测试**：位于 `tests/contract/`，默认自动定位 `target/{release,debug}/conflua-cli[.exe]`（可通过 `CONFLUA_CONTRACT_CMD` / `CONFLUA_CONTRACT_SERVER_CMD` 覆盖），按需运行：

```bash
cargo build -p conflua-cli --locked
uv run --locked --no-sync pytest tests/contract -v
```

`make test` 默认执行 `tests/unit/packaging/`、`scripts/test_agent.py`、Web 前端单测与全量 `cargo test --workspace --locked`。
