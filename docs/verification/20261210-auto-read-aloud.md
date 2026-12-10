# Verification / 验证：auto-read-aloud

最后修改时间: 2026-12-10 18:33:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261210-auto-read-aloud.md` 与 `docs/plan/20261210-auto-read-aloud.md` 核验全部改动：仅涉及 `web/`、`mobile/` 与 `docs/{intent,plan,verification}/20261210-auto-read-aloud.md`，未触碰 `src/`、`gate/` 与根目录 `tests/`，工作区基线为 `develop@ec4cce8`，无范围偏差。
- 频道任务 `T18`（ID: `0SG25K76R016Z`）已完成全部 Web + Android 实施、单测与构建验证并标记为 `done`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 新增 `AutoReadSettingsCard.vue`（基于 `SettingsCard` + `AppCheckbox`）接入 PC `SettingsPage.vue`（常规分组 `#settings-auto-read`）与移动端 `ClientSettingsPage.vue`（`#client-settings-auto-read`）；默认 `autoReadEnabled === false`，持久化于客户端本地 `conflua:client:auto-read-aloud`，关闭立即停止播报；`speechPlayback.test.ts`、`cacheKeys.test.ts`、`settingsNavigation.test.ts`、`ClientSettingsPage.test.ts` 均实测通过。 |
| A02 | 通过 | `MessageTimeline.vue` 已彻底移除 `.message-details`（`<AppIcon name="info" />`）及废弃的 `detailsOpen`/`viewDetails` 接线；当 `autoReadEnabled` 关闭时不渲染 `.message-speak`，开启后渲染 `<AppIcon name="volume" />` 喇叭按钮支持点击播放/停止，朗读中附带 `.is-speaking` / `.is-active` 保持高亮可见；`MessageTimeline.test.ts` SSR 断言通过。 |
| A03 | 通过 | `RoomPage.vue` 仅在 `startEvents` 收到 `seq > previousSeq` 的智能体新消息（`member.kind === "agent"`），且 `autoReadEnabled && active && activeMainTab === "chat" && !isArchivedChannel && document.visibilityState === "visible"` 时按 `seq` 串行入队朗读；`speechText.ts` 清洗代码块/Markdown/URL 并分句（首次测试捕获 URL 正则误吞中文句号与列表内引用前缀并已修正复验）；切换项目/频道或离开聊天室（`pauseReads`）立即调用 `stopSpeech()`。 |
| A04 | 通过 | 新增 `AndroidSpeechBridge.java`（懒加载 `android.speech.tts.TextToSpeech`）与 `AndroidSpeechBridgeTest.java`，`MainActivity.java` 暴露 `speakText` / `stopSpeaking` 并在 `onDestroy` 释放，`AndroidManifest.xml` 添加 `TTS_SERVICE` `<queries>`，`capacitorShell.ts` 与 `speechPlayback.ts` 完成桥接与 `conflua-tts-state` 状态订阅，`mobile/README.md` 已同步。 |
| A05 | 通过 | Web 全量类型检查、零告警 ESLint、Prettier、101 文件 / 736 单测、`pnpm build`，以及 Android `testDebugUnitTest` + `assembleDebug` + `aapt2` 核验全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（无空白/格式问题） |
| `web/`: `corepack pnpm run typecheck` | 通过（0 errors） |
| `web/`: `corepack pnpm exec eslint . --max-warnings=0` | 通过（0 errors, 0 warnings） |
| `web/`: `corepack pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `web/`: `corepack pnpm run test` | 通过（**101 passed / 101 files，736 passed / 736 tests**；初测发现 `speechText.ts` URL 正则吞中文句号与列表引用顺序问题，修复后全量复验通过） |
| `web/`: `corepack pnpm build` | 通过（`web/dist` 已刷新） |
| `mobile/android/`: `.\gradlew.bat testDebugUnitTest assembleDebug` | 通过（`BUILD SUCCESSFUL in 8s`，含新增 `AndroidSpeechBridgeTest`；`aapt2` 核验 `versionName='0.139.0'`、`versionCode='139000'`；`local.properties exists: False`） |

## Risks and conclusion / 风险与结论

- **剩余风险**：真实设备听感与可用性仍依赖目标设备系统 TTS 引擎（部分国产 Android ROM 需确保系统已启用中文语音合成引擎；浏览器自动播放策略要求页面已有交互手势，勾选设置或点击喇叭均满足）。
- **结论**：全部验收标准 `A01`–`A05` 满足，可交付用户验收并按用户授权执行 Git 提交与推送。
