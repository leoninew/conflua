# Conflua 后端结构与边界
最后修改时间: 2026-11-25 14:58:45

依据 [Python + FastAPI 架构指南修订 2](../../../best-practices/docs/guides/python-backend-service-architecture.md)。本轮职责调整见[总计划](../plan/20261111-backend-responsibility-alignment.md)及[契约调查](../task/20261111-backend-responsibility-alignment/T01-responsibility-contracts.md)；这是本项目实际结构说明，不复制通用标准。

## 目录与业务归属

```text
src/conflua/
  domain/rooms/
    models/                      # 领域实体、值对象、状态与类型；按房间、消息、投递等分文件
    resources.py / channels.py   # 初始化、资源与频道生命周期规则
    members.py / rules.py        # 成员/会话规则、显式成员路由与发布重放规则
    delivery.py                  # 提交结果、投递准入与失败转换
    errors.py                    # 领域错误
  application/
    dto/                         # 按业务模块组织请求、结果、投影及端口传递的数据
    errors/                      # 按能力、投递、成员与偏好分模块的应用错误
    rooms/                       # 房间生命周期、资源端口与仓储读取投影
    channels/                    # 频道创建、工作目录选择、归档与删除
    members/                     # 加入、编辑、退出、候选会话与状态观测
    messages/                    # 发布、幂等/引用校验、发布查找与队列管理
    context/                     # 上下文提供用例与纯读取端口
    capabilities/                # 技能、MCP 目录查询与可用性核验
    delivery/                    # 恢复、单次提交、启动和接收核验
    persistence.py               # Repositories 仓储集合契约与跨仓储编排辅助
    transactions.py              # RepositoryScope[T] 与 OperationGuard 作用域契约
  infrastructure/
    persistence/                 # orm/（业务无关引擎/事务/仓储基类）、schema/（业务映射）、repositories/（单表单一职责仓储）、guards.py 与迁移
    codex/                       # models/ 存放 wire 与能力模型；errors.py 存放 RPC 异常；rpc.py 负责通信；catalog/driver 处理业务适配
    dispatch/                    # 锁、轮询、线程池、停止及本能力装配
  interfaces/
    http/                        # 路由、provider、中间件、dto.py（HTTP 运行期与依赖载体）、错误和流式响应
    cli.py                       # Click 输入输出适配
    mcp.py                       # MCP 工具和调用身份适配
    client.py                    # CLI/MCP 共用的 Conflua HTTP 客户端
    transport.py                 # 业务无关 HTTP 传输协议与重定向控制
    dto.py                       # 通用接口结果对象（ApiResult）
    errors.py                    # 客户端及接口异常
  bootstrap/
    settings.py                  # 配置模型与字段校验
    config.py                    # 配置加载与缓存
    logging.py / reload.py       # 日志与开发重载
    dependencies.py / http.py     # 具体实现接线与 HTTP 组合根
  server.py / cli.py / migrate.py # 公开模块启动入口
```

聊天室、成员、频道和消息仍属于紧密协作的单一业务范围；能力目录不意味着独立部署或按表拆模块。`domain` 不导入 application、协议或存储；`application` 不导入具体基础设施、FastAPI 或启动配置；`interfaces` 不导入 infrastructure、bootstrap 或 SQLAlchemy；`infrastructure` 不反向导入 interfaces 或 bootstrap。具体实现由 bootstrap 通过各能力的 `dependencies.py` 工厂接线。Pydantic 业务值保持现有 camelCase 编码，不为各层复制同义 DTO。`Delivery` 保留业务身份与已核验的回执事实，原始 RPC input/response 不进入业务值。

## 数据结构与流程分离

