# Task / 子任务 T03：android-dual-mode-verification

最后修改时间: 2026-12-07 11:12:03

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-android-dual-mode-access.md`、`docs/plan/20261207-android-dual-mode-access.md`（T03，方案修订 `r1`）
- 交付与验收：独立审查阶段 2（T01/T02）全量变更，执行 Gradle 单测与 Debug APK 构建、`aapt2` 核验、`web` 回归，并输出 Android 双模（Gate + LAN）真机实测验收清单与记录（对应 `A01`–`A04`）。
- 工作范围与直接依赖：
  - **直接前置**：`T01`、`T02`（以及阶段 1 `20261207-lan-direct-access` 合流基线）。
  - **可写范围**：`docs/verification/20261207-android-dual-mode-access.md` 与本任务文档。
  - **禁止修改**：`src/**`、`gate/**`、`.env.dev`。
- 技术方案与检查：
  1. 静态与构建验收：
     - `. D:\ProgramFiles\Android\use-android-env.ps1` 后执行 `.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon`；
     - `aapt2 dump badging` 核验包名、权限、SDK 版本与图标无回归；
     - `web/` 下 `format`、`lint`、`typecheck`、`test`、`build` 与 `git diff --check`。
  2. 真机/模拟双模实测清单核对：
     - 验证输入公网 `http://example.com` 被拒绝、输入私网 `http://<LAN_IP>:9082` 通过并自动加载配对页；
     - 验证在 Gate 与 LAN 之间通过菜单「切换服务器」往返切换，双方 Cookie 独立持久不互踢；
     - 验证 LAN 撤销后 Android 壳立刻退回配对页，且离线页重试/切服与系统分层返回键正常。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S2-T03-01`｜执行者：`测试（0SEZM448C01S0）`｜频道任务 `#12`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@12b87e4`，前置依赖 T01、T02
- 回报位置与渠道：更新本文件与 `docs/verification/20261207-android-dual-mode-access.md` 并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 接收记录：测试于 2026-12-07 11:06 接收频道 `#44` 分配，任务 `#12` 进入 `in_progress`，工作区 HEAD 为 `12b87e4`。

## Progress and submission / 进展与交付

- 本轮独立验收完成。App JUnit 与 APK 打包经强制重跑通过，JUnit 9 项、Vitest 609 项通过。APK 包名 `cn.preflite.conflua`，minSdk 26、targetSdk 37，包内面板与实际测试页面逐字节一致。
- 已从真实 Chrome 操作在线与离线沙箱，核对保存、切换、删除、恢复、取消和重试动作。在 `web/dist` 实测 Android 桥零参数调用一次，普通浏览器及桌面壳隐藏切服菜单。
- `docs/verification/20261207-android-dual-mode-access.md` 记录 APK 摘要、权限、命令、交互结果与六步真机复验清单。`adb devices -l` 仅返回表头，Android 冷启 Cookie、原生书签、系统返回、相册、真机配对与撤销待设备实测。
