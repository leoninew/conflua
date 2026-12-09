# Conflua 三端系统设计：PC GUI / PC Web / H5 / Android

最后修改时间：2026-12-08
状态：Accepted（用户已于频道 `#24` 拍板确认：**拍板点 1 选方案 B**、**拍板点 2 选一期直贴**；设计方案正式冻结）

## 1. 背景、范围与约束

Conflua 以一套 `Vue 3 + Reka UI (2.11.0) + Tailwind CSS v4 (4.3.3)` 前端代码承载多种客户端形态：

| 形态 | 运行载体 | 角色定位 | 独有能力 / 边界 |
| --- | --- | --- | --- |
| **PC 端（GUI）** | `pywebview` 桌面壳 + 本地 FastAPI | **主控端 + 被控端** | 本机原生目录/文件选择、退出活跃会话确认（`DesktopExitDialog`）、被控端远程接入管理（LAN/Gate/审批/已授权设备）、本地代理跨主机切换（`/local/remote-proxy`） |
| **PC Web（本地）** | 桌面浏览器直连本机 `webapi` | **主控端 + 被控端** | 通过 `/local/remote-access` 与 `/local/remote-peers` 获得与 PC GUI 对等的连接与多主机管理（无原生目录浏览、无桌面退出拦截） |
| **PC Web（远程）** | 桌面浏览器经 Gate 或 LAN 访问目标 PC | **纯客户端** | 仅操作已授权目标主机，无被控端接入管理 |
| **H5（含 PWA）** | 手机浏览器 / 独立安装 PWA 经 Gate 或 LAN 访问 | **纯客户端** | 窄屏触控、软键盘视口锁定（`useVisualViewport`）、`safe-area-inset-*` |
| **移动端（Android）** | Capacitor 9 原生壳 + WebView（`mobile/`） | **纯客户端** | 私网明文白名单与出站代理隔离（`GateUrlPolicy` + `WebViewEgress`）、Origin 级多 Profile Cookie 持久化、系统返回栈（`__confluaHandleBack`）、原生主机管理与离线兜底页（`__confluaAndroidShell` V2） |

### 硬约束

1. **核心工作区大骨架与消息样式不变**：频道与成员导航、消息与任务主工作区、详情与投递队列三段结构保持稳定；**聊天消息保持现有左对齐路由卡片形态（保留顶部 `发送者 → 接收者` 路由头、投递状态与 `.is-user` 轻区分，不改为微信式左右窄气泡）**，保障多 Agent 定向协作路由清晰及长 Markdown / 代码块 / 表格阅读体验。本次系统设计聚焦外围导航壳与跨端一致性：
   - **主界面**：项目展示、管理、切换；连接（主机）展示、管理、切换；
   - **设置界面**：信息架构、导航形式、移动端二级页与分节定位、跨端「连接」归属。
2. **技术栈与设计语言一致**：基于 `reka-ui` 与 `Tailwind CSS v4`（复用 `web/src/style.css` 语义 HSL 变量体系），Android 原生切服/离线页 1:1 复用同一套色板、字阶、圆角与间距规范。
3. **术语展示层统一（计划中）**：
   - 产品界面展示层统一将 `Room` 称为 **「项目」**（对齐现有 `MobileRoomPicker` 文案，与内容区「聊天室 / 任务」分层，消除「聊天室」重名）；代码标识符、路由、API 路径与数据库字段保持 `Room / roomId` 与 `workspacePath` 不变，后续实施时同步更新 `docs/design/terminology.md`。
   - 全端连接对象统一称为 **「主机（Host）」**，模式标签统一为 **`本机 / LAN / Gate`**（中英对应 `本机/Local`、`LAN`、`Gate`），淘汰 Android 与 Gate Web 间「服务器 / 实例」的双层割裂称谓。

---

## 2. 跨端设计语言与共享规范（Tailwind CSS v4 + Reka UI）

### 2.1 统一响应式断点（消除现状 `720px` / `640px` 漂移）

| 档位 | 视口宽度 | 适用形态 | 布局形态 |
| --- | --- | --- | --- |
| **桌面宽屏** | `> 1024px` | PC GUI / PC Web | 顶栏左上角极简工作台单按钮项目切换器（方案 B，含 `Cmd/Ctrl+K` 总览弹层与独立 `+`）；三栏工作区；设置页单层左侧分组导航（`208px` sticky） |
| **桌面紧凑 / 平板** | `721px – 1024px` | PC GUI 窄窗 / 平板 Web | 品牌折叠为纯 Logo；复用同一单按钮项目切换器（零溢出）；详情面板转为右侧抽屉 |
| **移动窄屏** | `<= 720px` | H5 / PWA / Android | 单行融合顶栏 + 左侧导航抽屉 + 全宽 Bottom Sheet；设置页二级顶栏 + 吸顶横向分段与分节胶囊 |

### 2.2 语义 Token（基于 `web/src/style.css` Light / Dark 双主题）

