---
name: orbit-build-deploy
description: 通过 Pomelo Orbit MCP 执行 Conflua 的跨项目镜像构建与部署：在 WIN-QRO2M48AF7N 构建并推送镜像到制品仓库 think/gitea，切换到 tencent-cloud 派生新版本、绑定镜像与制品仓库、更新 conflua-default 服务配置并完成线上部署与运行态核验（用户明确要求“仅构建/不部署”时止步于服务配置预检）。不用于本地桌面二进制打包、Android APK 构建、GitLab/GitHub Release、首次创建 Orbit 服务/路由或修改基础设施配置。
---

# Conflua 跨项目 Orbit 构建与部署

通过 Pomelo Orbit MCP（`pomelo-orbit-mcp`）完成 Conflua 的跨项目构建、版本配置与线上部署：在构建项目 `WIN-QRO2M48AF7N` 制作镜像并推送到共享制品仓库 `think/gitea`，再切换到部署项目 `tencent-cloud` 基于基准版本创建新版本、绑定镜像与制品仓库、更新目标服务配置并执行部署与稳定性核验。

## 适用范围与前提

- **适用**：从远端目标分支（默认 `develop`）在 `WIN-QRO2M48AF7N` 触发或复用构建流水线、核对推送至 `think/gitea` 的镜像与提交 SHA、切换到 `tencent-cloud` 基于基准版本派生新版本并绑定镜像/制品仓库、更新 `conflua-default` 服务配置、执行 `orbit_deploy` 并完成运行态核验；用户明确声明“仅构建”或“仅准备不部署”时，止步于渲染预检。
- **不适用**：
  - 本地桌面包（`make desktop-build`）、Android APK（`make android-build`）或 GitLab/GitHub Release。
  - 首次创建 Orbit 应用、服务、路由，或修改 Traefik 网关与基础设施。
  - 轮换已初始化持久化数据卷的数据库/服务凭据或清空数据卷。
- **前置条件**：
  1. 触发新构建时，待构建改动已提交并推送到流水线绑定的远端目标分支（流水线拉取远端 Git，不读取本地工作区改动；步骤 1 会对照流水线实时 `repository_url` 核验本地对应远端）。
  2. 当前会话已挂载 `pomelo-orbit-mcp`（提供 `orbit_*` 工具）。
  3. Pomelo Orbit 后端任务队列处于消费状态；若流水线持续停留在 `waiting_to_run`，不得未经授权擅自启动本机 `pomelo-orbit` 服务端或 worker。

## 操作边界（必须遵守）

- **按用户意图一次贯通，无需二次确认部署**：用户调用本 Skill 要求“构建并部署 / 构建和部署 / 发布上线”时，本次请求即视为已授权执行步骤 1–8 全流程，步骤 5 渲染预检通过后直接进入步骤 6（`orbit_deploy`）与步骤 7（`orbit_verify_deployment`），不再额外暂停索要部署授权；仅当用户明确限定“仅构建 / 只准备不部署”时，执行至步骤 5 完成 `orbit_preview_service` 预检后直接跳至步骤 8 收尾汇报。
- **严格隔离跨项目作用域**：`orbit_select_project` 会切换当前 MCP 连接的项目作用域。每次跨项目前必须显式调用 `orbit_select_project`；构建统一在 `WIN-QRO2M48AF7N` 执行，禁止使用 `tencent-cloud` 侧历史本地构建流水线（`01M92P2H4KGHZ95WDXJSP4518H`，仅本地构建不推送 `think/gitea`，即使 `WIN-QRO2M48AF7N` 阻塞也不可退回该流水线），也禁止将构建项目侧对象 ID 混用到部署项目。部署项目仅引用 `think/gitea` 推送制品的 `artifact_id`、`artifact_registry_id` 与 `image_ref`，基于 `tencent-cloud` 应用基准版本重新 Fork。
- **必须绑定制品仓库并保留原组件配置**：调用 `orbit_update_version_component_basic` 时，必须原样保留从基准版本 Fork 出的 `name`（`conflua`）、`pull_policy`、`restart_policy`（以及原组件非空时的 `command`、`entrypoint`），仅更新 `image` 为 `<IMAGE_REF>`，并显式传入 `artifact_id` 与 `artifact_registry_id`（`think/gitea`，用于自动绑定受管拉取凭据 `registry/think/gitea`）。未绑定受管制品仓库时，更新组件接口本身不会立即报错，但后续 `orbit_deploy` 在 `tencent-cloud` 拉取私有镜像会失败并报 `unauthorized: reqPackageAccess`。不得擅自改动挂载目录、端点、用户/组或重启策略。
- **环境变量修改须单独授权且完整合并**：版本组件 `env` 与服务 `env` 均为 `[{"key": "...", "value": "..."}]` 对象数组；组件 `env` 仅存 `${KEY}` 占位符，真实值归服务 `env`。未获明确要求时不得修改组件 `env` 或服务 `env`；如用户明确要求新增或调整环境变量，须基于当前完整数组增量合并后再全量提交（`orbit_update_version_component_env` 与 `orbit_update_service_env` 均为全量替换接口），且严禁在版本组件、日志或汇报中输出任何密钥、口令或连接串明文。
- **保持版本草稿态且不删旧版本**：沿用既有惯例，新建版本保持 `unpublished`（不调用 `orbit_publish_version`），不删除历史版本以便随时切回。
- **保持原部署目录与凭据约束**：`orbit_deploy` 必须沿用服务当前已保存的 `deployment_directory`，修改目录不会迁移已有持久化数据；重新部署不会轮换已初始化的数据卷凭据。
- **不擅自拉起本地 worker**：队列无人消费（`waiting_to_run`）时，保留 `<RUN_ID>` 不要取消，先向用户汇报并等待启动或明确授权；获授权临时启动后，必须在任务结束后停止并确认无残留进程。

