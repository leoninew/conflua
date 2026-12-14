# Verification / 验证：capacitor-android-app

验收日期：2026-12-06

## Review status / 审查状态

通过。`#326` 独立复验关闭了 `#325` 的 A04 阻塞及两项附带问题。Android 系统交互保留真机实测清单。

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261206-capacitor-android-app.md`
- 计划文档：`docs/plan/20261206-capacitor-android-app.md`
- 基线：`develop@1191edf`
- 本机 Android 工具链验证基线（已于 2026-12-06 实测就绪）：
  - `D:\ProgramFiles\Android\jdk-21`：Temurin OpenJDK `21.0.13.1+2-LTS`（`javac 21.0.13.1`）
  - `D:\ProgramFiles\Android\Sdk`：`cmdline-tools/latest` (`24.0.0`)、`platform-tools` (`37.0.3` / `adb 1.0.41`)、`platforms/android-37.0`、`build-tools/37.0.0`（`aapt2 2.20`）
  - User 环境变量：`ANDROID_HOME=D:\ProgramFiles\Android\Sdk`、`ANDROID_SDK_ROOT=D:\ProgramFiles\Android\Sdk`
- `C-T04-01` 独立验收 T01–T03 合流工作区。测试使用 Windows、主机 JVM、真实 Debug APK 及 Chrome 加载本次构建的 `web/dist`。浏览器使用本地测试数据与模拟的 Capacitor 原生平台标志。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 构建、APK 与 README 代理参数通过 | `cn.preflite.conflua`，标签 `Conflua`，minSdk 26，target/compile SDK 37。APK 使用 adaptive icon XML，五档前景图齐全。xxxhdpi 前景透明边距内的主体与缩放后的 `assets/conflua.png` 吻合。`git check-ignore -v` 已确认依赖、构建缓存、`local.properties` 和签名材料被忽略。构建配置通过相对路径或环境变量定位依赖。 |
| A02 | 源码核查，冷启动与状态栏待真机 | `MainActivity.load` 将持久化的 HTTPS Origin 交给 `CapConfig`，默认值为 `https://conflua.preflite.cn`。原生接收 Cookie，暂停和停止时 `flush()`，Gate 设置带有效期的 HttpOnly Grant。Activity 配置 `adjustResize` 与 EdgeToEdge。SystemBars 默认样式读取 Android 系统亮暗模式，应用内手动选择相反主题时的图标对比度待核。 |
| A03 | 策略单测与离线资产通过，系统交互待真机 | 5 项 GateUrlPolicy 测试通过。同源导航留在 WebView，外部 HTTP(S) 顶层链接走 `ACTION_VIEW`，TLS 错误执行 `cancel()`。文件选择沿用 Capacitor `BridgeWebChromeClient.onShowFileChooser`。离线页在独立 WebView 中加载 APK 资产，关闭网络、文件及 content 访问，本地页可触发重试、保存 HTTPS 地址或恢复默认。 |
| A04 | Web 返回钩子通过，系统手势待真机 | 原生与 Web 钩子名称、布尔返回值一致。Chrome 加载生产包后，“关于”、抽屉叠加弹窗、请求进行中的弹窗均按预期消费返回事件，三种场景均保留原频道 URL。 |
| A05 | 主机门禁通过 | Web 五项、Gradle 单测和 Debug 构建通过。`adb devices -l` 设备列表为空，USB 安装和系统交互留待下方清单实测。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `mobile/` 下 `corepack.cmd pnpm exec cap sync android` | 退出 0，资源复制完成，发现 app、browser 两个插件。工程没有 `tsconfig.json` 或类型检查脚本，独立 `tsc --noEmit` 不适用。 |
| 加载 Android 环境后在 `mobile/android/` 运行 `.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon` | PowerShell 中完整引用四个代理参数后成功。另通过 `JAVA_TOOL_OPTIONS` 传入代理并加 `--rerun-tasks`，132 项任务全部重新执行。JUnit XML 表明策略测试 5/5，模板单测 1/1。 |
| `aapt2 dump badging`、`aapt2 dump permissions` 和 APK ZIP 逐字节比对 | 重建产物 5,321,376 字节，SHA-256 `e7e197fa480ce5f575c663704c4eb2886a0cc106623ee59de7ec6f5a917c1dc5`。权限为 `INTERNET` 与应用自有 `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`。`assets/public/index.html` 与 `mobile/www/index.html` 完全一致，均为 5,117 字节。 |
| `web/` 下依次运行 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` | 全部退出 0。Vitest 73 个文件、583 个用例通过，Vite 提示主 JS 块超过 500 kB。 |
| `git diff --check -- .gitignore web mobile docs` | 退出 0。 |

## `#326` 修复复验