- **表面层级**：`--background`（画布底）、`--card`（面板/卡片）、`--popover`（浮层/菜单）、`--muted`（悬停/次级底）、`--selection-background`（当前激活混合底）。
- **文字与边框**：`--foreground`、`--muted-foreground`、`--border`、`--input`。
- **语义状态色**：`--primary`（主操作/当前激活）、`--success`（在线/监听中/已配对）、`--warning`（待审批/重连/部分完成）、`--destructive`（移除/撤销/报错）、`--new-message`（未读活动提示点）。
- **四档字阶**：`title`（`16px / 1.5`）、`body`（`14px / 1.6`）、`caption`（`12px / 1.5`）、`micro`（`10px / 1.4`）。
- **圆角与触控尺寸（克制小圆角原则，用户 `#34`/`#35` 拍板）**：
  - **减少椭圆形药丸边框（`999px` / `rounded-full`）的使用**：除极小状态/未读圆点（`6–8px`）外，所有标签、模型选项、模式徽标（`本机 / LAN / Gate`）、状态徽标及移动端设置分节项**统一采用 `4px–6px` 小圆角矩形**，保持现代克制的工具型视觉气质；
  - 圆角层级：Sheet / Dialog `12px`，菜单 / 卡片 `8px`，按钮 / 输入框 / 列表项 / 分段控件 / 分节切换项 `6px`，模式与模型小标签 `4px`；
  - 触控目标：桌面交互控件 `34–36px`，触控设备（`hover: none` / `pointer: coarse`）与移动端最小 `44×44px`；列表行高移动端 `>= 56px`。
- **安全区与软键盘视口**：
  - `.app-header` 在 `<= 720px` 下改 `height: 55px` 为 `height: auto; min-height: calc(52px + env(safe-area-inset-top))`，并将顶栏底色延展至系统状态栏；
  - 含输入框的底部抽屉（`AppSheet`）最大高度约束为 `calc(var(--app-viewport-height, 100dvh) - env(safe-area-inset-top) - 16px)`，响应 `useVisualViewport` 软键盘高度并留出 `env(safe-area-inset-bottom)`。

### 2.3 Reka UI 共享原语映射

| 交互场景 | PC GUI / PC Web | H5 / Android（WebView） |
| --- | --- | --- |
| 全部项目 / 搜索管理 | `PopoverRoot`（支持 `Cmd/Ctrl+K`） | 共享 `AppSheet.vue`（基于 `DialogRoot + DialogPortal` 底部滑出，接入 `useBackHandler`） |
| 主机切换菜单 | `MenubarRoot` / `DropdownMenuRoot`（侧栏底向上弹出） | 抽屉底触发 → H5 走 `AppSheet` / Android 调 `openHostManager("switch")` |
| 折叠 Rail 主机提示 | `TooltipRoot`（`AppTooltip`） | 不适用 |
| 危险确认（删项目/移主机/退出） | `AppDialog`（`DialogRoot`） | `AppDialog` / Android 原生确认弹层 |
| 设置页分段与表单选项 | 左侧分组列表 + `RadioGroupRoot`（主题/语言） | `TabsRoot`（吸顶一级分段）+ 横向吸顶分节胶囊 + `RadioGroupRoot` |

---

## 3. 统一对象模型与协议约束

### 3.1 项目（Room）

- **单条展示信息**：项目名 + 未读黄点（非当前项有新消息时显示）；在总览弹层与移动端 Bottom Sheet 中补充**工作目录末段路径摘要**（完整路径放 Tooltip / 副行），解决同名或相似项目辨识问题。
- **管理动作**：切换、新建（PC GUI 本机态保留原生目录浏览）、编辑、删除（二次确认，含「同时关闭未绑定其他项目的会话」与部分失败明细）、拖拽与键盘排序（`Alt+←/→`）。

### 3.2 主机连接（HostItem）

三端统一为单层「主机」模型，淘汰「服务器 / 实例」双层拆分：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | `string` | 唯一标识；`local` 固定为本机，LAN 按 `origin` 去重，Gate 按 `(origin, instanceId)` 去重 |
| `label` | `string` | 显示名（本机取后端 `localLabel`；LAN 留空时连上后自动回填主机名；Gate 默认回退 `instanceId`；支持重命名） |
| `mode` | `"local" \| "lan" \| "gate"` | 连接方式，对应等宽模式徽标（`min-width: 46px`） |
| `origin` | `string` | LAN 为 `http://<private-host>:<port>`（或合法 `https://`），Gate 为 `https://<gate-origin>` |
| `instanceId` | `string?` | 仅 `gate` 模式必填（兼容无 `instanceId` 的裸 Gate 通用入口） |
| `status` | `"online" \| "authorized" \| "unpaired" \| "revoked" \| "offline"` | 当前连接与授权状态 |
| `isCurrent` | `boolean` | 是否当前活跃连接 |
| `removable` | `boolean` | 本机及当前激活中的 Android 主机不可直接删除 |
| `labelCustomized` | `boolean` | 标记用户是否手动重命名，避免自动同步主机名覆盖用户命名 |

#### 主机切换菜单 4 列严格对齐规范（三端共享）

