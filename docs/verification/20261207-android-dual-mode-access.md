# Verification / 验证：android-dual-mode-access

最后修改时间: 2026-12-07 11:15:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 关联意图与计划：`docs/intent/20261207-android-dual-mode-access.md`、`docs/plan/20261207-android-dual-mode-access.md`（方案修订 `r1`，前置阶段 `20261207-lan-direct-access`）。
- `C-S2-T03-01` 于 2026-12-07 在 Windows 工作区 `develop@12b87e4` 独立核验 `#7`、`#8` 的合流变更。`adb devices -l` 仅输出表头。以下浏览器证据来自 Chrome 158.0.8127.108，原生 WebView 与设备操作见真机清单。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | URL 策略 JUnit 通过 | `GateUrlPolicyTest` 的 8 项测试覆盖 HTTPS、私网 HTTP、拒绝公网明文、目标 Origin、子资源限制及外链分类。外链唤起系统浏览器待真机。 |
| A02 | 待真机 | 当前 ADB 设备数为 0。Android 壳内的配对、冷启授权、WS、相册上传、返回键及撤销见下方清单。 |
| A03 | 沙箱页面与 Web 菜单通过，原生切换待真机 | 两种面板模式的按钮动作和参数正确。Android 桥注入后菜单可调起切服，普通浏览器与桌面壳菜单隐藏该项。书签与 Cookie 跨原生重启的持久性待真机。 |
| A04 | 通过 | APK、JUnit、Capacitor 配置类型检查、Web 五项门禁与 Git 卫生核验均通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `mobile/android` 加载 Android 环境后执行 `./gradlew.bat testDebugUnitTest assembleDebug --no-daemon` | `BUILD SUCCESSFUL`，14 s，132 个任务均命中增量检查。再执行 `:app:testDebugUnitTest --rerun :app:packageDebug --rerun :app:assembleDebug --no-daemon`，18 s 成功，重新执行两个任务。JUnit XML 合计 9 项，8 项策略测试和 1 项示例测试，失败、错误、跳过均为 0。 |
| `aapt2 dump badging`、`dump xmltree` | 包名 `cn.preflite.conflua`，标签 `Conflua`，启动 Activity `cn.preflite.conflua.MainActivity`，版本 `1.0 (1)`，minSdk 26、targetSdk 37、compileSdk 37。图标 `res/mipmap-anydpi-v26/ic_launcher.xml`。权限为 `android.permission.INTERNET`、`android.permission.ACCESS_LOCAL_NETWORK` 和 `cn.preflite.conflua.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`。打包清单已绑定 `networkSecurityConfig`。 |
| APK 实物 | `mobile/android/app/build/outputs/apk/debug/app-debug.apk`，5,331,369 字节，SHA-256 `67c878433e34d0a31845ce023ef174a4c99a566e0b20de333a201da364ee90ff`。包内 `assets/public/index.html` 与 `mobile/www/index.html` 逐字节一致（7,445 字节）。 |
| `mobile` 配置 | 使用本地 `tsc --noEmit --skipLibCheck --target ES2022 --module NodeNext --moduleResolution NodeNext capacitor.config.ts`，退出 0。 |
| `web` 门禁 | `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` 均退出 0。Vitest 77 个文件、609 项通过。Vite 产出 `index-4D9GyLyf.js`，有分块体积提示。 |
| 范围与卫生 | `git diff --check` 通过。与 `12b87e4` 对比，`src/`、`tests/` 的已跟踪与未跟踪差异均为空。`git ls-files` 对 `mobile/` 的 `local.properties`、`.gradle/`、`build/`、keystore 配置及密钥文件匹配数为 0；`git check-ignore -v` 对逐项样例均命中。 |

### 浏览器交互实测

- 用 Playwright 打开实际沙箱页，调用页面原生入口 `showSwitcher` 分别渲染在线和离线状态。点击保存、切换、删除、恢复默认，逐次捕获沙箱发给原生层的导航动作与 `origin`、`label` 参数。两种状态下当前书签的选择和删除按钮都禁用。模拟原生 `showProfiles` 回传后，已删除项从列表消失。在线显示取消并发出 `cancel`，离线显示原因和重试并发出 `retry`。
- 对本次构建的 `web/dist` 使用独立浏览器上下文及本地 API 测试响应。模拟 Android 触屏和 `window.__confluaAndroidShell.openServerSwitcher`，点按菜单后显示 `Switch server`，点按该项后菜单关闭、桥方法调用一次、参数数为 0。普通浏览器及带 `window.pywebview` 的桌面环境均隐藏该项并保留设置、帮助、GitHub 和关于，三种环境的页面异常计数均为 0。

### 真机复验清单

1. 手机与测试 PC 接入同一 Wi-Fi，启用阶段一 LAN Listener，备妥测试 Gate。用 `adb devices -l` 确认设备状态，执行 `adb -s <serial> install -r mobile/android/app/build/outputs/apk/debug/app-debug.apk`。记录设备型号、Android 与系统 WebView 版本、APK 摘要以及本地网络权限结果。
2. 在面板保存测试 PC 的私网 HTTP 地址，确认打开配对页。输入公网 HTTP 应显示校验错误。打开站外 HTTPS 链接应唤起系统浏览器，返回后仍在原工作台。
3. 在 PC 和手机核对同一 6 位码并批准，进入 LAN 工作台。发消息并从另一端观察实时推送，选取相册图片上传并验证另一端可打开。强停后从启动器重开，应恢复所选 LAN 和授权状态。
4. 在工作台菜单打开切服面板后取消，应回到原页面。添加并配对 Gate，往返切换 Gate 与 LAN，核对各自身份及授权。删除非当前书签、恢复默认 Gate，再次冷启，检查书签列表和最近使用的服务器。
5. 停止测试 LAN 或断开网络，确认离线原因、重试、选择其他已存服务器均可用。恢复网络后重试。分别在弹层、具有浏览历史的页面和根页面按系统返回键，记录各层的响应。
6. 打开 LAN 频道事件流，从 PC 撤销该手机的 LAN 授权。确认停止接收推送、返回配对页，冷启仍需审批，切回 Gate 可继续使用原授权。

## Risks and conclusion / 风险与结论

- 本轮独立深度审查（`#16` `S2-R01`，0 Blocker / 0 Major）与独立构建、自动化及浏览器交互验收均通过。`adb devices -l` 未列出真机，A02 和 A01/A03 的原生运行结果留待接入设备后按上方清单补录；未配对页切服快捷按钮、非 IP 主机尾点规范化等不阻塞项记录为后续可选打磨。