## 默认资源基线

以下为当前已核实的跨项目资源标识；每次执行前仍须通过只读工具实时查询确认，禁止跳过查询直接硬编码提交：

| 阶段 | 资源 | 已知名称 / 编码 | 已知 ID | 说明 |
| --- | --- | --- | --- | --- |
| 构建侧 | 项目 | `WIN-QRO2M48AF7N`（`orbit.think.preflite.cn`） | `01M3GR8D86949ZC0N8MRZYMFQB` | 远端构建节点，负责镜像构建与推送 |
| 构建侧 | 仓库 | `Conflua`（`conflua`） | `01M92EQHRCNAVMMFWEE2325K4K` | 当前绑定 `https://gitee.com/leoninew/conflua.git`，默认分支 `develop` |
| 构建侧 | 流水线 | `镜像构建流水线 conflua` | `01MB2DQFRQZNTDDFG8VSG9YTX4` | `git clone` → `docker build`（`gate/Dockerfile`），推送镜像至 `think/gitea`；`application_id` 为空，不自动派生部署版本 |
| 共享 | 制品仓库 | `think/gitea`（`gitea.think.preflite.cn`） | `01M8RBF8CGN3XF0JGG8NGX22JX` | 镜像路径 `gitea.think.preflite.cn/devops/conflua:<YYYYMMDD-HHMMSS>`，拉取凭据 `registry/think/gitea` |
| 部署侧 | 项目 | `tencent-cloud`（`lhins-osbhqjwm`） | `01M3GNT49A06PKQHYX6X6CDG8D` | 生产托管环境（外部域名 `preflite.cn`） |
| 部署侧 | 应用 | `Conflua`（`conflua`） | `01M92P1J2NBRF9D3RQYXK2YV58` | 承载生产版本与组件模板 |
| 部署侧 | 服务 | `conflua-default` | `01M92P1J37FH0M4H8R9ZCDDWMP` | 单组件 `conflua`（容器 `conflua-conflua`），部署目录 `/opt/pomelo-orbit/data/deployment/conflua-default` |

## 执行步骤

严格按顺序执行以下 8 步；用户要求“构建并部署”时直通走完步骤 1–8，不再在部署前二次确认；仅当用户明确限定“仅构建 / 不部署”时，执行至步骤 5 预检通过后直接跳至步骤 8 收尾汇报。

### 1. 查询跨项目基线并核对待构建远端提交