- **职责分离原则（用户 `#32` 拍板）**：侧栏底部「主机切换」只负责**纯净切换**（及 `+ 添加主机` / 跳转设置管理），**不放行内删除按钮**；主机的**重命名与移除（二次确认弹窗）统一收口到「设置 → 连接」**中管理，避免高频切换时误触删除。
- **4 列严格垂直对齐**：
  `16px 图标（monitor / monitor-cloud） | 主机名（flex: 1，左对齐，单行省略 + title） | 等宽模式标签（本机/Local / LAN / Gate，固定 min-width: 46px 居中，所有行严格垂直对齐） | 16px 固定勾选槽（当前项显 ✓，非当前项保留 16px 透明占位，绝不挤压标签位置）`

#### 统一地址解析规则（对标 `desktopPeerAddress.ts`）

- **LAN**：接受私网 IPv4（RFC 1918）、私网/链路本地 IPv6（`fc00::/7`、`fe80::/10`）、回环与 `.local` 的明文 `http://`（自动忽略 `/static/` 等安全路径）或合法 `https://` Origin；拒绝公网明文 `http://`、凭据（`user:pass@`）与非法 scheme。
- **Gate**：接受 `https://<gate>/remote/pair?instance=<id>`、`https://<gate>/?instance=<id>`（自动提取 `origin` + `instanceId`），同时兼容仅输入裸 `instanceId`（Gate Web 既有入口）或裸 Gate HTTPS Origin。

---

## 4. PC 端（GUI）与 PC Web 系统设计（T1 + T2）

### 4.1 主界面：顶栏与项目展示 / 管理 / 切换（已拍板 · 方案 B：极简工作台单按钮切换器）

1. **决策与取舍**：
   - 正式采用 **方案 B（彻底去掉横向项目 Tab）**，淘汰「横向 Tab + 溢出收口（方案 A）」。
   - 核心收益：彻底消除 macOS/WebKit 嵌套 flex 截断、隐形操作占位与多项目横向溢出，顶栏极度清爽且可无限扩展项目数量；PC GUI / PC Web / H5 / Android 四端收敛为完全一致的单入口切换心智；通过 `Cmd/Ctrl+K` 快捷键补偿桌面端高频切项目效率。
2. **顶栏布局**：
   `[Brand] / [当前项目名 + 聚合未读数徽标 ▾ (Ctrl+K)] [+ 新建] (+ 远端主机轻徽标，仅连接非本机远端主机时显示)  ···  [主题切换] [应用菜单]`
3. **统一项目总览与管理弹层（`Popover`，快捷键 `Cmd/Ctrl+K`）**：
   - 顶部实时搜索框（支持按项目名或目录路径检索、`ESC` 关闭）；
   - 项目列表展示：项目名 + 工作目录末段路径摘要（完整路径放 Tooltip）、当前项高亮与勾选、其他项目未读黄点、拖拽与键盘排序（`Alt+↑/↓`）、行内悬停/聚焦操作（编辑 / 删除二次确认）；
   - 底部固定「+ 新建项目」；
   - **PC GUI 原生边界**：新建/编辑项目弹窗保留「浏览…」本机目录选择按钮（仅本机目标态可见，切换至远程主机时自动隐藏，防止把本机路径误填给远端 PC）。
4. **中窄窗口自适应**：`721–1024px` 品牌自动折叠为纯 Logo，单按钮项目切换器无需结构切换；`<= 720px` 切至 H5 单行融合顶栏 + `AppSheet` Bottom Sheet。

### 4.2 主界面：连接（主机）展示 / 管理 / 切换

- **常驻侧栏底部 Host Trigger Bar（全模式覆盖，只切换、不删除）**：
  - PC GUI / 本地 Web：显示 `本机` 或当前远程主机名 + 异常状态点（仅未授权/离线显色，正常态低噪音）+ 切换箭头；点击向上弹出**纯净切换菜单**（严格 4 列对齐：`图标 | 主机名 | 等宽标签 | 固定 16px 勾选槽`，顶部 `本机` + 已保存 LAN/Gate 主机 + 底部 `+ 添加主机` / `管理主机 →` 直达设置页连接区，**菜单内不放删除按钮**）；
  - 远程 PC Web（Gate / LAN）：**补齐当前 LAN 访问侧栏底部空白**，无论 Gate 或 LAN 均展示当前主机名与模式标签；Gate 侧 `RemoteInstancePicker` 全面改称「主机」、支持直贴完整 Gate 配对链接；重命名与移除（二次确认）统一收口在设置页「连接」中操作。
- **40px 折叠 Rail 与远端防误触**：
  - 左侧栏折叠至 `40px` Rail 时，底部保留主机图标按钮 + `AppTooltip`（主机名 + 模式标签），点击可直接切主机；
  - 处于非本机远程主机时，顶栏品牌旁透出低调远端上下文徽标（如 `LAN · DESKTOP-5C03` 细胶囊），点击可快速切回本机或展开主机列表，防止折叠侧栏后误把远端当本机操作。
- **配对与审批闭环**：
  - `PairingView.vue` 与 `DesktopPeerPairingModal.vue` 共用 6 位确认码大字卡与状态反馈；授权被撤销后不自动重发配对请求，由用户主动发起；
  - PC 发起配对以 `Conflua Desktop from <hostname>` 标识本机；本机存在待审批请求时顶栏下方展示全局待审批条（点击「查看请求」自动切回本机设置页连接区）；
  - PC GUI 保留 `DesktopExitDialog` 退出保护，仅统计本机活跃托管会话。

