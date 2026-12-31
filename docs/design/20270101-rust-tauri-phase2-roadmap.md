# Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图

最后修改时间: 2027-01-01 04:20:00

本文档基于主线 `develop @ a5ad7a7a` 的实测代码与耦合盘点，将 [20261228-pure-rust-evolution-assessment.md](./20261228-pure-rust-evolution-assessment.md) 中粗粒度的 Phase II（Stage 6 [20261228-rust-native-tauri-fusion.md](../intent/20261228-rust-native-tauri-fusion.md) 与 Stage 7 [20261228-rust-architecture-and-debt-cleanup.md](../intent/20261228-rust-architecture-and-debt-cleanup.md)）细化为**由浅入深、严格对等实现、无实施期未决项、可逐项自主推进验证和提交的 4 个实施阶段与 10 个 `/conflua:flow` 任务**，最终达成**核心业务 100% 纯 Rust 化**与 **Tauri 2 真单进程原生融合**。

## 1. 基线实测与现状约束（`develop @ a5ad7a7a`）

Phase I（Stage 0–5）已于 `bf5a95e9` 合入 `develop`；合入后的性能专项、外部会话收件箱（`0006` 迁移）与默认模型/推理强度持久化（`0008` 迁移）均只面向 Rust 后端迭代。

| 区域 | 当前技术栈 | 实测规模 | 现状与待解决缺口 |
| --- | --- | --- | --- |
| 核心业务后端与 CLI | Rust `1.101.0`（9 crates） | 164 `.rs` / `134,829` 行 | 415 条 Rust 单测覆盖完整业务；但 `conflua-cli` 仍内嵌 `desktop_host.rs`（1,559 行）与 `axum`/`conflua-http`（体积 ~21.5 MiB），且多个 Phase I 直译文件膨胀至 3k–7.8k 行 |
| 桌面壳 `desktop/` | Tauri 2（Rust） | 17 `.rs` / `5,343` 行 | 仍以 D02 JSON Lines 拉起 `conflua-cli desktop-host` 子进程（`sidecar.rs` 923 行、`protocol.rs` 298 行、`backend.rs` 150 行、`job_object.rs` 152 行）；WebView 控制面仍走 21 条 `/local/desktop/*` HTTP/SSE 路由（`desktop_routes.rs` 983 行）与 `X-Conflua-Desktop-Token` |
| 公网中继网关 `gate/` | Go `1.24` | 29 `.go` / `8,773` 行（37 测试） | 与 `crates/conflua-remote/src/protocol.rs` 各自维护一套隧道帧、心跳与配对协议，仓库长期并存 Rust + Go 双栈 |
| 开发入口与运行时 Hook | Makefile / Python | `Makefile`、`scripts/`、`export_session_id.py` | `make webapi`/`migrate`/`install`/`uninstall` 仍调用 Python；`version_calc.py`、`desktop_build.py`、`release.py`、`tests/contract/conftest.py` 仍耦合 `src/conflua/`；Claude SessionStart Hook 运行期依赖 `python3` |
| 遗留 Python 后端与旧单测 | Python `3.12` | `src/conflua/` `64,037` 行 + `tests/unit/` `52,147` 行 | 自 `604aae3f` 停更分叉（缺 `0006`–`0008` 迁移与近期特性），已无法无损回退，但每轮 `make check`/`make test`/CI 仍持续承担其检查与单测开销 |

### 已拍板的全局红线与架构决策（无实施期待定项）