Chrome 以 390×844 加载 `web/dist/assets/index-BmsuCQOn.js`，使用隔离的频道数据、模拟 Capacitor 原生标志及网络响应。下表均调用构建产物注册的 `window.__confluaHandleBack()`。

| 操作 | 实测结果 |
| --- | --- |
| 从应用菜单打开“关于”，连续返回 | 第一次 `true`，弹窗关闭。第二次 `false`，此时没有活动面板。 |
| 打开左导航抽屉，再以 DOM 菜单事件打开“关于”构造叠层 | 两层同时可见。第一次 `true` 只关闭弹窗，第二次 `true` 关闭抽屉，第三次 `false`。 |
| 提交“清空频道”，挂起测试 API 请求后连续返回 | 两次均为 `true`，弹窗保持可见，关闭按钮保持禁用。让请求返回 503 后按钮恢复，再次返回得到 `true` 并关闭弹窗，随后为 `false`。 |

- `web/` 运行 `corepack.cmd pnpm exec vitest run tests/services/mobileBack.test.ts tests/services/pwa.test.ts`，2 文件、16/16 通过。上表 Web 全量 583 项为首轮结果。
- README 的 Debug 与 Release 代理示例均对四个 `-D` 参数逐个加双引号，返回钩子说明已纳入模态弹窗。按该参数写法运行 `./gradlew.bat compileDebugAndroidTestJavaWithJavac testDebugUnitTest assembleDebug --no-daemon` 成功，157 项均为 up-to-date。
- `ExampleInstrumentedTest.java` 已迁到 `androidTest/java/cn/preflite/conflua/`，包声明及目标应用包名断言均为 `cn.preflite.conflua`。本轮 `adb devices -l` 列表为空，仪器测试仅核验源码与编译。
- 另记一项菜单交互观察。在该视口从左抽屉展开频道菜单，用指针点击“清空”时，Playwright 命中抽屉内的归档按钮。键盘 Enter 可打开清空弹窗并完成忙碌态验证。真机验收时请复查此菜单的触摸命中区域。

## Android 真机 `adb install` 实测清单（APK 构建后执行）

1. **装包与外观**：`adb install -r app-debug.apk` → 检查桌面方案 B 自适应图标无裁切、启动屏过渡自然、无浏览器地址栏、状态栏深浅色与顶部安全区正确。
2. **认证持久化与断线恢复**：配对连接 PC 实例 → 彻底划掉 App 冷重启，确认免重新配对直接进入频道；切后台 30 秒返回验证 WS 秒重连补齐消息。
3. **原生交互闭环**：
   - 聊天输入框上传系统相册图片成功发出；
   - 点击应用菜单 GitHub 外链跳系统浏览器，不劫持 App 内页面；
   - 打开左导航/右详情抽屉后按系统返回手势，先收起抽屉而非直接退出 App；根页连续返回提示退出；
   - 飞行模式启动验证友好离线兜底页、重试及自定义 Gate URL 切换。

## Risks and conclusion / 风险与结论

- `#25` 主机验收通过。设备端待验证 Cookie 冷启动、相册选择、系统浏览器跳转、TLS 错误页、系统及应用主题组合、返回手势和键盘布局。
- 建议两批提交。第一批包含 `mobile/` 原生工程、资源、README 与根忽略规则。第二批包含 Web 壳识别、返回键处理及回归测试，并附本轮设计和验证记录。