### 4.3 设置页组织形式（PC GUI / PC Web）

- **独立二级返回顶栏**：进入设置页时，顶栏切换为 **`← 返回工作区` + `设置`**，隐藏项目 Tab，避免在设置页误触切换项目。
- **单层左侧分组导航（`208px` sticky）+ 右侧内容区**（取代现有「顶 Tab + 左侧锚点」双层嵌套，完整兼容既有 `#settings-*` URL Hash 与滚动联动）：
  1. **常规**（单列垂直排布，不横向拼列）：
     - **外观与主题**：紧凑自适应内容宽度的分段选项（`跟随系统 / 浅色 / 深色`，`width: fit-content` 左对齐，**不铺满水平宽度**），与顶栏快捷按钮同步；
     - **语言**：紧凑自适应内容宽度选项（`简体中文 / English`，`width: fit-content` 左对齐，**不铺满水平宽度**）；
     - **个人资料**：独立换行成卡（不与语言同排），显示名称输入框保持适度定宽（约 `320px`）并延续自动保存。
  2. **连接**（按用户 `#83` 最终验收顺序：**① 本机接入 → ② 远程主机 → ③ 授权管理**；左侧目录同步收口为 3 项）：
     - *本机 PC（`remoteAccess.available`）*：
       1. **本机接入（LAN & Gate）**（允许接入本机 · 接入通道配置）：合并为上下对称卡片——「局域网（LAN）」（网卡下拉 + 定宽端口 + 监听状态 + `复制访问地址 / 二维码 ▾`）与「公网网关（Gate）」（适度定宽地址 + 隧道状态 + `复制配对链接 / 二维码 ▾`），二维码统一点击弹出 Popover，不常驻占位；
       2. **远程主机**（对外连接 · 全端通用，承接从左下角迁出的管理职责）：集中管理本机主动连接的远程 LAN/Gate 主机（`+ 添加主机`、查看地址/模式/状态、重命名、重新配对、**移除二次确认弹窗**）；
       3. **授权管理**（允许接入本机 · 入站访问控制；左侧目录有待审批时带数字角标，支持顶栏提醒条 `#settings-remote-auth` 直达）：将「待审批请求」与「已授权设备」合并为一条完整入站生命周期卡片——有新配对请求时于卡片顶部高亮展示 6 位确认码、来源（`LAN/Gate`）、设备名（如 `Conflua Desktop from <host>` / `Conflua Android from <设备名>`）与 `批准 / 拒绝`，批准后直接落入下方「已授权设备」表（当次会话撤销保留「已撤销」状态）；无待审批时不占空卡片；
     - *远程客户端（PC GUI 切至远端主机 / 远程 Gate Web / LAN Web / Android）*：隐藏本机「本机接入」与「授权管理」，展示「公网地址（Gate）」配置卡 +「远程主机」（含已保存主机管理：添加、切换、重命名与删除二次确认）；
  3. **Agents**：Codex、Antigravity、Grok、Claude（在左侧直接作为二级直达项，带运行时图标；本机态保留可执行文件原生「浏览…」按钮，Codex 保留 `HTTPS_PROXY` 重启应用弹窗，所有运行时支持模型搜索筛选）。

---

## 5. 前端 H5（Mobile Web / PWA，`<= 720px`）系统设计（T2）

### 5.1 主界面：单行融合顶栏 + Bottom Sheet

- **消灭三层叠罗汉（释放 ~56px 竖屏空间）**：移除独立占行的 `.room-mobile-navigation-toggle` 灰条，收口为单行上下文顶栏：
  - 左：`[☰]`（`44×44`，聚合当前项目下其他频道的未读黄点）；
  - 中：**`项目名 / 频道名 ▾`**（点击唤起项目 `AppSheet`，聚合其他项目的未读黄点）；
  - 右：`[⋮ 菜单]`（移动端将主题切换收入设置/菜单，避免挤占中间上下文宽度）。
- **项目切换与管理 Bottom Sheet（`AppSheet.vue`）**：全宽底部滑出、圆角顶栏与拖拽指示条、搜索过滤、项目名 + 目录末段路径摘要、未读状态点、行内展开编辑/删除、底部固定「+ 新建项目」，接入 `useBackHandler` 返回栈与 `safe-area-inset-bottom`。
- **左侧导航抽屉**：频道与成员大骨架不变；底部常驻当前主机状态卡（覆盖 Gate 与 LAN 两态），点击唤起主机切换 `AppSheet`（或在 Android 壳内直调原生面板）。

### 5.2 H5 设置页

- 顶栏采用二级页头 **`← 返回` + `设置`**（安全区 `height: auto`）；
- 顶部吸顶一级分段栏：**`常规` / `连接` / `Agents`**（`TabsRoot`）；
- `Agents` 等长页面在分段栏下方提供**横向可滚动吸顶小圆角分节条**（`6px` 圆角矩形，不用椭圆胶囊；覆盖 Codex / Antigravity / Grok / Claude），支持点击平滑定位与滚动同步高亮；右下角保留「回到顶部」按钮；
- 「连接」分组展示客户端视角「当前连接摘要卡 + 管理与切换主机」全宽按钮，与侧栏抽屉底部双入口闭环。