1. 调用 `orbit_list_projects()`，按 `name` / `code` 确认构建项目 ID（`<BUILD_PROJECT_ID>`，默认 `WIN-QRO2M48AF7N`）与部署项目 ID（`<DEPLOY_PROJECT_ID>`，默认 `tencent-cloud`）。
2. 调用 `orbit_select_project(project_id=<BUILD_PROJECT_ID>)` 切到构建项目。
3. 调用 `orbit_list_pipelines(kind="application", search="conflua")` 核对 `<PIPELINE_ID>` 与流水线绑定的实时 `repository_url`、目标制品仓库配置（必要时调用 `orbit_list_repositories(search="conflua")` 与 `orbit_list_artifact_registries(search="think")` 复查）。
4. **仅在触发新构建时执行远端核验**（复用已有运行或已推送制品时跳过本小步）：
   - 在本地仓库运行 `git remote -v`，找到与上述 `repository_url` 匹配的 `<REMOTE>`（当前对应 `gitee`）；
   - 对比 `git rev-parse <BRANCH>`（目标分支本地提交；当前签出即为 `<BRANCH>` 时等同 `HEAD`）与 `git ls-remote <REMOTE> refs/heads/<BRANCH>` 返回的远端提交 SHA；
   - 若远端落后于本地或缺少预期提交，立即停止并告知用户先推送，不触发会打包旧代码的构建。

### 2. 在 `WIN-QRO2M48AF7N` 触发或复用构建

根据用户意图选择路径（仍处于 `<BUILD_PROJECT_ID>` 作用域）：

- **路径 A：触发新构建（默认）**
  1. 调用 `orbit_trigger_pipeline(pipeline_id=<PIPELINE_ID>, repository_ref=<BRANCH>)`（使用默认分支时可省略 `repository_ref`），记录返回的 `<RUN_ID>`（`run.id`）。
  2. 执行下方「等待构建终态」，达 `ran_to_completion` 后进入步骤 3。
- **路径 B：复用在跑或已完成的构建运行**
  1. 若用户提供了 `<RUN_ID>`，调用 `orbit_get_pipeline_run(run_id=<RUN_ID>)`；否则调用 `orbit_list_pipeline_runs(pipeline_id=<PIPELINE_ID>, page=1, per_page=5)` 确认目标 `<RUN_ID>` 与分支。
  2. 若尚未到达终态，执行下方「等待构建终态」；已为 `ran_to_completion` 则直接进入步骤 3。
- **路径 C：复用用户指定的已推送镜像制品（未提供 `run_id`）**
  1. 调用 `orbit_list_artifacts(pipeline_id=<PIPELINE_ID>, storage_type="registry", search=<IMAGE_OR_TAG>)` 定位目标制品（查不到则停止并汇报）。
  2. 记录其 `pipeline_run_id` 作为 `<RUN_ID>`，统一进入步骤 3 核对完整制品与提交字段。

**等待构建终态**：首次可调用 `orbit_wait_pipeline_run(run_id=<RUN_ID>, timeout_seconds=60)`（允许 `1..1800`；进入 `running` 后后续等待可设 `timeout_seconds=300`），按返回状态处理：

- **`ran_to_completion`**：进入步骤 3。
- **停留在 `waiting_to_run`**：若 60 秒后 `orbit_wait_pipeline_run` 返回 `timed_out: true` 且 `run.status` 仍为 `waiting_to_run`（无任何阶段启动），判定任务队列无人消费；**保留该 `<RUN_ID>` 不要取消**，立即停止并向用户汇报阻塞原因，请用户启动 `pomelo-orbit` 服务端或明确授权临时启动本地独立 `worker`。仅在获得明确授权后，在本地 `pomelo-orbit` 仓库根目录（通常与 `conflua` 同级，如 `../pomelo-orbit`）临时启动 `worker`，就绪后继续调用 `orbit_wait_pipeline_run`：
  ```bash
  # Bash（源码或已构建产物二选一；Windows PowerShell 改为 $env:POMELO_ORBIT_APP__ENV = "development" 后执行）
  POMELO_ORBIT_APP__ENV=development go run ./cmd/server worker
  POMELO_ORBIT_APP__ENV=development ./bin/air-api/pomelo-orbit worker
  ```
