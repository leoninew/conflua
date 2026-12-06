# Verification / 验证：mobile-pwa-ws-keyboard

最后修改日期：2026-12-06

## Review status / 审查状态

Accepted（A04 按 `#253` 复验通过）

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261206-mobile-pwa-ws-keyboard.md`
- 计划文档：`docs/plan/20261206-mobile-pwa-ws-keyboard.md`
- 基线：`develop@aa71201`
- T03（`#20`，`A-T03-01`）在 Windows 上核对了 T01、T02 合流工作区，使用临时回环端口的 Go Gate、真实 `web/dist/` 和独立配置的无头 Chrome 实测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 真实 Gate 的 `/` 和 `/static/` 两个前缀均成功返回 manifest、SW 和四张可解码 PNG，响应内容逐字节等于 `web/public/` 源文件。普通图标为 192×192 和 512×512，maskable 为 512×512，Apple 为 180×180。manifest 为 `standalone`，`start_url`、`scope`、`id` 均为 `/`。manifest 与 SW 均返回 `no-cache`，类型分别为 `application/manifest+json; charset=utf-8` 和 `application/javascript`。 |
| A02 | 通过本地验收 | Chrome 从构建页面解析到 `/static/manifest.webmanifest`，根作用域 SW 达到 `activated`。SW 只有 install/activate 监听，业务请求和 WS 直接走网络。注册单测覆盖桌面桥、安全上下文及 API 可用性。已核对 `interactive-widget=resizes-content`、Apple 状态栏 `default`、顶部安全区、首屏和运行时亮暗色，主题单测覆盖亮暗切换。 |
| A03 | 通过自动化验收 | `roomEvents` 的 9 项测试通过。后台驻留满 3 秒、退避期间恢复、短时 `online` 与持久化 `pageshow` 均有恢复路径。0ms 调度后先按游标补齐再建 WS，代次校验过滤旧回调。可见时每 3 秒检查一次，空闲超过 6 秒触发重连。`stop()` 清除计时器、事件监听和订阅，并取消请求、关闭连接。 |
| A04 | 通过本地复验 | 已核对视口变量与清理、窄屏输入字号 16px 及贴底逻辑。修复后在同一组参数下实测根文档、固定抽屉、时间线内滚和偏移归零，见下节。 |
| A05 | 通过 | 全量命令与构建均成功。Android 真机 5 分钟清单保留为 HTTPS 部署后实测项。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `web/` 中依次执行 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` | 五项均退出 0。Vitest 通过 72 个文件、573 项用例。Vite 构建成功，提示主 JS 块超过 500 kB。 |
| `gate/` 中执行 `go test ./...` | 8 个包通过（Go 测试缓存命中）。另用本次编译的 Gate 实测构建产物。 |
| `git diff --check -- web gate docs` | 通过。 |

## A04 外层滚动复现与复验结果

1. 用 Gate 托管本次构建产物，在 Chrome 移动模拟视口 390×844 打开根页。初始 `document.documentElement.clientHeight` 和 `scrollHeight` 均为 844。
2. 模拟 `useVisualViewport` 写出的几何值，在开发者工具中执行以下三行：

   ```js
   document.documentElement.style.setProperty('--app-viewport-height', '420px');
   document.documentElement.style.setProperty('--app-viewport-offset-top', '48px');
   window.scrollTo(0, 100);
   ```

3. 首轮 `#252` 测得根文档 `scrollHeight` 为 892、`window.scrollY` 为 48。`#253` 将壳体定位改为 `fixed` 加 `top` 并锁定根容器高度。
4. 复验使用重建后的 `web/dist`。Gate 根页与频道页均通过下表的几何检查。频道页使用浏览器内测试数据加载 50 条消息，通过实际导航按钮打开和关闭抽屉。

| 阶段（单位 px） | 根文档 `scrollHeight` / `scrollY` | 壳体 `top` / 宽 × 高 | 移动导航抽屉 |
| --- | --- | --- | --- |
| 初始 | 844 / 0 | 0 / 390 × 844 | 关闭 |
| 高度 420、偏移 48，调用 `scrollTo(0, 100)` | 844 / 0 | 48 / 390 × 420 | 固定于 (0, 0)，320 × 844，遮罩 390 × 844 |
| 高度恢复 844、偏移归零 | 844 / 0 | 0 / 390 × 844 | 抽屉及遮罩坐标和尺寸同上，随后正常关闭 |

缩高时，时间线可视高度为 138px，内容高度为 4410px。将时间线 `scrollTop` 设为 75px 后读回 75，`window.scrollY` 为 0。

## Android 真机 5 分钟实测清单（部署到 HTTPS Gate 后执行）

1. **主屏安装与全屏壳（Android Chrome / Edge）**：
   - 访问 HTTPS Gate 地址并完成实例进入 → 浏览器菜单选择「安装应用 / 添加到主屏幕」→ 从桌面图标启动。
   - 核对：无浏览器地址栏、桌面图标无裁切、状态栏颜色随深/浅色主题自动同步、顶栏不被打孔/状态栏压住。
2. **后台切回 WS 秒重连**：
   - 停留在活跃频道 → 锁屏或切到其他 App 30 秒以上，期间由电脑端发送新消息 → 切回 Conflua 主屏 App。
   - 核对：1 秒内自动补齐断线期间新消息，且无需刷新即可直接发送下一条消息。
3. **软键盘全链路实测**：
   - 点击输入框弹起软键盘（Gboard / 搜狗 / 微信输入法）→ 核对页面不自动放大、顶栏不飞出、最新消息保持可见不被遮挡。
   - 输入中文拼音（含选词组合态）+ `@` 选成员 + 切换底部模型胶囊 + 键盘右下角「发送」键发出 → 收起键盘后底部无多余留白。

## Risks and conclusion / 风险与结论

- A01–A05 本地验收通过。Android WebAPK 安装、锁屏 30 秒后的补消息耗时、中文 IME 和软键盘动画留待 HTTPS 部署后按清单实测。
- 建议分两批提交。第一批包含 PWA 资产、注册与主题、Gate 响应头及对应测试。第二批包含 WS 恢复、软键盘布局修复及测试，并附本轮意图、计划、任务与验收记录。