---

## 6. 移动端（Android Capacitor 原生壳）系统设计（T3）

### 6.1 公网地址分离、单层主机存储模型与 WebViewProfile 隔离策略（`T16 / T17` 增补）

- **独立公网地址（`gateOrigin`）与纯设备列表（无历史迁移包袱，用户 `#53/#54` 拍板）**：
  - `gateOrigin`（默认 `https://conflua.preflite.cn`）独立持久化为默认公网网关地址，允许自建公网网关用户直接配置与恢复默认；输入纯 `instanceId` 添加设备时自动拼接当前 `gateOrigin`；
  - 设备列表数据结构：`{ id, label, mode: "lan" | "gate", origin, instanceId?: string, lastUsedAt, labelCustomized: boolean }`，仅保存具体设备（LAN 设备与带 `instanceId` 的 Gate 设备），不再把裸网关地址混入设备列表；
  - 去重键：`lan` 按 `origin` 去重，`gate` 按 `(origin, instanceId)` 组合去重；
  - 线程安全：`ServerProfiles` 所有读写方法以 `synchronized` 保护，避免 `@JavascriptInterface`（JavaBridge 线程）与 UI 主线程并发竞态。
- **隔离与零闪烁切换**：
  - `WebViewCompat.setProfile` 与 `WebViewEgress` 严格按 **`origin`** 绑定，不放宽任何混合内容或明文私网白名单约束；
  - **同 Gate 不同主机（同 `origin`、不同 `instanceId`）**：复用同一 Profile 与 `conflua_grant_*` Cookie，**无需 `recreate()` Activity**，直接平滑跳转 `${origin}/?instance=${instanceId}`；
  - **跨 Origin（Gate ↔ LAN、LAN A ↔ LAN B）**：执行 `flushCookies()` + `recreate()` 切换独立 Profile 与出站代理白名单；
  - **带 `instanceId` 直达**：`ServerWebView.start(origin, entryUrl)` 对 Gate 主机直接加载 `${origin}/remote/pair?instance=${instanceId}`（已授权自动进入工作区，未授权直达 6 位配对确认页）。

### 6.2 `__confluaAndroidShell` V2 桥接契约（向后兼容旧版 Web，含 `T16` 内联连接管理扩展）

仅暴露给主框架当前受信任站点，不暴露 Cookie 或底层凭据；在线态移动端「设置 → 连接」直接复用 `web/` 的 `RemoteHostsSettingsCard.vue`（通过数据源适配器统一承接 PC 本机 `/local/remote-peers`、Android `__confluaAndroidShell` 与 H5 Gate `knownInstances`），上方配紧凑的「公网地址（Gate）」配置卡，避免双端维护两套管理 UI：

| 方法 | 参数与返回值 | 职责说明 |
| --- | --- | --- |
| `openServerSwitcher()` | `() => void` | 向下兼容旧版 PC/Gate 页面，内部转调 `openHostManager("switch")` |
| `getShellInfo()` | `() => string`（同步 JSON） | 返回 `{ apiVersion: 2, platform: "android", appVersion, deviceLabel, gateOrigin, defaultGateOrigin, activeHost, hosts, hostCount, canScanQr }`；`deviceLabel` 默认 `Conflua Android from <设备名>`；`gateOrigin` 与 `hosts` 供前端在设置页「连接」直接渲染与管理，无需跳出 WebView |
| `setGateOrigin(origin, connectNow)` | `(string, boolean) => string`（同步 JSON） | 仅允许合法 `https://` Origin；传空串恢复默认 `https://conflua.preflite.cn`；返回 `{ ok, error?, shellInfo? }`；`connectNow=true` 时经 `runOnUiThread` 切至该公网网关 |
| `addHost(input, label, connectNow)` | `(string, string, boolean) => string`（同步 JSON） | 支持直贴 LAN URL、完整 Gate `?instance=...` 链接或纯 `instanceId`（自动拼接当前 `gateOrigin`），经 `GateUrlPolicy` 校验后写入 `ServerProfiles` 并返回 `{ ok, error?, shellInfo? }` |
| `selectHost(id)` | `(string) => string`（同步 JSON） | 切换到指定设备（同 Origin 零 `recreate`，跨 Origin 切 Profile），导航动作经 `runOnUiThread` 执行 |
| `renameHost(id, label)` | `(string, string) => string`（同步 JSON） | 重命名指定设备并置 `labelCustomized=true`，返回最新 `shellInfo` |
| `removeHost(id)` | `(string) => string`（同步 JSON） | 移除指定设备（当前活跃设备拒绝删除，返回 `error: "cannot_remove_active"`），返回最新 `shellInfo` |
| `openHostManager(mode?)` | `("switch" \| "add" \| "manage") => void` | 呼出 Android 轻量原生主机切换 / 逃生页 |
| `syncAppearance(theme, locale)` | `("system"\|"light"\|"dark", "zh-CN"\|"en") => void` | 将应用内主题与语言同步给原生页及系统状态栏浅/深色图标 |
| `reportHostLabel(label)` | `(string) => void` | LAN `/lan/access` 返回目标 PC 主机名且 `labelCustomized === false` 时自动补全书签名称 |
| `openQrScanner?()` | `() => void`（二期，按 `canScanQr` 显隐） | 唤起扫码并将解析结果送入「确认连接」视图 |

