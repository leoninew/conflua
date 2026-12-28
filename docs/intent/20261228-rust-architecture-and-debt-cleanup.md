# Intent / 意图：rust-architecture-and-debt-cleanup

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase II — 分界线之后（Stage 7：架构合理化、全栈单语言统一与彻底清债）**。前置依赖：[20261228-rust-native-tauri-fusion.md](20261228-rust-native-tauri-fusion.md) 已稳定交付。
- **问题**：
  1. Phase I 为实现与 Python 100% 对等，在领域模型、错误映射、配置层、并发调度与老版本迁移兼容上不可避免地保留了“Python 直译痕迹”与历史包袱；
  2. 仓库内仍滞留已不再用于生产的 Python 后端（`src/conflua/`）、PyInstaller 配置（`packaging/tauri/backend.spec`）、Python 双轨测试与多套工具链维护成本；
  3. 公网中继 `gate/`（8.8k 行 Go）与 Rust 后端 `conflua-remote` 仍各自维护一份隧道帧、心跳与配对协议实现，仓库并存 Rust + Go 两套系统语言。
- **目标**：在彻底稳定的纯 Rust 单进程底座上，执行一次**有审批清单、可审计的架构合理化与历史清债总收口**——退役 Python 后端与 PyInstaller、清理直译样板与过期兼容债、重塑符合 Rust 惯用法的清晰分层与并发架构，并将 `gate/` 收编入同一 Cargo Workspace，实现真正意义上的全栈纯 Rust 轻盈演进。

## Scope / 范围

- **纳入本轮范围**：
  1. **彻底退役 Python 后端与 PyInstaller 打包链**：
     - 删除 `src/conflua/`、`tests/unit/`（Python 后端单测）、`packaging/tauri/backend.spec`、`alembic.ini`、以及 `pyproject.toml`/`uv.lock` 中不再需要的后端依赖；
     - 收口 `Dockerfile` / `Dockerfile.cn` 为多阶段纯 Rust `conflua-server` 极小镜像；
     - 评估并决策仓库维护脚本（`scripts/`）是否保留最小工具集或迁入 `xtask`（纯 Rust 工程构建入口），彻底统一 `Makefile` 与 CI 门禁；
  2. **显式清单清债与 Rust 架构合理化**：
     - 拉出**逐条待审批减法清单**，清理 Phase I 为贴合 Python 留下的冗余适配层、直译 DTO 包装、过期迁移补丁（继续保留用户配置 `preferences.json` 忽略未知旧字段的向后兼容原则）；
     - 优化 Rust 领域边界、错误处理（`thiserror` 分层错误收敛）、并发模型（消除不必要的锁竞争与克隆）、Workspace 依赖去重（`cargo tree -d`）与构建加速；
  3. **`gate/` Rust 化与协议单一事实源**：
     - 抽取 `crates/conflua-protocol`（零重依赖，仅含隧道帧、心跳、配对与鉴权原语），由 `conflua-remote` 与 Rust 版 `gate` 共同依赖；
     - 用 Rust 重写并替换现有 `gate/`（8.8k 行 Go），完成公网隧道压测、容器部署验证与平滑切流，最终退役 Go 工具链；
  4. **全仓工程文档与开发者体验收敛**：全面更新 `README*.md`、`desktop/README.md`、`docs/guide/`、`help/content/` 与架构文档为纯 Rust 唯一口径。
- **明确不纳入范围**：
  - 任何未经清单显式批准的对外 API 破坏性变更或老用户本地数据（`conflua.db`、`remote_access.db`、`device.json`）不兼容修改；
  - 夹带与清债无关的大型新产品功能。

## Acceptance criteria / 验收标准

- **A01（Python 后端与 PyInstaller 零残留）**：仓库内不再存在 Python 后端运行时与 PyInstaller 打包链；Docker/Orbit 无头服务端镜像切换为纯 Rust `conflua-server` 并通过运行态核验。
- **A02（显式清债清单 100% 可审计）**：每一项删除的兼容路径与架构重构项均在 Plan 清单中列明原因、影响面与回退策略并获用户确认；存量用户数据目录与客户端平滑升级零破坏。
- **A03（`gate` 与 `conflua-remote` 协议单一事实源）**：隧道与配对协议仅在 `crates/conflua-protocol` 维护一份实现，严格单向无环且不把数据库/GUI 依赖引入 `gate` 二进制；Rust 版 `gate` 通过并发压测与真实远程访问端到端验收。
- **A04（全仓精简门禁与文档全绿）**：收口后的全仓 `make check`、`make test`、双平台桌面签名打包与冒烟、Rust `gate` 构建、`help/` 构建及文档相对链接全部通过，零敏感信息与个人路径泄露。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 4 条子任务：`T01` 显式清单清债与 Rust 架构合理化、`T02` `conflua-protocol` 抽离与 `gate/` Rust 化收编、`T03` Python 后端/PyInstaller 退役与 `xtask`/容器镜像收敛、`T04` 全仓精简验收与文档收口。

## Questions and decisions / 未决问题与决定

- **Q01（`scripts/` 运维脚本去留）**：`scripts/desktop_build.py`、`desktop_restart.py`、`android_run.py`、`release.py`、`version_calc.py` 是否统一迁为 Cargo `xtask`（达成开发机连 Python/uv 都不必安装），还是保留轻量脚本，在进入本阶段 Plan 前由用户拍板。
- **Q02（待清理历史兼容清单）**：进入本阶段 Plan 时，基于当时真实线上客户端版本分布生成逐条清债审批表。

## Risks and review / 风险与审查记录

- **风险**：
  - `gate` 承担公网实时流量中继，切换 Rust 版前须在独立环境完成并发连接、弱网重连、内存上限与 TLS 压测，并保留灰度回滚能力；
  - 退役 Python 后端前须逐项盘点 CI、Orbit 部署、帮助站与发布脚本对 `src/conflua/` 的隐式引用（如版本号单一真源改为 `Cargo.toml`）。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