- **`timed_out: true` 且正在运行（`running`）**：继续调用 `orbit_wait_pipeline_run(run_id=<RUN_ID>, timeout_seconds=300)`，或用 `orbit_get_pipeline_run(run_id=<RUN_ID>)` 查看 `run.stages[]` 进度。
- **失败或取消（`faulted` / `canceled`）**：查看 `run.error_message` 并从 `run.stages[]` 找出失败的 `<STAGE_RUN_ID>`，调用 `orbit_pipeline_stage_log(run_id=<RUN_ID>, stage_run_id=<STAGE_RUN_ID>, offset=0)` 分页读取日志定位原因并停止汇报；仅在用户确认需要时调用 `orbit_retry_pipeline_run(run_id=<RUN_ID>)` 或 `orbit_cancel_pipeline_run(run_id=<RUN_ID>)`。

### 3. 核对 `think/gitea` 镜像制品与提交一致性

1. 调用 `orbit_list_pipeline_run_artifacts(run_id=<RUN_ID>)`，从 `artifacts[]` 找到目标镜像制品并校验全部条件：
   - `storage_type == "registry"`（确认已推送到远端制品仓库而非仅本地镜像）；
   - `artifact_registry_id` 与 `artifact_registry_name` 对应 `think/gitea`（`gitea.think.preflite.cn`）；
   - `image_ref` 非空（形如 `gitea.think.preflite.cn/devops/conflua:<YYYYMMDD-HHMMSS>`）；
   - `source_commit_sha`（或同运行 `outputs[]` 中 `name == "source_commit"` 的 `value`）与预期提交 SHA 一致（路径 A 对照步骤 1.4 的远端 SHA；路径 B/C 对照用户指定的目标提交或分支预期）。
2. 记录以下字段供后续步骤使用：
   - `<IMAGE_REF>`：`artifacts[].image_ref`
   - `<ARTIFACT_ID>`：`artifacts[].id`
   - `<ARTIFACT_REGISTRY_ID>`：`artifacts[].artifact_registry_id`
   - `<REMOTE_DIGEST>`：`artifacts[].remote_digest`
   - `<SOURCE_COMMIT>`：`artifacts[].source_commit_sha`
   - `<NEW_LABEL>`：优先取 `artifacts[].generated_version_label`；为空时按 `build-<artifacts[].tag>` 拼装（如 `build-20261230-032857`）。
3. 若缺少 `storage_type == "registry"` 制品、制品仓库不匹配、`image_ref` 为空或提交 SHA 不一致，立即停止并汇报差异，不得切到部署项目建版。

### 4. 切到 `tencent-cloud` 并在 `Conflua` 应用下新建版本

1. 调用 `orbit_select_project(project_id=<DEPLOY_PROJECT_ID>)` 切到目标部署项目（默认 `tencent-cloud`）。
2. 调用 `orbit_get_project_environment()`，核对 `environment_ready` 与 `environment.target_revision`（部署时必填；若 `environment_ready == false`，停止并汇报 `environment.active_access_id` 与 `environment.accesses[]` 中的 `name` / `last_probe_status` / `last_probe_diagnostic`）。
3. 调用 `orbit_list_services(search="conflua")` 定位目标服务 `<SERVICE_ID>`（默认 `conflua-default`），再调用 `orbit_get_service(service_id=<SERVICE_ID>)`，记录变更前基线：
   - `<APP_ID>`：`service.application_id`
   - `<OLD_VERSION_ID>`：`service.version_id`
   - `<OLD_VERSION_LABEL>`：`service.version_label`
   - `<OLD_PENDING_DEPLOY>`：`service.pending_deploy`
   - `<DEPLOYMENT_DIRECTORY>`：`service.deployment_directory`
   - 变更前完整 `service.env`（`[{"key", "value"}]` 数组，仅用于变更合并与必要回退，禁止在日志或回复中暴露敏感值）
   - **确认真实线上运行版本 `<LIVE_VERSION_ID>`**：
     - 若 `<OLD_PENDING_DEPLOY> == false`，直接令 `<LIVE_VERSION_ID> = <OLD_VERSION_ID>`、`<BASE_VERSION_ID> = <OLD_VERSION_ID>`。
     - 若 `<OLD_PENDING_DEPLOY> == true`（服务已有前序未部署配置，当前 `service.version_id` 未必是线上正在运行的版本），先调用 `orbit_list_deployments(application_id=<APP_ID>, status="ran_to_completion", page=1, per_page=5)` 找到最近一次针对 `<SERVICE_ID>` 的 `operation_type == "deploy"` 记录并记下其 `version_id` 作为 `<LIVE_VERSION_ID>`，再暂停向用户说明现状，确认三选一：① 不修改服务配置，跳至步骤 8 完成收尾清理并汇报构建结果；② 继续以当前 `<OLD_VERSION_ID>` 作为 `<BASE_VERSION_ID>` Fork 并更新服务；③ 由用户指定其他已确认版本（如 `<LIVE_VERSION_ID>`）作为 `<BASE_VERSION_ID>`。