### 6.3 系统返回键 LIFO 栈与 EdgeToEdge 约束

- **统一返回栈优先级**：
  `忙碌模态弹窗（消费不关） → 确认/编辑弹窗 & 成员终端抽屉 → 项目 Bottom Sheet / 搜索展开 → 详情/导航抽屉 → 原生主机管理页（主动态退回 WebView） → WebView.goBack() → 根页 2s 双击退出 Toast`。
- **EdgeToEdge 安全区**：顶栏底色延展至状态栏，状态栏文字/图标明暗随 `syncAppearance(theme)` 动态切换；底部输入框与 Bottom Sheet 留出 `env(safe-area-inset-bottom)` 并随软键盘高度收缩。

### 6.4 Android 原生主机管理与离线兜底页规格（`mobile/www/index.html`）

1:1 对齐 Web `Tailwind CSS v4` 语义 Token、字阶、中英双语与应用内深浅色主题，分两场景：

1. **主动切换态（`openHostManager("switch")`，从侧栏抽屉底部进入）与管理态（`openHostManager("manage")`，从设置页「连接」进入）**：
   - 二级顶栏：`←`（`44×44`）+「切换主机 / 管理主机」+「+ 添加」；
   - **纯净切换态（`switch`）**：单层主机列表严格 4 列对齐（`16px 图标 | 主机名 | 等宽 LAN/Gate 标签 | 16px 固定勾选槽`），行高 `>= 56px`，副行显示地址/实例与最近使用；**不放行内删除按钮**，防误触；
   - **管理态（`manage`，从「设置 → 连接」进入）**：在列表行尾透出 `重命名` 与 `移除` 操作（当前项禁用移除），**移除强制二次确认弹窗**；
   - 底部低权重入口：「恢复默认公网网关（`conflua.preflite.cn`）」+ 版本信息；
   - 添加主机单框智能解析：支持直贴 LAN URL、Gate `?instance=...` 链接或裸 Gate 域名，实时展示识别预览卡（Gate 态 / LAN 态含可信 Wi-Fi 提示 / 红框报错态）、选填主机名、全宽「保存并连接」；输入框右侧预留扫码图标位（二期 `canScanQr === true` 显隐）。
2. **离线 / 连接异常兜底态（`reason != null`）**：
   - 无返回箭头；顶部异常状态卡展示目标主机、地址与 4 类原因（网络不可达 / HTTP 异常 / SSL 证书错误 / Android 17+ `ACCESS_LOCAL_NETWORK` 权限未授权）；
   - 主按钮「重新连接」（权限被拒时切为「授予局域网权限并重试」）；
   - 下方直接列出其他已保存主机（一键切换逃生）+「+ 添加主机」。

### 6.5 扫码 / Deep Link 分期与安全红线（已拍板 · 一期直贴 + 二期扫码）

- **一期（已锁定纳入本轮）**：PC 设置页补齐 LAN 二维码与 Gate 二维码；Android `GateUrlPolicy.parseHostInput()` 支持直贴完整配对链接（零重依赖、零新增相机权限、不膨胀 APK）；输入框内二期扫码按钮按 `canScanQr=false` 隐藏。
- **二期（独立增量迭代）**：评估无 GMS 兼容的轻量化扫码方案与 `conflua://connect?url=...` / App Link（`MainActivity.onNewIntent`）。
- **不可突破的安全红线**：
  1. 所有外部链接/扫码结果必须通过 `GateUrlPolicy` 严格白名单校验（公网仅 `https://`，明文 `http://` 严限 RFC 1918 / IPv6 ULA & Link-Local / 回环 / `.local`，拒绝凭据与非法 scheme）；
  2. **禁止静默跳转或覆盖当前活跃会话**：解析合法后必须先展示「确认连接主机」卡片，明示地址、模式与 `instanceId`，由用户点击「保存并连接」后生效（Android 17+ LAN 目标在此步衔接局域网权限申请）。

---

## 7. Ardot 原型画布规划与交付索引（`fileId: 755860673540838`）

文件地址：`cocraft://localhost/file/755860673540838`

