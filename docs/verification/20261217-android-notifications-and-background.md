# Verification / 验收报告：android-notifications-and-background

最后修改时间: 2026-12-17 17:18:00

## Verdict / 验收结论

**Accepted**

## Links / 关联文档

- Intent: [20261217-android-notifications-and-background.md](../intent/20261217-android-notifications-and-background.md)
- Plan: [20261217-android-notifications-and-background.md](../plan/20261217-android-notifications-and-background.md)
- Tasks: `UX5-T01`–`UX5-T04`（全部 `done`，零 Lead 直接改码）

## Acceptance criteria checklist / 验收标准逐项核对

| 编号 | 验收标准 | 结果 | 证据 |
| --- | --- | --- | --- |
| A01 | Android 13+ 开启通知提醒时发起运行期权限申请，拒绝后清晰提示且不影响其他功能 | 通过 | `AndroidManifest.xml` 声明 `POST_NOTIFICATIONS`；`MainActivity` 动态申请并派发 `conflua-android-notification-permission`；`capacitorShellNotifications.ts` + `messageAlerts.ts` 自动委托原生权限状态，使 `AlertSettingsCard.vue` 原生支持 Android 权限申请与拒权提示 |
| A02 | App 切后台收到 Agent 新回复后弹出原生通知，点击安全校验目标设备与路径并直达对应频道/消息 | 通过 | `AndroidNotificationHelper.java` 建双通知渠道并清洗截断载荷、按 `channelId` 归并通知 ID；`MainActivity` 追踪前后台态，冷/热启动（`onNewIntent`）均经 `DeviceTargetRoutePolicy.sanitizeTargetEntryPath`（新增 `/channel/<id>` 与 `?seq=<posInt>` 严格白名单）直达目标设备与消息（同设备优先 `window.__confluaNavigateTargetPath` 无重载切换） |
| A03 | 可选前台保活服务默认关闭（D01），按设置启停且停止后正确释放资源、符合 Android 14+/15+/37 合规 | 通过 | `ClientPreferencesStore` / `ServerProfiles` 新增 `backgroundKeepAlive` 默认 `false`；Local Hub 设置页默认关闭开关；`ConnectionKeepAliveService` 声明 `exported="false"` + `foregroundServiceType="dataSync"`、使用 `ServiceCompat.startForeground` 并重写 `onTimeout` 防止超时崩溃，通知栏「停止」按钮立即停服清通知并落盘 `false` |
| A04 | Android 单元测试/编译、Web 全量门禁与生产构建及中英文帮助文档同步通过 | 通过 | 见下方独立全量门禁实测证据；4 篇中英文帮助文档（`multi-device/mobile.md`、`reference/settings-updates.md` 及 `en/` 版本）同步完成 |

## Independent verification commands / 独立全量门禁实测

### Web 全量门禁与生产构建
- `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 errors）**
- `pnpm --dir web lint`（`eslint .`）：**通过（0 errors, 0 warnings）**
- `pnpm --dir web format`（`prettier --check .`）：**All matched files use Prettier code style!**
- `pnpm --dir web test`（`vitest run`）：**164 test files / 1069 tests passed**
- `pnpm --dir web build`（`vue-tsc --build && vite build --mode prod`）：**built in 14.56s**

### Mobile Hub 与 Android 无缓存全量编译与单测
- `pnpm --dir mobile typecheck:hub`（`tsc -p hub/tsconfig.json --noEmit`）：**通过（0 errors）**
- `uv run --locked --no-sync python scripts/android_run.py test --profile dev --gradle-flags=--rerun-tasks`：**BUILD SUCCESSFUL in 54s**（40/40 任务无缓存执行，含 `:app:compileDebugJavaWithJavac` 与 15 套 JUnit 测试套件 / 92 用例全通过）
- `git diff --check`：**通过（exit code 0）**