1. **对等实现总原则**：全部 10 个 Flow 均以**对外业务 API、CLI/MCP 契约、用户本地数据（`conflua.db`/`remote_access.db`/`preferences.json`/`ui-order.json`/`read-cursors.json`/`instances.json`）与 13 项正式发布资产 100% 对等零回归**为底线。
2. **老版本无感原地升级红线**：现网 Phase I Rust 与历史 Python 桌面更新器（`crates/conflua-desktop-host/src/update/archive.rs::validate_desktop_archive`）校验 Windows ZIP 含 `conflua/{conflua.exe,conflua-cli.exe,_internal/*}`、macOS ZIP 含 `Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/{conflua-cli,_internal/*}}`。阶段二单进程融合后统一保留**极薄 `conflua-cli` + `_internal/resources/`** 同一布局，确保老客户端 100% 无感原地升级。
3. **单向无环 Workspace 分层**：
   - 新增零重依赖 `crates/conflua-protocol`（由 `conflua-remote` 与 `conflua-gate` 共享，黄金向量收口至 `crates/conflua-protocol/fixtures/v1/`）；
   - 新增薄装配层 `crates/conflua-desktop-runtime`（组合业务 crates 供 `desktop/` 进程内调用，保持 `conflua-desktop-host` 与 `conflua-http` 解耦）；
   - 新增无头中继服务 `crates/conflua-gate`（零 `sqlx`/`conflua-storage`/`tauri`/`openssl` 依赖）。
4. **明确不纳入本轮主线的边界**：
   - `web/`（Vue 3 + TypeScript，106k 行）、`portal/`、`help/`：跨端 Web 界面与静态站，保持既有技术栈不变；
   - `mobile/`（Capacitor 9 + Kotlin Android，18.5k 行）：移动端壳与本地 Hub，不含核心业务后端；
   - `scripts/` 迁 Cargo `xtask` 与 `tests/contract/` Rust 化：暂不纳入本轮主线，待核心业务 100% Rust 化完成后按投入产出独立评估。

## 2. 总体实施路线图（4 阶段 · 10 个 `/conflua:flow` 任务）

```mermaid
flowchart TB
  subgraph S1["阶段一：浅层解耦与 Python 遗留后端退役"]
    F11["Flow 1.1: rust-dev-entrypoints-and-version-ssot<br/>开发入口与版本真源切至 Rust"]
    F12["Flow 1.2: rust-claude-session-hook<br/>Claude SessionStart Hook 收编进 Rust CLI"]
    F13["Flow 1.3: retire-python-backend-and-pyinstaller<br/>退役 src/conflua、PyInstaller 与旧单测"]
    F11 --> F13
    F12 --> F13
  end

  subgraph S2["阶段二：Tauri 2 单进程原生融合"]
    F21["Flow 2.1: tauri-embedded-backend-single-process<br/>后端进程内直嵌 Tauri，拆除 D02 sidecar"]
    F22["Flow 2.2: tauri-native-control-plane-ipc<br/>控制面全 Tauri IPC/Event，拆除 /local/desktop/*"]
    F23["Flow 2.3: thin-rust-cli-and-single-process-packaging<br/>极薄 conflua-cli 与单进程打包/升级适配"]
    F21 --> F22 --> F23
  end

  subgraph S3["阶段三：公网中继核心业务 gate Rust 化"]
    F31["Flow 3.1: rust-conflua-protocol-crate<br/>抽取零重依赖 conflua-protocol 与黄金向量对齐"]
    F32["Flow 3.2: rust-conflua-gate-service<br/>实现 crates/conflua-gate 并双实现契约对拍"]
    F33["Flow 3.3: rust-gate-cutover-and-go-retirement<br/>容器化压测、切流与 Go 工具链退役"]
    F31 --> F32 --> F33
  end

  subgraph S4["阶段四：Rust 核心架构合理化与历史清债"]
    F41["Flow 4.1: rust-core-architecture-debt-cleanup<br/>巨型模块拆解、错误与依赖收敛、全仓文档收口"]
  end

  F13 --> F21
  F23 --> F31
  F33 --> F41
```

## 3. 分阶段 `/conflua:flow` 意图与任务总表

每个任务均已落盘无未决项的 Intent 文档，并按固定顺序独立走完 **Plan → Implementation → Verification → Commit** 闭环。

### 阶段一：浅层解耦与 Python 遗留后端退役