4. 调用 `orbit_get_version(version_id=<BASE_VERSION_ID>)` 核对基准版本组件配置，并调用 `orbit_list_versions(application_id=<APP_ID>)`（返回该应用全部版本）检查 `<NEW_LABEL>` 是否已存在：
   - **不存在（常规路径）**：调用 `orbit_fork_version(version_id=<BASE_VERSION_ID>, label=<NEW_LABEL>)` 基于基准版本派生新版本，记下 `<NEW_VERSION_ID>`。
   - **已存在**：先对已有版本调用 `orbit_get_version` 核对状态与组件配置：
     - 若已有版本的 `image`、`artifact.artifact_id`、`artifact_registry_id` 已与本次制品一致、其余组件配置与基准一致且本次无 `env` 变更（无论 `published` 或 `unpublished`），暂停请用户确认是否复用；确认复用后记为 `<NEW_VERSION_ID>` 并跳至步骤 5.3；
     - 其余情况（组件镜像、制品/仓库绑定或非镜像字段存在差异，或本次需改 `env` 且原版本不可直接复用，包括 `published` 只读态），按 `<NEW_LABEL>-r2`（若仍冲突则顺延 `-r3` 等）基于 `<BASE_VERSION_ID>` 调用 `orbit_fork_version` 创建新版本，不污染已有版本。
5. 调用 `orbit_get_version(version_id=<NEW_VERSION_ID>)`，找到新版本中 `name == "conflua"` 的组件，记录：
   - `<NEW_COMPONENT_ID>`：`components[].id`
   - 原组件 `name`、`pull_policy`、`restart_policy`、`command`、`entrypoint` 与完整 `env` 数组。

### 5. 更新组件镜像与制品绑定、配置服务并预检

1. **写入新镜像地址并绑定制品仓库**：调用 `orbit_update_version_component_basic`：
   - `version_id`: `<NEW_VERSION_ID>`
   - `component_id`: `<NEW_COMPONENT_ID>`
   - `name`: 沿用原组件 `name`（`conflua`）
   - `image`: 步骤 3 核验过的 `<IMAGE_REF>`
   - `artifact_id`: 步骤 3 记录的 `<ARTIFACT_ID>`
   - `artifact_registry_id`: 步骤 3 记录的 `<ARTIFACT_REGISTRY_ID>`（`think/gitea`）
   - `pull_policy`: 沿用原组件 `pull_policy`
   - `restart_policy`: 沿用原组件 `restart_policy`
   - `command` / `entrypoint`: 仅在原组件非空时原样透传
2. **可选环境变量调整（仅在用户明确要求时）**：
   - 如需新增组件尚未声明的环境变量键，基于步骤 4.5 读出的完整 `components[].env` 数组追加 `{"key": "<KEY>", "value": "${<KEY>}"}`，调用 `orbit_update_version_component_env(version_id=<NEW_VERSION_ID>, component_id=<NEW_COMPONENT_ID>, env=...)`。
   - 再基于步骤 4.3 读出的完整 `service.env` 数组合并新增或修改项 `{"key": "<KEY>", "value": "<VALUE>"}`，调用 `orbit_update_service_env(service_id=<SERVICE_ID>, env=...)`（全量替换语义，必须保留所有既有键值对）。