| Page | 名称 | Page ID | 尺寸基准 | 执笔分工 | 已落地画板（Frame ID） | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| Page 1 | `00-Design-System & IA` | `0:1` | `1440×auto` | `@前端`（T4 / T7 / T9） | `32:1` · `00 · Design System & Cross-Platform IA（方案 B + 4 列切换 + 小圆角）` | 已封板 |
| Page 2 | `01-PC-GUI-Web-Main` | `2:1` | `1440×900` | `@前端`（T4 / T7 / T9） | `30:1` · `01A · PC GUI/Web 本机宽屏主界面（方案 B）`<br>`33:1` · `01B · PC GUI 远端主机态 + 待审批条 + 40px Rail`<br>`34:1` · `01C · PC 主界面关键交互浮层集（4 列纯净切换）` | 已封板 |
| Page 3 | `02-PC-GUI-Web-Settings` | `2:2` | `1440×900` | `@前端`（T4 / T9） | `35:1` · `02A · PC 设置页 · 连接（本机接入 + 远程主机 + 授权管理，按 #83 验收顺序落地）`<br>`36:1` · `02B · PC 设置页 · 常规（紧凑分段/换行）与 Agents（小圆角）`<br>`19:1` · `02C · 远程 PC Web 设置页 · 连接（客户端视角）` | 已封板 |
| Page 4 | `03-H5-Mobile-Web` | `2:3` | `390×844` | `@前端`（T4 / T9） | `10:1` · `03A · H5 主界面（单行融合顶栏）`<br>`11:1` · `03B · H5 左侧导航抽屉（含底部常驻主机卡）`<br>`12:1` · `03C · H5 项目切换 Bottom Sheet（AppSheet）`<br>`37:1` · `03D · H5 设置页（二级顶栏 + 吸顶分段 & 小圆角分节条）` | 已封板 |
| Page 5 | `04-Android-Native-Shell` | `2:4` | `390×844` | `@移动端`（T6 / T10） | `38:1` · `04A · Android EdgeToEdge 主界面 & 返回栈标注`<br>`40:1` · `04B · Android 统一主机切换（4 列纯净 switch）与管理态（manage）`<br>`27:1` · `04C · Android 添加主机（智能直贴 & 二期扫码位）`<br>`28:1` · `04D · Android 配对确认态（设备标识对齐）`<br>`24:1` · `04E · Android 离线与连接异常兜底页（GateOfflinePage）` | 已封板 |

### 三端交叉核验结论

- **大骨架与技术栈一致性**：5 页 16 张画板均保持「频道/成员 + 聊天室/任务 + 详情/队列」大骨架不变；全部复用同一套 `Tailwind CSS v4` HSL 语义色板、`Inter / Noto Sans SC / JetBrains Mono` 字体栈与 `Reka UI` 组件原语。
- **跨端一致性核验**：
  1. **项目（Room）**：PC 宽屏（`01A`/`01C`）正式采用 **方案 B（极简工作台单按钮切换器 + `Cmd/Ctrl+K` 总览弹层 + 独立 `+`）**，彻底去掉横向 Tab 与溢出风险；H5 与 Android（`03A`/`03C`/`04A`）收口为单行融合顶栏 + 全宽 Bottom Sheet，四端收敛为单一心智并修复 `EdgeToEdge` 顶栏安全区。
  2. **连接（Host）**：三端拉平为单层「主机」对象与 **4 列严格对齐**（`图标 | 主机名 | 等宽 本机/LAN/Gate 标签 | 固定 16px 勾选槽`）；遵循「**侧栏底部只负责切换，重命名与删除统一收口至设置页「连接」**」原则，消除切换菜单误删与列错位；PC 设置页补齐远程主机管理卡与 LAN 二维码（`02A`）；Android 识别 `Conflua Android from <设备名>` 替代 `Android Chrome`（`04D`）。
  3. **设置页组织形式**：PC 端（`02A`–`02C`）收敛为独立二级返回顶栏 + `208px` 单层左侧分组导航；H5/Android（`03D`）采用二级顶栏 + 吸顶一级分段 + `Agents` 横向吸顶分节胶囊，并开放客户端视角「连接」摘要卡与主机管理入口。
- **环境说明**：三端画板均已通过 Ardot 原生截图完成目视核验；因本机 Chrome 9222 远程调试口未就绪，现状巡检与 Token 采集均直接以仓库真实源码（`web/src/`、`mobile/`、`src/conflua/`）为准，未受阻。

---

## 8. 增补小需求与工程门禁清单（供评审后排期）

### 8.1 聊天窗口图片点击轻量查看组件（`T8`）

- **触发与事件隔离**：点击聊天时间线内加载成功的 `.message-image-frame img` 打开轻量预览（`cursor: zoom-in`；图片加载失败时不触发），点击时阻止事件冒泡，避免误触发「点击消息自动选中发送者」或切换右侧消息详情。
- **共享实现（零重依赖）**：基于 `reka-ui`（`DialogRoot + DialogPortal + DialogOverlay + DialogContent`）+ `Tailwind CSS v4` 封装轻量 `ImageLightbox.vue`，覆盖 PC GUI / PC Web / H5 / Android。
- **交互能力**：
  - 居中自适应展示（`max-width / max-height` 留白），支持缩放（工具栏「放大 / 缩小 / 1:1 / 适应窗口」、桌面滚轮与双击、移动端双指捏合与双击）及放大后拖拽平移；
  - 同条消息含多张图片时提供 `← / →` 切换与 `1 / N` 计数；
  - 支持 `ESC`、点击遮罩与右上角关闭钮退出；PC Web / PC GUI 提供下载或原图查看入口（Android 壳受 `GateUrlPolicy` 约束，仅允许当前同源资源预览，不外跳非法明文链接）；
  - **移动端 / Android 约束**：接入 `useBackHandler` 返回栈（与模态弹窗同级，按系统返回键优先关闭图片预览不穿透），顶部关闭与工具栏适配 `env(safe-area-inset-top)`，触控热区 `>= 44×44px`。