- `domain/rooms/models/` 管理领域实体、值对象及其不变量校验；`RoomState`、`SubmissionFailure`、`InlineImage`、`InlineSkill` 与关联领域类型一起存放。包内按房间、消息、能力引用、行内引用和投递分文件，外部通过模型包导入；状态转换、路由和生命周期流程留在规则模块。
- `application/dto/` 按业务模块集中管理请求、结果、读投影以及端口参数/回执；上下文请求和结果位于 `context.py`，投递请求/回执位于 `delivery.py`，图片存储结果 `StoredImage` 位于 `images.py`，消息查询（含 `QueueClearQuery`）与发送结构位于 `messages.py`，会话快照位于 `members.py`。Service 组织用例，ports/sessions 仅定义协议，会话身份与消息内容校验规则归入 `domain/rooms/rules.py`；应用错误统一按模块放在 `application/errors/`，且所有错误类以 `Error` 结尾。
- Codex 协议模型与能力绑定拆分为 `infrastructure/codex/models/`（`wire.py` 存放业务无关的 JSON-RPC 协议 schema，`capabilities.py` 存放 `SkillBinding`/`SkillDiscovery`）；纯进程启动与 JSON-RPC 通信留在 `infrastructure/codex/rpc.py` 与 `infrastructure/codex/errors.py`，业务适配留在 `catalog.py`/`session_models.py`/`driver.py`。现有 `infrastructure/persistence/schema/models.py` 已独立管理业务 ORM 映射，继续保留。
- 业务无关的通用接口数据结构与传输协议分别位于 `interfaces/dto.py`（`ApiResult`）、`interfaces/transport.py` 与 `interfaces/errors.py`（`ConfluaClientError`）；HTTP 层的 `AppInfo`、`HttpLogging` 与类型化 `HttpDependencies` 位于 `interfaces/http/dto.py`，客户端及路由只负责协议操作。配置模型集中在 `bootstrap/settings.py`，加载入口仍是 `bootstrap/config.py` 的 `load_settings`，HTTP 层不反向读取完整启动配置。
- 仅在相关数据类型达到需要分组的规模时建立包；少量类型使用独立模块。新增数据类放入所属层的数据模块，避免与 Service、规则函数、驱动或配置加载流程混放。

## 责任与抽象

| 对象 | 本项目责任与保留理由 |
| --- | --- |
| 领域规则 | `resources` 初始化固定用户；`channels` 管频道编辑/归档/删除约束；`members` 决定成员限制、退出、重命名、绑定及观测窗口；`rules` 管目录唯一性、可见性、显式成员路由与发布重放；`delivery` 管投递调度资格与提交结果转换 |
| Service | 组织完整业务动作、读取所需事实、调用规则并安排一致性边界；不访问 Session，不提交事务 |
| Repository | 单一职责读写各自表/聚合（`rooms`、`channels`、`members`、`messages`、`deliveries`、`events`、`context`），不再保留跨表 `_room_reads.py`/`_message_reads.py`；仅负责持久化，不含业务状态判断 |
| Query/Reader | 位于 application，通过 RepositoryScope 组合单职责仓储并形成无副作用的快照、分页、统计和成员 catalog；可由接口直接调用，不接触 Session、ORM 或 SQL |
| Scope/Guard | `SQLAlchemyScope` 直接作为统一仓储作用域工厂；`FileOperationGuard` 实现 `OperationGuard` 负责房间与会话级锁；已移除多余的 `persistence/stores/` 包装层 |
| driver/runner | driver 处理 RPC、技能 input 绑定、原始身份校验和协议转换；runner 管锁、调度、线程池与退出，通过 `DeliveryCoordinator` 调用 `DeliveryService` |

持久化不再在仓储中混放业务规则或保留 `stores/` 工厂包装层；`persistence/dependencies.py` 直接以 `SQLAlchemyScope` 装配 `SQLAlchemyRepositories` 与 `FileOperationGuard` 返回给应用层端口。

## 代表调用链