| 序号 | Flow 标识与 Intent 文档 | 拆解方式 | 核心交付与验收边界 | 直接前置 |
| --- | --- | --- | --- | --- |
| **1.1** | [rust-dev-entrypoints-and-version-ssot](../intent/20270101-rust-dev-entrypoints-and-version-ssot.md) | 单一计划（3 步） | `make webapi`/`migrate`/`install`/`uninstall` 切至 Rust；`conflua-server` 补齐 `.env.<profile>` 开发配置项；版本唯一真源迁至根 `Cargo.toml`（`desktop/Cargo.toml` 继承）；解除 `scripts/` 与 `tests/contract/conftest.py` 对 `src/conflua` 导入依赖 | 无 |
| **1.2** | [rust-claude-session-hook](../intent/20270101-rust-claude-session-hook.md) | 单一计划 | `conflua-cli` 新增隐藏命令 `conflua hook claude-session-start`，替换 `plugins/conflua/hooks/export_session_id.py` 并更新 `hooks.json` 与 `scripts/test_agent.py`，端侧运行零 `python3` 依赖 | 1.1（可并行） |
| **1.3** | [retire-python-backend-and-pyinstaller](../intent/20270101-retire-python-backend-and-pyinstaller.md) | 单一计划（3 步） | 删除 `src/conflua/`、`packaging/tauri/backend.spec`、`alembic.ini`、Alembic Python 脚手架与遗留 Python 后端单测（完整保留 `migrations/*/sql/`）；精简 `pyproject.toml`/`uv.lock`/`Makefile`/CI、`sidecar=python` 与 `tests/contract/` | 1.1、1.2 |

### 阶段二：Tauri 2 单进程原生融合

| 序号 | Flow 标识与 Intent 文档 | 拆解方式 | 核心交付与验收边界 | 直接前置 |
| --- | --- | --- | --- | --- |
| **2.1** | [tauri-embedded-backend-single-process](../intent/20270101-tauri-embedded-backend-single-process.md) | 单一计划（2 步） | 新增薄装配 crate `crates/conflua-desktop-runtime`，`desktop/` 在 Tauri 共享 Tokio 运行时内进程内直启 `axum` 与调度器、直调 `DesktopHostService`；删除 `sidecar.rs`/`protocol.rs`/`backend.rs`/`job_object.rs` 与 `ureq`（本步前端零改动，先完成单进程隔离验证） | 1.3 |
| **2.2** | [tauri-native-control-plane-ipc](../intent/20270101-tauri-native-control-plane-ipc.md) | 单一计划（3 步） | 桌面控制面全面升级为 Tauri `#[tauri::command]` + 原生 Event（精确 loopback origin 最小权限）；收敛 `web/src/services/shell/` 移除 `SseParser` 与 token 注入；彻底删除 `desktop_routes.rs` 21 条 `/local/desktop/*` 路由与 `X-Conflua-Desktop-Token` | 2.1 |
| **2.3** | [thin-rust-cli-and-single-process-packaging](../intent/20270101-thin-rust-cli-and-single-process-packaging.md) | 单一计划（3 步） | 删除 `conflua-cli` 服务端依赖与 `desktop-host` 子命令（瘦身为极薄 CLI/57 MCP/离线命令）；适配 `desktop_build.py`/CI/单进程冒烟，保持薄 CLI + `_internal/resources/` 升级兼容布局并实测体量/冷启/RSS | 2.2 |

### 阶段三：公网中继核心业务 `gate/` Rust 化与协议统一

| 序号 | Flow 标识与 Intent 文档 | 拆解方式 | 核心交付与验收边界 | 直接前置 |
| --- | --- | --- | --- | --- |
| **3.1** | [rust-conflua-protocol-crate](../intent/20270101-rust-conflua-protocol-crate.md) | 单一计划（2 步） | 新增零重依赖 `crates/conflua-protocol` 与 `fixtures/v1/` 黄金向量（与 Go 向量逐字节一致校验）；`conflua-remote` 切换直接消费并保持与 Go `gate/` 100% 互通 | 2.3 |
| **3.2** | [rust-conflua-gate-service](../intent/20270101-rust-conflua-gate-service.md) | 4 子任务（`T01`–`T04`） | 新增 `crates/conflua-gate` 100% 对等复刻 `serve`/`instance` CLI、哈希实例存储、TOFU/多代接管、64 流背压、配对/设备认证 Broker、HTTP/WS 代理与安全头/CSP、静态/门户/`/docs/` 托管；迁移 37 项测试并与 Go 版双实现契约对拍 | 3.1 |
| **3.3** | [rust-gate-cutover-and-go-retirement](../intent/20270101-rust-gate-cutover-and-go-retirement.md) | 单一计划（3 步） | `web/` 与 4 份 `Dockerfile*` 黄金向量切至 `crates/conflua-protocol/fixtures/v1`；`gate/Dockerfile*` 与 `Makefile` 切至 Rust `conflua-gate`；压测验收后删除 Go 源码与 `go.mod`/`go.sum`，核心业务达成 100% 纯 Rust | 3.2 |