### 8.2 频道栏树形统一重构（`T15`，用户 `#46` 增补）

- **结构与组件对齐**：`ChannelBar.vue` 对齐并复用 `MemberPanel.vue` 的 `reka-ui TreeRoot / TreeItem` 与 `.sidebar-tree-*` 树形样式体系（含 `.sidebar-tree-guide` 与 `.has-stem` 连线），彻底消除频道区与成员区的视觉和交互割裂。
- **左对齐基准统一**：移除旧版 `ChannelBar` 左侧常驻拖拽柄占位（`.sidebar-drag-handle`），使「默认」频道、普通频道、「已归档」目录图标与下方「成员」区的 `用户 / 全部` 图标严格对齐在同一条垂直基准线上。
- **「已归档」目录化与连线**：「已归档」使用与成员分组一致的 `folder / folder-open` 目录图标；展开后归档子频道作为子节点正确缩进并渲染 L 型树形连线（筛选框对齐于子节点缩进内）；保持按需懒加载、搜索与恢复/删除操作不变。
- **拖拽体验一致**：普通自定义频道改为与 `MemberPanel` 一致的**整行拖拽排序**（`draggable` + `.is-dragging / .is-drop-before / .is-drop-after` 指示线，保留键盘重排）；「默认」频道固定首位不参与拖动；归档/恢复保留在菜单中显式触发，避免排序拖拽误触发归档关闭会话。

### 8.3 工程门禁与同步项

1. **术语同步**：实施时同步更新 `web/src/i18n/{zh-CN,en}.ts` 与 `docs/design/terminology.md`（界面统一为「项目 / 网关 / 设备」，代码协议层维持 `Room / roomId`）。
2. **Android CI 与前端桥接单测补齐**：在 `.github/workflows/build-android.yml` 增加 `./gradlew testDebugUnitTest`；补齐 Web 侧 Android 桥接入口（`AppMenu` / `PairingView` / `InstancePickerView` / 侧栏底部设备卡）组件单测；整理本地 `Makefile` 的 `android-*` 命令入库。

### 8.4 2026-12-09 架构演进收口：网关与设备两层分治（`T20–T23`，用户 `#122/#124/#133` 拍板）

- **术语与模型收口**：全端统一使用 **「网关（Gateway）」** 与 **「设备（Device）」**（取代此前混用的「主机」），彻底剥离两层职责：
  1. **网关管理（PC 端 + 安卓端 + H5 端对称具备）**：仅管理纯通路地址列表（公网 `https://...` 及移动端局域网 `http://私网:端口`），支持列表、切换、添加、重命名、二次确认删除（当前启用中不可删）与恢复默认；**零实例标记、无配对过程**。
     - **PC 端（`T20`）**：`preferences.json` 的 `remoteAccess` 持久化 `gateways: [{ id, label, url }]`（兼容旧 `gateUrl` 自动迁移），`RemoteAccessStateSnapshot` 暴露 `gateways` 并提供对称 HTTP（`/local/remote-access/gateways` 的 `POST` / `PATCH` / `select` / `DELETE`）与单参数 PyWebView 接口（`remote_access_add_gateway` / `remote_access_update_gateway` / `remote_access_select_gateway` / `remote_access_delete_gateway`），删除启用中网关返回 `409 Conflict`。
     - **Android 端（`T21`）**：`ServerProfiles` 收口为纯网关列表 `{ id, label, origin, lastUsedAt, labelCustomized }` + `activeGatewayId`（彻底移除 `instanceId`），`__confluaAndroidShell` 升级至 V3（`getShellInfo()` 返回 `apiVersion: 3, defaultGatewayOrigin, activeGateway, gateways, gatewayCount, canScanQr: false`，提供 `openGatewayManager` / `addGateway` / `selectGateway` / `renameGateway` / `removeGateway` / `restoreDefaultGateway` 同步方法并保留旧方法兼容），`mobile/www/index.html` 重构为纯粹的「网关管理」单页与离线兜底页。
  2. **已连接设备（PC 端 + 安卓端 + H5 端对称具备）**：管理主动连向的 PC/Mac 设备（配对发生在首次访问具体设备时）。PC 端维持左下角 4 列纯净切换与设置页管理；Android / H5 公网 Gate 态下点击侧栏底部设备卡统一弹 Web 共享 `RemoteInstanceDialog` 在当前网关内无缝切设备，不再误唤原生网关页；LAN 态仅展示当前直连设备。
  3. **已授权设备（仅 PC 端具备）**：保持在 PC 端「设置 → 连接」最底部，集中承接待审批 6 位确认码与已授权外部设备撤销。
- **入口职责解耦（`T22`）**：移除顶栏重复的独立切主机图标，右上角齿轮菜单中收口为 **「网关」**（只管网关；未授权/异常态下齿轮菜单亦保持可用防死胡同），侧栏底部卡片只管设备，「设置 → 连接」全端对称按 **网关管理 → 已连接设备 → 已授权设备（仅 PC）** 排布。