- 创建房间：`RoomService.create_room` → 领域 `new_room_state` 生成固定用户 → `RoomStore.write` 中显式保存房间、频道、成员及事件；RoomService 只负责房间生命周期。
- 成员绑定：`MemberService.add` → 短读与领域约束 → 退出作用域后 `SessionDriver.inspect` → 短写重查、绑定并生成 metadata。编辑/退出也在 MemberService；观测窗口由领域提供 cutoff，仓储以包含等号的时间条件写入。会话底层状态在 Codex adapter 转为中立快照。
- 发布：HTTP room/member route → `MessageService.post_message` → `RoomStore.write` → 发布身份/幂等/引用校验 → 领域 `build_message` 路由 → 原子插入消息、投递及事件。`SQLAlchemyRoomData` 组合两个仓储，借用同一 Session；应用只见业务值。
- 清队列：`MessageService.clear_queue_with_codex` → 独立短写保存删除标记并取得远端目标 → 提交并释放 → `QueueDriver.delete`。远端结果只影响返回统计，不回退本地删除或复活队列。
- 提供上下文：HTTP member route → `ContextService.provide` → 一个 `RepositoryScope.write`：校验成员 → 按发布者或实际接收成员筛选 SQL 可见消息并 limit+1 → 保存 query/messages 明细 → 返回结果。时间、query ID、空结果处理和游标归应用；仓储保留 SQL 与查询记录写入，不提供整用例。
- 投递：DeliveryRunner 持有单库锁 → `DeliveryService.recover` 标记中断提交 → `SQLAlchemyDeliveryStore` 短事务原子领取并提交 → `DeliveryService.submit` 调用 QueueDriver → 领域提交结果 → 短事务条件保存 → 受保护首项启动。`observe` 核验原输入，不因未知结果或启动失败重新入队。
- 简单读取：HTTP → RoomQueries 或 ContextQueries 端口 → application 的 RoomReader 或 ContextReader → RepositoryScope.read → Repository 查询及批量投影。桌面退出通知目标通过 DesktopExitNotificationReader 读取 RoomRepository。WebSocket 使用独立仓储作用域，每次补取后释放再等待。
- CLI/MCP：各自入口 → `ConfluaClient` → HTTP 服务。身份来自已有会话上下文，错误与结果由各自协议适配，仍使用同一份持久事实。

## 装配与资源作用域

| 作用域 | 所有者与资源 |
| --- | --- |
| 进程 | bootstrap 创建 Database、Engine/sessionmaker、驱动及 runner；先停止 presence，再停止 delivery 并释放锁，最后 dispose 自建 Engine；装配/启动失败也清理自建资源 |
| HTTP 请求 | 中间件创建惰性 SQLAlchemyTransaction，首次写入后各仓储及 RoomQueries 共享同一 Session；响应开始前统一提交，错误、异常或取消回滚，提交失败不发送成功响应 |
| RPC 用例 | 成员 inspect/list、clear_room 和 clear_codex 使用不绑定请求写会话的 store；短读/短写退出并释放 Session 后再调用外部协议，清队列先提交本地删除标记；`ChannelService.create` 在房间级锁下先短读校验再准备可选 worktree，外部 Git 命令不占用数据库写事务 |
| 后台动作 | 每次存储操作取得独立短事务，外部 RPC 在事务之外；不同并发动作不共享 Session |
| WebSocket | event provider 取得独立 RoomStore 的 RoomReader，每次补取单独短读；send/receive/等待期间不保留 Session |
| 单次 Codex 请求 | adapter 关闭本次 proxy、桥接线程和连接，不关闭共享 daemon |

持久化、Codex 和 dispatch 各自的 `dependencies.py` 为本能力提供普通工厂；`persistence/dependencies.py` 统一创建 `RoomStore`、`ChannelStore`、`ContextData` 作用域和 `DeliveryRepository`，并返回应用端口。HTTP 的 `dependencies.py` 保留 FastAPI Depends 声明、端口提取及应用服务构造，不直接导入或创建具体持久化实现。`bootstrap/dependencies.py` 仅调用 `persistence/dependencies.py` 工厂并注入 HttpDependencies，不直接导入具体仓储或 Store 实现，其中请求 `RoomStore`、`ChannelStore` 与上下文作用域绑定中间件创建的同一事务，独立 `RoomStore` 每次操作自行取得短事务。`app.state` 仅向 HTTP provider 暴露类型化依赖，Database 和 runner 留给启动与关闭流程；应用不读取 `app.state`。测试装配可用 `create_app(database=...)` 借入 Database，由调用方关闭；派生 store、Reader 和 Repository 不关闭借入的 Engine，不自行结束请求事务。