### 阶段四：Rust 核心架构合理化与历史清债

| 序号 | Flow 标识与 Intent 文档 | 拆解方式 | 核心交付与验收边界 | 直接前置 |
| --- | --- | --- | --- | --- |
| **4.1** | [rust-core-architecture-debt-cleanup](../intent/20270101-rust-core-architecture-debt-cleanup.md) | 4 子任务（`T01`–`T04`） | 严格零行为变更：拆解 10 处 3k–7.8k 行巨型 Rust 单文件、清零废弃 `sidecar.rs` 等过渡残留、收敛 `thiserror` 与 `cargo tree -d` 直接重复依赖、全仓架构与用户文档终版收口及全栈终局验收 | 3.3 |

## 4. 远期可选扩展（不在本轮主线内）

待本轮 10 个 Flow 全部交付后再独立评估：
1. **工程脚本 `xtask` 化与契约测试 Rust 化**：将 `scripts/` 收编为 Cargo `xtask`、将 `tests/contract/` 高价值用例迁入 Rust 集成测试，实现开发机与 CI 零 Python 依赖；
2. **移动端技术栈评估**：评估 `mobile/`（Capacitor 9 + Kotlin Android）是否长期保持原生壳或引入共享 Rust 核心原语。

## 5. Phase II 完工状态与核心实测成果

4 个阶段共 10 个 `/conflua:flow` 任务（`Flow 1.1`–`Flow 4.1`）已全部实施并通过终局全栈验证，核心业务达成 **100% 纯 Rust** 与 **Tauri 2 单进程原生融合**。

### 5.1 交付闭环总览

| 阶段 | Flow | 状态 | 交付结果 |
| --- | --- | --- | --- |
| 阶段一 | `1.1` `rust-dev-entrypoints-and-version-ssot` | 已交付（`9b76c758`） | `make webapi`/`migrate`/`install`/`uninstall` 切至 Rust，根 `Cargo.toml` 确立为版本唯一真源 |
| 阶段一 | `1.2` `rust-claude-session-hook` | 已交付（`920cae35`） | `conflua hook claude-session-start` 收编至 Rust CLI，删除 `export_session_id.py` |
| 阶段一 | `1.3` `retire-python-backend-and-pyinstaller` | 已交付（`cfef7fdc`） | 彻底退役 `src/conflua/`、PyInstaller `backend.spec`、Alembic Python 脚手架与旧 Python 后端单测 |
| 阶段二 | `2.1` `tauri-embedded-backend-single-process` | 已交付（`ce472b1a`） | 新增 `crates/conflua-desktop-runtime`，Rust 后端直嵌 Tauri 2 主进程，拆除 D02 sidecar/`ureq`/Job Object |
| 阶段二 | `2.2` `tauri-native-control-plane-ipc` | 已交付（`ea346cc3`） | 桌面控制面全面迁至 Tauri 2 原生 IPC + Event，彻底拆除 21 条 `/local/desktop/*` HTTP/SSE 路由与 token |
| 阶段二 | `2.3` `thin-rust-cli-and-single-process-packaging` | 已交付（`8d5ea705`） | 拆离 `conflua-cli` 全部服务端依赖产出极薄 CLI，适配单进程打包、升级兼容布局与 `--smoke-embedded` |
| 阶段三 | `3.1` `rust-conflua-protocol-crate` | 已交付（`61ed83d8`） | 抽取零重依赖 `crates/conflua-protocol` 与 `fixtures/v1/` 黄金向量，`conflua-remote` 切换直接消费 |
| 阶段三 | `3.2` `rust-conflua-gate-service` | 已交付（`01337e45`） | 新增纯 Rust `crates/conflua-gate`（零 OpenSSL），100% 行为对等复刻 Go `gate/` 并完成双实现黑盒对拍 |
| 阶段三 | `3.3` `rust-gate-cutover-and-go-retirement` | 已交付（`d837406c`） | 黄金向量、`gate/Dockerfile*`、`Makefile` 与契约测试全量切至 Rust `conflua-gate`，彻底退役 Go 源码与 `go.mod`/`go.sum` |
| 阶段四 | `4.1` `rust-core-architecture-debt-cleanup` | 已交付（终局验收通过） | 10 处 3k–7.8k 行巨型 Rust 文件零行为变更拆解、删除废弃 `sidecar.rs`、统一 workspace 依赖与全仓文档收口 |

