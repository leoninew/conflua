# Conflua Android (Capacitor)

`mobile/` 是独立的 Capacitor 9 Android 外壳工程，与 `web/` 依赖解耦，负责本地「连接管理 / 客户端设置」Hub、WebView 隔离与原生桥接。

## 文档导航

| 主题 | 文档 | 适用场景 |
| --- | --- | --- |
| 原生壳架构与桥接契约 | [android-architecture.md](../docs/guide/android-architecture.md) | 修改原生壳、Local Hub、WebView 隔离或 `window.__confluaAndroidShell` / 返回键适配 |
| 签名、正式包与 CI 发布 | [android-signing-release.md](../docs/guide/android-signing-release.md) | 本地打签名 Release APK、配置 Keystore / GitHub Secrets、验证应用内覆盖升级 |
| ADB 连接、调试与真机验收 | [android-adb.md](../docs/guide/android-adb.md) | USB/无线/模拟器连接、`adb` 安装、端口转发、`logcat` / Chrome DevTools、双模真机验证 |

## 应用标识与双版本隔离

正式版与调试版使用独立包名，可同机并存，SharedPreferences、WebView Profile 与 Android Keystore 身份完全隔离：

| 构建变体 | 包名（`applicationId`） | 桌面显示名 | 默认设备名 | 用途 |
| --- | --- | --- | --- | --- |
| `release` | `cn.preflite.conflua` | `Conflua` | `Conflua Android from <设备名>` | GitHub Release 分发与应用内覆盖升级 |
| `debug` | `cn.preflite.conflua.debug` | `Conflua Debug` | `Conflua Android from <设备名> (Debug)` | 日常 `adb` 开发调试，版本号自动附加 `-debug` 后缀 |

## 工具链前置条件

- Node.js（见仓库根 `.node-version`）与 Corepack / pnpm
- JDK 21（Eclipse Temurin JDK 21）
- Android SDK 37（含 `platforms/android-37.0`、`build-tools/37.0.0`、`platform-tools` / `adb`、`cmdline-tools/latest`）

推荐将本机 Android 工具链与可选签名变量写入对应 profile 的 `.env.<profile>`（默认 `profile=debug` 对应 `.env.debug`，已由 `.gitignore` 忽略，字段模板见 [`.env.example`](../.env.example)）；`make android-test` / `make android-build` / `make android-install` 会自动加载 `.env.<profile>`，且终端显式环境变量优先级更高。不要将本机绝对路径硬编码到 `mobile/android/gradle.properties`，也不要提交 `mobile/android/local.properties`。

如需在 Bash 中手动调用 `gradlew`、`adb` 或 `aapt2`，可显式导出环境变量：

```bash
export JAVA_HOME="<path-to-jdk-21>"
export ANDROID_HOME="<path-to-android-sdk>"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
```

## 常用构建与维护命令

在仓库根目录执行统一 `Makefile` 入口：

```bash
make android-deps                                    # 安装锁定 mobile 依赖
make android-sync                                    # 构建 Local Hub 并同步 Capacitor Android 工程
make android-test                                    # 运行 Android JUnit 单元测试
make android-build                                   # 默认 profile=debug（读取 .env.debug；未配调试密钥时回退 ~/.android/debug.keystore）
make android-build profile=release                   # 读取 .env.release，使用 release jks 构建 Release APK
make android-install serial=<serial>                 # 编译并安装 Debug APK 到指定设备
make android-install profile=release serial=<serial> # 编译并安装 Release APK 到指定设备
```

在 `mobile/` 目录内可用的维护脚本：

```bash
cd mobile
corepack pnpm run typecheck:hub   # 检查 mobile/hub/ 本地 Hub 的 TypeScript 类型
corepack pnpm run build:hub       # 用 esbuild 将 mobile/hub/ 打包为单文件 mobile/www/index.html
corepack pnpm run cap:copy        # 先 build:hub，再复制 mobile/www/ 与 capacitor.config.ts 到 android/
corepack pnpm run cap:sync        # 先 build:hub，再同步 Web 资源与原生插件依赖
corepack pnpm run cap:doctor      # 检查 Capacitor Android 环境状态
```

### 代理构建与产物校验

首次拉取 Gradle Wrapper 或 Maven 依赖需要代理（如 `http://127.0.0.1:7890`）时，通过 `ANDROID_GRADLE_FLAGS` 或直接传 Gradle JVM 参数：

```bash
export HTTP_PROXY="http://127.0.0.1:7890"
export HTTPS_PROXY="http://127.0.0.1:7890"
make android-build ANDROID_GRADLE_FLAGS="-Dhttp.proxyHost=127.0.0.1 -Dhttp.proxyPort=7890 -Dhttps.proxyHost=127.0.0.1 -Dhttps.proxyPort=7890"
```

APK 产出路径：

- Debug：`mobile/android/app/build/outputs/apk/debug/app-debug.apk`
- Release：`mobile/android/app/build/outputs/apk/release/app-release.apk`

使用 `aapt2` 核验包名、显示名与 SDK 版本：

```bash
"$ANDROID_HOME/build-tools/37.0.0/aapt2" dump badging mobile/android/app/build/outputs/apk/debug/app-debug.apk \
  | grep -E "package:|application-label:|sdkVersion:|targetSdkVersion:"
```
