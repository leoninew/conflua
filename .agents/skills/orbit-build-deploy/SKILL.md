---
name: orbit-build-deploy
description: 通过 Pomelo Orbit MCP 运行 Conflua 镜像构建流水线、部署服务并完成运行态核验。用于把 Conflua 推送分支构建并发布到 Orbit 托管环境（如 tencent-cloud / conflua-default）；不用于本地桌面二进制打包、Android APK 构建、GitLab/GitHub Release 或修改 Orbit 基础设施配置。
---

# Conflua Orbit 构建与部署

通过 Pomelo Orbit MCP（`pomelo-orbit-mcp`）执行 Conflua 容器镜像构建流水线、部署目标服务并完成稳定性核验。

## 适用范围与前提

- **适用**：从远端分支（默认 `develop`）触发 Orbit CI 流水线、核对产出的容器镜像制品与自动派生版本、按明确授权部署目标服务并验证运行态。
- **不适用**：本地桌面包（`make desktop-build`）、Android APK（`make android-build`）、GitLab/GitHub Release、首次创建 Orbit 服务/路由，或修改数据库初始化凭据。
- **前置条件**：
  1. 待构建改动已提交并推送到远端目标分支（Orbit 流水线拉取远端仓库，不读取本地未推送改动）。
  2. 当前会话已挂载 `pomelo-orbit-mcp`（提供 `orbit_*` 工具）。若尚未接入，在客户端按本地 `pomelo-orbit` 仓库（通常与 `conflua` 仓库同级，如 `../pomelo-orbit`）中的 `.codex/config.toml` 配置 MCP：`command = "go"`、`args = ["run", "./cmd/server", "mcp"]`、`POMELO_ORBIT_APP__ENV = "development"`，并通过进程环境或本地忽略的 dotenv 文件提供 `POMELO_ORBIT_MCP__ACCESS_TOKEN`（禁止将 PAT 写入提交文件）。
  3. Pomelo Orbit 所依赖的本地 PostgreSQL（默认端口 `15432`）可用；任务队列需由 `pomelo-orbit` 的服务端（`task webapi`，热重载运行 `serve` 并监听 `9021`）或独立 `worker` 进程消费（若未启动，按步骤 3 征得用户授权后再处理）。

## 操作边界（必须遵守）

- **CI 成功不隐式授权 CD**：流水线运行成功仅产出镜像制品和派生版本；只有在用户明确要求“部署服务”时才执行 `orbit_deploy`，否则在核对产物后停止并汇报。
- **不擅自拉起开发服务**：发现队列无人消费（`waiting_to_run`）时，不要未经授权启动 `task webapi` 或独立 `worker`；获得用户明确授权临时启动后，必须在部署核验完成后停止并确认无残留进程。
- **保持原部署目录**：`orbit_deploy` 必须沿用服务当前已保存的 `deployment_directory`，修改目录不会迁移已有持久化数据。
- **凭据约束**：重新部署不会轮换已初始化的数据卷凭据；如涉及凭据轮换或清空卷，必须另行征得明确授权。

## 默认资源基线

以下为 Conflua 当前已知的 Orbit 资源标识，执行前仍须通过只读工具实时查询核对，禁止跳过查询直接硬编码提交：

| 资源 | 已知名称 / 编码 | 已知 ID | 说明 |
| --- | --- | --- | --- |
| 项目 / 环境 | `tencent-cloud`（`lhins-osbhqjwm`） | 实时查询（早期环境名 `orbit.preflite.cn`，ID `01M3GNT49A06PKQHYX6X6CDG8D`） | 先通过 `orbit_list_projects` 核对当前 `projects[].id` |
| 构建流水线 | `镜像构建流水线 conflua` | `01M92P2H4KGHZ95WDXJSP4518H` | 默认构建 `develop` 分支，产出 `conflua:<YYYYMMDD-HHMMSS>` 并通过 `ForkVersionForBuild` 自动派生 `build-<YYYYMMDD-HHMMSS>` |
| 目标服务 | `conflua-default` | `01M92P1J37FH0M4H8R9ZCDDWMP` | 运行容器 `conflua-conflua` |

## 执行步骤

按顺序执行以下 7 步；如用户仅要求构建不要求部署，执行至步骤 4 后直接跳到步骤 7 收尾汇报。

### 1. 核对远端代码并选定 Orbit 项目