3. **切换服务版本配置**：调用 `orbit_update_service_basic(service_id=<SERVICE_ID>, version_id=<NEW_VERSION_ID>)`。
4. **配置复核与渲染预检（必做）**：
   - 调用 `orbit_get_service(service_id=<SERVICE_ID>)`，确认 `service.version_id == <NEW_VERSION_ID>`、`service.version_label == <NEW_LABEL>`；当 `<NEW_VERSION_ID> != <LIVE_VERSION_ID>`（或本次修改了 `service.env`）时，确认 `service.pending_deploy == true`（若步骤 4.4 经用户确认复用的恰好是当前已在线运行的 `<LIVE_VERSION_ID>` 且未改 `env`，则 `pending_deploy` 保持 `false`）。
   - 调用 `orbit_preview_service(service_id=<SERVICE_ID>)`，确认渲染结果中组件 `image` 已更新为 `<IMAGE_REF>`，且无报错或未解析的 `${KEY}` 占位符。
   - 若渲染预检失败或发现未解析占位符，立即按文末「场景 A：未部署前配置回退」将服务切回 `<OLD_VERSION_ID>`（及原 `service.env`），再向用户汇报失败原因，不得把异常配置留在服务上。
5. **是否进入部署**：用户要求构建并部署（或未限定“仅构建 / 不部署”）时，预检通过后直接进入步骤 6，无需再次确认；仅当用户明确要求“仅构建 / 不部署”时，跳至步骤 8 汇报并注明尚未部署。

### 6. 部署服务

1. 如步骤 4 之后环境可能发生变化，重新调用 `orbit_get_project_environment()` 确认最新的 `environment.target_revision`。
2. 调用 `orbit_deploy`：
   - `service_id`: 步骤 4.3 确认的 `<SERVICE_ID>`
   - `deployment_directory`: 步骤 4.3 确认的 `<DEPLOYMENT_DIRECTORY>`（保持原值）
   - `environment_target_revision`: 最新的 `environment.target_revision`
   - `version_id`: `<NEW_VERSION_ID>`
   - 从返回结果记录 `<DEPLOYMENT_ID>`（`deployment.id`）。
3. 调用 `orbit_wait_deployment(deployment_id=<DEPLOYMENT_ID>, timeout_seconds=300)`，检查返回的 `status`、`timed_out` 与 `deployment`（含 `deployment.duration_ms` 耗时）：
   - **`ran_to_completion`**：进入步骤 7。
   - **`timed_out: true` 且仍未达终态**：继续调用 `orbit_wait_deployment`，或用 `orbit_deployment_status(deployment_id=<DEPLOYMENT_ID>)` 查看进度。
   - **失败或取消**：调用 `orbit_deployment_logs(deployment_id=<DEPLOYMENT_ID>, offset=0)` 与 `orbit_runtime_compose_logs(service_id=<SERVICE_ID>)` 排查原因（若出现 `unauthorized: reqPackageAccess`，优先核查版本组件是否正确绑定 `artifact_registry_id` 为 `think/gitea`），禁止在原因未明时盲目重复触发部署。

### 7. 运行态核验（必做）

1. 调用 `orbit_verify_deployment(application_id=<APP_ID>, deployment_id=<DEPLOYMENT_ID>)`（服务端执行稳定性观察窗口采样）。
2. 同时确认以下全部验收条件，缺一不可：
   - `conclusion == "consistent"`；
   - `drift_detected == false`；
   - `stability.state == "stable"`（采样窗口内零重启/异常）；
   - 目标容器（`conflua-conflua`）已切换到 `<IMAGE_REF>`（必要时调用 `orbit_runtime_compose_ps(service_id=<SERVICE_ID>)` 核对 `containers[].id` 与 `containers[].image`）；
   - 调用 `orbit_get_service(service_id=<SERVICE_ID>)` 确认 `service.pending_deploy == false`。
3. 若核验返回非 `consistent` 或检测到漂移，调用 `orbit_verify_deployment(..., detail=true)` 与 `orbit_runtime_compose_logs(service_id=<SERVICE_ID>)` 排查并如实汇报失败，不得宣称部署完成；涉及线上容器变更时，先向用户汇报异常证据并征得确认后，再按文末「场景 B：已部署后运行态回滚」回退至 `<LIVE_VERSION_ID>`。

### 8. 收尾清理与汇报