持久化层按房间资源、消息、投递、上下文划分 Repository。`RepositoryScope[T]` 只定义 read/write；`SQLAlchemyScope` 用工厂绑定 Session，借入 Session 时不提交/关闭，以 Database 创建独立作用域时由 Database 收尾，绑定请求事务时由中间件统一收尾。同一请求或用例可组合多个仓储，不新增模块专用 UoW，应用不接触 Session 或 commit。Session 串行使用，允许同步 worker 间顺序收尾，不使用线程局部 scoped_session 或跨请求可变会话。

业务数据的 Session 查询和写入统一位于 `infrastructure/persistence/repositories/`；Database 仅保留迁移版本等基础设施校验，Scope 和 Transaction 负责作用域与事务生命周期。仓储在数据写入成功后显式追加事件，并与数据变更同事务。仓储只 flush，事务所有者 commit/rollback。投影在会话内转换为业务值/视图，消息关系按批次装配，不依赖响应时懒加载；历史投递与当前队列分别筛选，不设全局软删除过滤。

上下文可见性独立于管理端消息 scope：自己发布或消息实际接收成员可见；human 接收人列表不扩大其他成员的权限。SQL 在分页前过滤，lookahead 不记账；空结果不记录。上下文查询及其返回消息明细在同一写事务内记录，任何记录、结果或提交失败一起回滚。

投递合法主链为 pending → submitting → queued/rejected/unknown，中断 submitting → unknown，实际匹配输入使 queued/unknown → received。领域表达结果，仓储继续核对旧状态、原身份、deleted_at 和单次启动标记，迟到结果不覆盖已保存回执或清空事实。`history_cursors` 由进程级 DeliveryService 拥有；runner 的 observations 防止同 session 并发观测，不改变历史遍历策略或持久化游标。关闭等待所有活动任务结束后才释放锁/Engine。

## SQLAlchemy 与 SQLite 边界

正式运行时仅保留 SQLAlchemy 实现。`Database` 规范化现有 `database.path`，创建 Engine 和禁用 autobegin/autoflush 的 sessionmaker；读写事务都由 SQLAlchemy Session 的上下文边界管理，不在应用层手写 SQLite `BEGIN`。后台锁仍使用同一规范化数据库路径加 `.dispatch.lock`，调度频率与并发设置保持原值。

ORM 映射持久化业务表，消息能力引用直接保存在 `messages.capabilities` JSON 列。SQL-first Alembic 是 schema 来源；启动时由迁移链初始化空库或升级受支持的 revision，不能识别的非空库报错，不用 `create_all` 或 `stamp` 修复。频道复合键约束资源关系；`RoomStore.for_channel(channel_id)` 将显式频道作用域绑定到仓储，默认频道同样使用频道接口。sessions 元数据及消息 seq 保持房间级，查询和投递使用频道的 working_path。

`ChannelService` 通过请求级依赖绑定现有 `RequestTransactionMiddleware`，复用 `SQLAlchemyScope`；频道创建在同一请求事务内保存频道、固定用户及事件，异常由切面统一回滚。新建聊天室的默认频道使用同一初始化路径，不复制话题或模板。频道业务属性为名称和描述，不维护创建中或待核验状态。可选 worktree 在创建时从当前 HEAD 建立并核对，错误直接返回；数据库回滚不删除 Git 目录或分支。创建、归档、输入及 activation 共用房间级文件锁。创建响应未知时按同 ID 查询，不重复创建。服务启动和 `python -m conflua.migrate` 都执行 Alembic 迁移链，当前链会物理删除已退役的六张旧表。ISO 文本类型保留时区与精度，回执类型仅保存额外 metadata，标识由独立列重建并校验。