1. 在 Conflua 仓库确认目标分支已推送到远端（如 `git status -sb` 与 `git rev-parse HEAD`），记下期望构建的分支名与 commit SHA。
2. 调用 `orbit_list_projects()`，从 `projects[]` 按 `name` / `code`（默认 `tencent-cloud` / `lhins-osbhqjwm`）取得目标 `projects[].id`（记作 `<PROJECT_ID>`）。
3. 调用 `orbit_select_project(project_id=<PROJECT_ID>)` 绑定当前 MCP 连接作用域（后续项目级工具沿用此作用域，不再传 `project_id`）。
4. 调用 `orbit_get_project_environment()`，记下 `environment.target_revision`（部署时必填）。

### 2. 定位流水线与目标服务

1. 调用 `orbit_list_pipelines(kind="application", search="conflua")`，从 `pipelines[]` 确认目标 `pipelines[].id`（`<PIPELINE_ID>`）与 `pipelines[].application_id`（`<APP_ID>`）。
2. 如需部署，调用 `orbit_list_services(search="conflua")` 从 `services[]` 找到目标 `services[].id`（`<SERVICE_ID>`），再调用 `orbit_get_service(service_id=<SERVICE_ID>)`，记录：
   - `service.application_id`（`<APP_ID>`）
   - `service.deployment_directory`
   - 部署前的 `service.version_id` 与 `service.version_label`（用于对比和必要时回滚）
   - `service.pending_deploy`

### 3. 触发构建流水线并等待完成

1. 调用 `orbit_trigger_pipeline(pipeline_id=<PIPELINE_ID>, repository_ref=<BRANCH>)`（使用默认分支时可省略 `repository_ref`），从返回结果记下 `run_id`（即 `run.id`）。
2. 调用 `orbit_wait_pipeline_run(run_id=<RUN_ID>, timeout_seconds=300)`（允许 `1..1800`，默认 `300`），检查返回的 `status`、`timed_out` 与 `run`。
3. 按返回状态处理：
   - **`ran_to_completion`**：进入步骤 4。
   - **持续停留在 `waiting_to_run`**：通常是本机仅运行 PostgreSQL（`15432`）而 `pomelo-orbit` 的队列消费进程（`task webapi` / `serve` 或独立 `worker`）未启动，导致队列无人消费。
     - **保留该 `run_id`（不要取消）**，向用户汇报队列阻塞原因，请用户启动 `task webapi` 或明确授权临时启动独立 `worker`。
     - 仅在获得明确授权后，在本地 `pomelo-orbit` 仓库根目录（如 `../pomelo-orbit`）临时拉起独立 `worker`：
       ```bash
       # Bash（二选一：源码运行或运行已构建产物）
       POMELO_ORBIT_APP__ENV=development go run ./cmd/server worker
       POMELO_ORBIT_APP__ENV=development ./bin/air-api/pomelo-orbit worker
       ```
       在 Windows PowerShell 中改为先设置 `$env:POMELO_ORBIT_APP__ENV = "development"`，再运行 `go run ./cmd/server worker` 或 `./bin/air-api/pomelo-orbit.exe worker`。
     - `worker` 就绪后，再次调用 `orbit_wait_pipeline_run(run_id=<RUN_ID>, timeout_seconds=300)` 等待完成。
   - **超时（`timed_out: true`）且仍在运行**：继续调用 `orbit_wait_pipeline_run`，或用 `orbit_get_pipeline_run(run_id=<RUN_ID>)` 复查状态与 `run.stages`。
   - **失败或取消**：查看 `run.error_message` 并从 `run.stages[]` 找到失败的 `id`（`<STAGE_RUN_ID>`），调用 `orbit_pipeline_stage_log(run_id=<RUN_ID>, stage_run_id=<STAGE_RUN_ID>, offset=0)` 分页读取日志定位原因；需重跑用 `orbit_retry_pipeline_run(run_id=<RUN_ID>)`，需中止用 `orbit_cancel_pipeline_run(run_id=<RUN_ID>)`。

### 4. 核对制品与自动派生版本

1. 从步骤 3 `orbit_wait_pipeline_run` 返回的 `run`（或随时重调 `orbit_get_pipeline_run(run_id=<RUN_ID>)` 得到的 `run`）中的 `run.version_binding` 读取：
   - `generated_version_id`（`<GENERATED_VERSION_ID>`）
   - `generated_version_label`（如 `build-20261212-023834`）
   - `application_id`（`<APP_ID>`）
2. 调用 `orbit_list_pipeline_run_artifacts(run_id=<RUN_ID>)`，从 `artifacts[]` 确认：
   - 产出镜像制品 `artifacts[].id` 与 `artifacts[].image_ref`（如 `conflua:20261212-023834`）；
   - `artifacts[].source_commit_sha` 与步骤 1 预期的远端提交一致。
3. 若本次请求仅含构建不含部署，跳至步骤 7 清理临时 Worker 并汇报结果。