1. **清理临时进程**：若步骤 2 曾按用户明确授权临时启动本地独立 `worker`，立即停止该进程并在本机确认无残留 `pomelo-orbit` 进程（Linux/macOS 运行 `pgrep -af pomelo-orbit`；Windows PowerShell 检查 `Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'pomelo-orbit|cmd/server\s+worker' }`）。
2. **结构化汇报**（严禁包含任何 ApiKey、Secret、Password 或连接串明文），至少列明：
   - **构建侧结果**：项目名与 ID（`WIN-QRO2M48AF7N`）、流水线名与 ID、`<RUN_ID>`、终态、分支名、`<SOURCE_COMMIT>`、制品仓库（`think/gitea`）、`<ARTIFACT_ID>`、`<IMAGE_REF>`、`<REMOTE_DIGEST>`；
   - **部署侧配置结果**：项目名与 ID（`tencent-cloud`）、应用名与 ID、基准版本（`<BASE_VERSION_ID>`）与原服务版本（`<OLD_VERSION_LABEL>` / `<OLD_VERSION_ID>`）、新建/目标版本（`<NEW_LABEL>` / `<NEW_VERSION_ID>`）、目标服务名与 ID（`conflua-default`）、渲染预检结果以及是否修改了环境变量（仅列键名或非敏感开关值）；
   - **部署与核验结果**：`<DEPLOYMENT_ID>`、终态与耗时（`deployment.duration_ms`）、`orbit_verify_deployment` 结论（`consistent`、`drift_detected`、`stability.state`）、运行容器 ID/镜像及 `service.pending_deploy == false`；若用户明确限定仅构建/不部署，注明当前仅完成版本与服务配置、尚未执行线上部署。

## 回滚方式

按是否已执行 `orbit_deploy` 选择对应回退路径：

### 场景 A：未部署前配置回退

若步骤 5 完成后发现镜像、版本或环境变量配置有误，且尚未执行 `orbit_deploy`：

1. 调用 `orbit_select_project(project_id=<DEPLOY_PROJECT_ID>)` 确认处于 `tencent-cloud`。
2. 调用 `orbit_update_service_basic(service_id=<SERVICE_ID>, version_id=<OLD_VERSION_ID>)` 将服务配置切回步骤 4.3 记录的原服务版本 ID（新建的 `<NEW_VERSION_ID>` 保留在草稿态，无需删除）。
3. 若步骤 5 曾修改过 `service.env`，使用步骤 4.3 变更前记录的完整 `service.env` 数组调用 `orbit_update_service_env` 还原。
4. 调用 `orbit_get_service(service_id=<SERVICE_ID>)` 与 `orbit_preview_service(service_id=<SERVICE_ID>)` 复核：`service.version_id == <OLD_VERSION_ID>`、`service.pending_deploy` 恢复至变更前记录的 `<OLD_PENDING_DEPLOY>`、改动过的 `service.env` 键集合已还原（不输出明文），且渲染预览无异常。

### 场景 B：已部署后运行态回滚

若新版本部署后核验失败或运行异常且经用户确认需回退至变更前的线上运行版本（`<LIVE_VERSION_ID>`）：

1. 调用 `orbit_select_project(project_id=<DEPLOY_PROJECT_ID>)` 确认处于 `tencent-cloud`，重新调用 `orbit_get_project_environment()` 读取最新 `environment.target_revision`。
2. 若步骤 5 曾修改过 `service.env`，先使用步骤 4.3 记录的原完整 `service.env` 数组调用 `orbit_update_service_env` 还原（必要时可用 `orbit_preview_service` 复核无未解析占位符）。
3. 调用 `orbit_deploy`（传入 `version_id` 会同步将服务配置切回该版本并执行部署），将 `version_id` 设为步骤 4.3 记录的变更前真实运行版本 `<LIVE_VERSION_ID>`（常规下即 `<OLD_VERSION_ID>`；若变更前已有 `pending_deploy == true`，则以 `<LIVE_VERSION_ID>` 为准，避免误把前序未上线草稿推到线上），沿用相同的 `service_id`、`<DEPLOYMENT_DIRECTORY>` 与刚读取的最新 `environment_target_revision`。
4. 调用 `orbit_wait_deployment` 等待到达 `ran_to_completion`，并再次执行步骤 7 的 `orbit_verify_deployment` 与 `orbit_get_service` 确认回滚后的容器镜像、`pending_deploy == false` 及稳定性。
5. 回滚仅切换容器配置与镜像版本，不会回退已执行的数据库 schema 迁移或持久化数据变更；若新版本包含不可逆数据变更，先与用户确认数据回退策略。