运行时 CRUD 和动态筛选使用 SQLAlchemy 表达式。持久化明确区分业务无关层与业务层：业务无关的 `persistence/orm/` 按方言与引擎（`dialect.py`）、通用列类型与声明基类（`types.py`/`base.py`）、事务与会话分发（`transaction.py`/`database.py`/`scope.py`）以及纯会话仓储基类（`repository.py` 中的 `SQLAlchemyRepository`）组织，不导入任何领域/业务模块；业务相关的 `persistence/schema/`（领域列类型、11 张业务表及映射）、`persistence/repositories/`（含 `ChannelScopedRepository` 与各业务仓储）与 `persistence/stores/`（端口实现与文件锁守卫）建立在 `orm/` 之上。`persistence/orm/dialect.py` 配置连接的外键检查、WAL 日志模式（`synchronous = NORMAL`）、30 秒忙等待上限（`PRAGMA busy_timeout = 30000`）及显式 `BEGIN`/`BEGIN IMMEDIATE` 事务模式（读用 `DEFERRED`，写用 `IMMEDIATE`）。迁移仍由 Alembic 单独管理。

## 测试与运行入口

- `uv run pytest`：默认只收集 `tests/unit`，按领域、应用、基础设施、配置与接口分类，不建 SQLite、不启动 HTTP 服务或协议子进程。
- `uv run --locked mypy src tests`、`uv run --locked mypy migrations`：检查源码、单测和迁移脚本类型。
- `uv run --locked pytest -m integration tests/integration`：显式运行后端集成测试，使用 ORM 元数据创建 SQLite，默认用内存库；跨连接事务隔离用例用临时文件库。不运行 Alembic 或数据迁移。
- `make test`：后端与前端单元测试；`make check`：既有类型、lint 和格式入口，可用 `fix=1` 自动修复。
- `python -m conflua.server`、`python -m conflua.cli`、`python -m conflua.migrate` 及 `conflua` script 保持原调用方式。旧内部 Python 模块路径随职责迁移，仓库内消费者已更新。

单测 fixture 按需放在对应目录的 `conftest.py`，仓储和驱动使用端口 Mock 或局部替身。基础设施单测按 `persistence/`、`codex/`、`dispatch/` 组织，Codex 协议 fixture 只在对应目录生效。已移除依赖旧 `tests/support` 的集成测试及协议子进程脚手架，不恢复共享模拟仓储。

测试按责任选择最小范围：

- 领域测试直接验证显式成员路由、去重、发布重放和固定用户等规则；应用测试使用仓储、驱动及协作服务 Mock 验证编排、保存的事实及 RPC 前退出作用域，不重复验证领域规则，不通过内存仓储模拟事务回滚。
- 基础设施测试验证 DTO/ORM 转换、序列化、事务提交/回滚编排和 RPC 输入输出，数据库会话及 RPC 均使用替身。
- 接口测试验证参数、请求编码、错误契约、MCP 工具目录及事务中间件，不启动真实 HTTP 服务或连接数据库。
- 前端单测在 Node 环境验证 Store、composable 的状态与数据转换、API 请求编码和错误契约，外部 API 和浏览器存储使用替身；不挂载 Vue 组件、不操作 DOM。

只为当前业务契约保留测试。已移除的参数、入口或场景不再验证其不存在，也不迁为单测。能用局部替身单独验证的规则、编排和 HTTP 响应放在对应单元测试；现有定向集成测试只保留替身无法验证的 SQLite 查询、跨连接事务可见性和真实持久化往返，不重复枚举单元层的参数组合。按当前约束，不新增集成、端到端、UI 或性能测试。

协议端口增加类型化回执属于 Python 内部契约，HTTP、CLI 和 MCP 仍返回原有字段。暂无生成协议代码，不创建空 `gen` 层。