### 5. 部署服务（仅在明确授权部署时）

1. 可选预检：如需先核对渲染后的 Compose，调用 `orbit_preview_version(version_id=<GENERATED_VERSION_ID>)` 或 `orbit_preview_service(service_id=<SERVICE_ID>)`。
2. 调用 `orbit_deploy`：
   - `service_id`: 步骤 2 确认的 `<SERVICE_ID>`
   - `deployment_directory`: 步骤 2 确认的 `service.deployment_directory`（保持原值）
   - `environment_target_revision`: 步骤 1 确认的 `environment.target_revision`（若期间环境变更，先重调 `orbit_get_project_environment()` 读取最新值）
   - `version_id`: 步骤 4 产出的 `<GENERATED_VERSION_ID>`
   - 从返回结果记录 `deployment_id`（即 `deployment.id`）。
3. 调用 `orbit_wait_deployment(deployment_id=<DEPLOYMENT_ID>, timeout_seconds=300)`，检查返回的 `status`、`timed_out` 与 `deployment`（含 `deployment.duration_ms` 耗时）。
   - 若 `timed_out: true` 且仍未达终态，继续调用 `orbit_wait_deployment` 或用 `orbit_deployment_status(deployment_id=<DEPLOYMENT_ID>)` 查进度。
   - 若部署失败，调用 `orbit_deployment_logs(deployment_id=<DEPLOYMENT_ID>, offset=0)` 与 `orbit_runtime_compose_logs(service_id=<SERVICE_ID>)` 排查，禁止在原因未明时盲目重复触发部署。

### 6. 运行态核验（必做）

1. 调用 `orbit_verify_deployment(application_id=<APP_ID>, deployment_id=<DEPLOYMENT_ID>)`（服务端默认执行 60 秒稳定性观察窗口，每 2 秒轮询采样）。
2. 同时确认以下全部验收条件，缺一不可：
   - `conclusion == "consistent"`；
   - `drift_detected == false`；
   - `stability.state == "stable"`（采样窗口内零重启/异常）；
   - 目标容器（如 `conflua-conflua`）已切换到本次新镜像（必要时用 `orbit_runtime_compose_ps(service_id=<SERVICE_ID>)` 核对 `containers[].id` 与 `containers[].image`）；
   - 调用 `orbit_get_service(service_id=<SERVICE_ID>)` 确认 `service.pending_deploy == false`。
3. 若核验返回非 `consistent` 或检测到漂移，使用 `orbit_verify_deployment(..., detail=true)` 与 `orbit_runtime_compose_logs(service_id=<SERVICE_ID>)` 排查并如实汇报失败，不宣称部署完成。

### 7. 收尾清理与汇报

1. **关闭临时 Worker**：若步骤 3 曾按授权临时启动本地独立 `worker`，立即停止该进程，并在本机复核无残留 `pomelo-orbit` 进程（Linux/macOS 可用 `pgrep -af pomelo-orbit`；Windows PowerShell 可用 `Get-Process | Where-Object { $_.ProcessName -match 'pomelo-orbit' }` 或检查 `Get-CimInstance Win32_Process` 中命令行包含 `pomelo-orbit` / `cmd/server` 的残留进程）。
2. **结构化汇报**：至少包含以下实测证据字段：
   - 项目/环境名称与标识；
   - 流水线名称与 ID、运行 ID、终态、分支与 commit SHA；
   - 制品 ID 与镜像标签、自动生成版本名称与 ID；
   - 服务名称与 ID、部署 ID、终态与耗时（`deployment.duration_ms`，如已部署）；
   - `orbit_verify_deployment` 结论（`consistent`、`drift_detected`、`stability.state`）、运行容器 ID/镜像及 `service.pending_deploy` 状态（如已部署）；
   - 临时 Worker 启停与清理状态（若本次曾临时启动）。

## 回滚方式

若新版本核验失败或运行异常且需回退：

1. 重新调用 `orbit_get_project_environment()` 读取当前最新的 `environment.target_revision`。
2. 调用 `orbit_deploy`，将 `version_id` 设为步骤 2 记录的部署前旧 `service.version_id`，使用相同的 `service_id`、`deployment_directory` 与第 1 步刚读取的最新 `environment_target_revision`。
3. 调用 `orbit_wait_deployment` 等待到达 `ran_to_completion`，并再次执行步骤 6 的 `orbit_verify_deployment` 与 `orbit_get_service` 确认回滚后的容器镜像、`pending_deploy == false` 及稳定性。
4. 回滚仅切换容器配置与镜像版本，不会回退已经执行的数据库 schema 迁移或数据变更；若新版本包含不可逆迁移，先与用户确认数据回退策略。