### 5.2 核心实测指标对比

| 指标 | Phase II 基线（`a5ad7a7a`） | Phase II 终局实测（`Flow 4.1`） | 变化说明 |
| --- | --- | --- | --- |
| 遗留 Python 核心后端 `src/conflua/` | `64,037` 行 + `52,147` 行旧单测 | **0 行（已删除）** | 维护脚本与黑盒契约测试保留轻量 `pyproject.toml`（`package = false`） |
| Go 中继源码 `gate/**/*.go` | `29` 文件 / `8,773` 行 | **0 文件 / 0 行（已删除）** | 仅保留 `gate/Dockerfile` 与 `gate/Dockerfile.cn`（构建 Rust `conflua-gate`） |
| Rust 核心规模（12 crates + `desktop/`） | `9` crates / `181` `.rs` / `140,172` 行 | **`12` crates + `desktop/` / `264` `.rs` / `154,514` 行** | 完整吸收桌面单进程与公网中继网关，模块层次单向无环 |
| 10 处巨型 Rust 单文件（`> 3,000` 行） | `10` 文件合计 `44,224` 行（最大 `7,843` 行） | **52 个生产子文件（最大 `1,066` 行，全部 `≤ 1,200` 行）+ 10 个独立 `tests.rs`** | 严格零行为变更，全部公开与 `pub(crate)` 符号再导出 |
| 极薄 `conflua-cli` release 二进制（macOS arm64） | `~21.53 MiB`（内嵌 `axum`/`conflua-http`） | **`11.72 MiB`（`12,289,056` bytes）** | 体积缩减 `45.6%`，零服务端与 HTTP 框架依赖 |
| 单进程 `Conflua.app` / ZIP（macOS arm64） | 双进程 Tauri + Rust sidecar | **`Conflua.app` `71 MiB` / ZIP `28.58 MiB`（`29,966,752` bytes）** | 保持 `_internal/resources/` 与薄 CLI 布局，兼容存量客户端原地升级 |
| 单进程无头冒烟（`--smoke-embedded`） | 双进程 D02 JSON Lines 启动 | **就绪 `32.08 ms`，RSS `30.48 MiB`** | 含 `/healthz`、`/static/`、`/local/desktop/shell=404`、托盘 PNG、薄 CLI 与 stdio MCP 闭环验证 |
| 纯 Rust `build/gate`（macOS arm64） | Go `gate` 二进制 | **`7.01 MiB`（`7,353,584` bytes），零外部 OpenSSL 动态链接** | [Flow 3.3 压测验证](../verification/20270101-rust-gate-cutover-and-go-retirement.md)：12 实例并发代理 `5,959 req/s`、64 并发流大载荷背压 `167.6 MiB/s`（`64/64` 槽位回收）、WS 1,200 帧突发 `69,902 msg/s` |
| 全栈终局自动化验证 | 含遗留 Python 后端单测 | **`make check` 全绿；`make test`（Python `214` + Web `210` 文件/`1,428` + Rust `502`）；`make gate-test`（`52`）；`pytest tests/contract`（`94` 全通过）** | 全部黑盒 HTTP / CLI / MCP / 远程访问 / Worktree / 升级回滚契约 100% 通过 |
