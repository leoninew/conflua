# Verification / 验证：device-identity-and-pairing

最后修改时间: 2026-12-12 21:58:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：对照 `docs/intent/20261212-device-identity-and-pairing.md`（`Accepted`）与 `docs/plan/20261212-device-identity-and-pairing.md`（`rev1`，`Accepted`）完成全栈交付：
  1. **PC 独立设备档案与跨通道设备级配对**（`T1`–`T8`）：`~/.conflua/device.json` 唯一真源、ECDSA P-256 密钥基础设施、`remote_trusted_devices` 设备信任表、LAN/Gate 挑战-响应无感换证、全通道联动撤销、Android Keystore `DeviceIdentityStore` 与 `ShellActions` v6、Web 聚合授权管理与无感换证守卫，并按“不做兼容适配”要求彻底清除旧迁移与旧版本分叉及修复 3 处安全/逻辑缺陷；
  2. **全仓设备术语统一（方案 B，`T9`–`T13`、`T15`–`T18`）**：四端全量将 `instanceId`/`instance_id`/`InstanceID` → `serverDeviceId`/`server_device_id`/`ServerDeviceID`、`?instance=` → `?device=`、`X-Conflua-Instance` → `X-Conflua-Device`、`instanceSecret`/`hasInstanceSecret` → `deviceSecret`/`hasDeviceSecret`，错误码统一为 `device_not_found`、`device_offline`、`invalid_device_routing`、`missing_server_device_id`、`peer_device_changed`；全仓全局检索仅存 macOS `shell_env.py` 的 `LaunchInstanceID`，零业务残留；
  3. **顺手体验与格式收口**：
     - 统一本地 `preferences.json` 与 `runtime.json` 写入为 `indent=2` + 末尾 `\n`（与 `device.json` 一致）；
     - `T14`：精简移动端本地「设置 → 关于」（`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` 字节同步）在 `status === "available"` 时的冗余展示，移除 `#about-update-pill`、`releaseNotes` 与重复的「检查更新」按钮，底部仅保留简洁一行 `发现新版本 xxxx` + `下载更新`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `DeviceIdentityStore` 独立读写 `~/.conflua/device.json`（dev 为 `data/device.json`，POSIX `0600`，`os.replace` 原子写入），保存 `deviceId`、`deviceSecret` 与 ECDSA P-256 密钥对；`StoredRemoteAccessPreferences` 已移除设备身份字段，删除/重置 `preferences.json` 不影响设备身份与既有授权。 |
| A02 | 通过 | 四端对齐 `conflua-device-pair-v1` 域分离签名与 `±300s` 时间窗；批准后持久化至 `remote_trusted_devices` 并绑定 `client_device_id`；纯 H5 浏览器无私钥仍可单通道配对。 |
| A03 | 通过 | `RemotePeerService` 强制注入本机 `DeviceIdentityStore`，`test_device_trust_and_exchange.py` 与 `test_peer_service.py` 验证 PC A ↔ PC B 在 LAN/Gate 任一通道配对后切另一通道自动无感换证进入 `authorized`，遇到 `409 peer_device_changed` 正常阻断。 |
| A04 | 通过 | `DeviceIdentityStore.java`（6/6）+ `MainActivity.ShellActions` v6 + `capacitorShell.ts` + `pairingApi.ts` + `remoteGuard.test.ts`（20/20）打通 Android 无感换证、防重入缓存与失败静默回退常规配对；不暴露私钥亦无任意字节签名接口。 |
| A05 | 通过 | LAN 与 Gate 会话 Token 严格按 `access_mode` 隔离，`tunnel.py` 强制仅收 `accessMode=="gate"`，LAN 与 Gate 换证端点均启用 IP 限流，30s 一次性 challenge 用后即毁；`revoke_grant` 联动撤销整台设备全部通道并实时断流。 |
| A06 | 通过 | `remoteAuthGrants.ts` + `RemoteAuthSettingsCard.vue` 按 `clientDeviceId` 聚合同一设备多通道授权并一键全通道撤销；纯浏览器记录逐条展示。 |
| A07 | 通过 | 全局命名审计零遗留，四端独立全量门禁与 `git diff --check` 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 全局命名审计 `rg -n "instanceId\|instance_id\|InstanceID\|X-Conflua-Instance\|instanceSecret\|instance_secret\|hasInstanceSecret\|has_instance_secret\|instance_not_found\|instance_offline\|invalid_instance_routing\|missing_instance_id\|peer_instance_changed\|\?instance=" src tests gate web/src web/tests web/scripts mobile/www mobile/android/app/src help` | 通过：仅命中 `src/conflua/bootstrap/shell_env.py:57` 的 macOS 系统环境变量 `"LaunchInstanceID"`，全仓四端零业务残留 |
| `.\.venv\Scripts\pytest.exe tests/unit --ignore=tests/unit/bootstrap/test_shell_env.py` | 通过：`1025 passed in 15.92s`（`test_shell_env.py` 3 项为 Windows 既有 macOS `:` 分隔符用例） |
| `.\.venv\Scripts\pytest.exe tests/thread` | 通过：`13 passed in 1.54s` |
| `.\.venv\Scripts\mypy.exe src tests` | 通过：`Success: no issues found in 429 source files` |
| `.\.venv\Scripts\ruff.exe check .` & `ruff format --check .` | 通过：`All checks passed!` / `960 files already formatted` |
| `gate/`: `go test -count=1 ./...` & `go vet ./...` | 通过：全部 8 个包通过，`go vet` 0 告警（Windows PATH 默认 Cygwin gcc 无法开启 `-race`） |
| `pnpm --dir web typecheck` / `lint` / `format` / `test` | 通过：`vue-tsc` 0 errors、`eslint` 0 errors、`prettier` 全匹配、`vitest` 98 files / 757 tests passed |
| `mobile/android/`: `.\gradlew.bat testDebugUnitTest --rerun-tasks assembleDebug` | 通过：`BUILD SUCCESSFUL`（132 tasks，11 测试套 61 用例通过，双份 `index.html` SHA-256 一致，Debug APK 构建成功） |
| `git diff --check` | 通过（退出码 0） |

## Risks and conclusion / 风险与结论

- **验收结论**：`T1`–`T18` 全部落实并通过独立复审与四端全量门禁，按用户确认（`messageSeq: 47, 62`）分 2 批执行本地 `git commit`（不自动推送）。
- **需人工真机复测与发版提醒**：
  1. 公网 Gate（`conflua.preflite.cn`）需同步升级新版二进制以匹配 `?device=`、`X-Conflua-Device`、`serverDeviceId`、`deviceSecret` 与新错误码；
  2. 旧 `~/.conflua/preferences.json` 中若有旧 `remoteAccess.instanceId` / `instanceSecret`，或旧 `remote_access.db` / 旧 `device.json`，升级新版前需清理重建；
  3. 建议安装刚构建的 Debug APK（`mobile/android/app/build/outputs/apk/debug/app-debug.apk`）完成 Android Keystore 真机无感换证与「设置 → 关于」单行更新提示冒烟。
