# Android 签名、正式包构建与 CI 发布指南

本文档说明 Conflua Android 签名密钥管理、本地签名构建、GitHub Actions 自动发布以及应用内覆盖升级验证。完整发版流程见 [releases.md](./releases.md)，基础工具链见 [mobile/README.md](../../mobile/README.md)。

> **安全边界**：严禁将任何 `.jks` / `.keystore` 文件或 `mobile/android/keystore.properties` 提交到 Git。仓库根目录 `.gitignore` 已忽略 `/data/`、`*.jks`、`*.keystore` 与 `mobile/android/keystore.properties`；本机副本建议放在已忽略的 `data/` 目录并另行离线备份。

## 1. 生成签名 Keystore

仅需执行一次并做好离线备份（后续正式版覆盖升级必须使用同一签名证书；更换签名密钥后，已安装正式版的设备首次升级必须先卸载旧版）：

```bash
"$JAVA_HOME/bin/keytool" -genkeypair -v \
  -keystore data/conflua-release.jks \
  -storetype PKCS12 \
  -keyalg RSA -keysize 2048 -validity 10000 \
  -alias conflua-release \
  -dname "CN=Conflua, O=Preflite, C=CN"
```

查看证书指纹（SHA-1 / SHA-256）与有效期：

```bash
"$JAVA_HOME/bin/keytool" -list -v \
  -keystore data/conflua-release.jks \
  -alias conflua-release
```

## 2. 本地按 Profile 签名构建（Debug / Release）

`mobile/android/app/build.gradle` 支持通过 `mobile/android/keystore.properties` 或环境变量注入签名（`keystore.properties` 优先级高于环境变量）；`make android-build` / `make android-install` 会通过 `scripts/android_run.py` 按 `profile=<profile>` 自动读取仓库根 `.env.<profile>` 中的工具链与签名变量（终端显式环境变量优先级更高）：

- **`profile=debug`（默认）**：构建 Debug APK（`app-debug.apk`），读取 `.env.debug`。仅当未配置自定义 debug keystore 变量时，回退至 Android Gradle Plugin 默认的用户目录 `~/.android/debug.keystore`；若显式配置了 keystore 路径或部分变量，须全部齐全且文件存在（相对路径按仓库根解析，不扫描 `~/.conflua/data/`），否则立即报错。
- **`profile=release`**：构建 Release APK（`app-release.apk`），读取 `.env.release`。需显式配置 `CONFLUA_ANDROID_KEYSTORE_PATH/PASSWORD/KEY_ALIAS/KEY_PASSWORD`（相对仓库根或绝对路径，不扫描 `~/.conflua/data/` 与 `~/.android/`）；完全未配置且未开启 `CONFLUA_ANDROID_REQUIRE_SIGNED=1` 时本地允许回退为未签名 Release APK（如存在 `mobile/android/keystore.properties` 则使用该文件）；配置不完整或文件缺失时立即 Fail-Fast。

> GitHub Actions 工作流（`.github/workflows/build-android.yml`）直接调用 `./gradlew` 并通过 Secrets 注入 `CONFLUA_ANDROID_KEYSTORE_*`，不受本地 `.env.<profile>` 与自定义 Debug 签名回退逻辑影响。

### 方式 A：按 `.env.debug` / `.env.release` 配置（推荐，配合 `Makefile` 使用）

按 [`.env.example`](../../.env.example) 在 `.env.debug` 配置 Debug 签名、在 `.env.release` 配置 Release 签名后直接构建或安装：

```bash
make android-build                                # 默认 profile=debug（未配自定义 debug 密钥时回退 AGP 默认 ~/.android/debug.keystore）
make android-install serial=<serial>              # 编译并安装 Debug APK
make android-build profile=release                # 读取 .env.release，使用 release jks 构建 Release APK
make android-install profile=release serial=<serial>
```

### 方式 B：终端临时环境变量（适合 CI 或单次覆盖）

```bash
export CONFLUA_ANDROID_KEYSTORE_PATH="data/conflua-release.jks"
export CONFLUA_ANDROID_KEYSTORE_PASSWORD="<keystore-password>"
export CONFLUA_ANDROID_KEY_ALIAS="conflua-release"
export CONFLUA_ANDROID_KEY_PASSWORD="<key-password>"

make android-build profile=release
```

### 方式 C：本地 `mobile/android/keystore.properties`（已忽略）

复制 `mobile/android/keystore.properties.example` 为 `mobile/android/keystore.properties` 并填写（路径相对于 `mobile/android/app/`，或写绝对路径）：

```properties
storeFile=../../../data/conflua-release.jks
storePassword=<keystore-password>
keyAlias=conflua-release
keyPassword=<key-password>
```

产出路径：`mobile/android/app/build/outputs/apk/release/app-release.apk`（包名 `cn.preflite.conflua`，显示名 `Conflua`）。

### 使用 `apksigner` 校验或重签 APK

```bash
APKSIGNER="$ANDROID_HOME/build-tools/37.0.0/apksigner"

# 校验签名
"$APKSIGNER" verify --verbose mobile/android/app/build/outputs/apk/release/app-release.apk

# 如需用独立调试密钥（如 data/conflua-debug.jks）对 Debug APK 重签
"$APKSIGNER" sign \
  --ks data/conflua-debug.jks \
  --ks-key-alias conflua-debug \
  --ks-pass "pass:<debug-password>" \
  --key-pass "pass:<debug-password>" \
  --out mobile/android/app/build/outputs/apk/debug/app-debug-signed.apk \
  mobile/android/app/build/outputs/apk/debug/app-debug.apk
```

## 3. GitHub Actions 自动构建与 Secrets 配置

[.github/workflows/build-android.yml](../../.github/workflows/build-android.yml) 的触发与产物行为：

- **推送 `develop` 或不填 `tag` 手动触发**：运行 Android 单元测试、构建并上传 Debug APK Artifact，同时**强制要求 4 个 Keystore Secrets 齐全**（缺失立即 Fail-Fast），构建并校验签名 Release APK Artifact（不创建 GitHub Release）。
- **推送 `v*` Tag 或填写 `tag` 手动触发**：按 Tag 计算 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE`（`max(1, major*1000000 + minor*1000 + patch)`）；强制校验 4 个 Keystore Secrets 齐全，构建签名 `conflua-<version>-android.apk`、执行 `apksigner verify` 并生成 `.sha256`，以 `--clobber` 上传至对应 GitHub Release（不存在时创建为 Draft，已存在时覆盖同名资产）。

### 写入或轮换 GitHub Repository Secrets

| Secret 名称 | 说明 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Keystore 文件的单行 Base64 字符串（无换行） |
| `ANDROID_KEYSTORE_PASSWORD` | Keystore 密码（`-storepass`） |
| `ANDROID_KEY_ALIAS` | 密钥别名（例如 `conflua-release`） |
| `ANDROID_KEY_PASSWORD` | Key 密码（PKCS12 通常与 Keystore 密码相同） |

在 Bash / Git Bash 中通过 `gh` 写入（优先走 stdin，避免密码落入进程参数或命令历史）：

```bash
base64 -w 0 data/conflua-release.jks | gh secret set ANDROID_KEYSTORE_BASE64
gh secret set ANDROID_KEYSTORE_PASSWORD
gh secret set ANDROID_KEY_ALIAS --body "conflua-release"
gh secret set ANDROID_KEY_PASSWORD
```

轮换 Secrets 后，可直接触发工作流按已有 Tag 重新签发并覆盖 Release 中的 Android 制品：

```bash
gh workflow run build-android.yml -f tag=v0.192.4
```

## 4. 验证 GitHub Release 应用内覆盖升级

Android 原地升级要求**同包名（`cn.preflite.conflua`）+ 同签名证书 + 更高 `versionCode`**，Debug 包（`cn.preflite.conflua.debug`）仅能验证版本发现与下载校验，无法直接覆盖为正式包。

在保留手机 `Conflua Debug` 的同时，为正式包注入一个低于最新 Release 的版本号编译并安装（需先配置好上述正式签名）：

```bash
CONFLUA_ANDROID_VERSION_NAME=0.1.0 CONFLUA_ANDROID_VERSION_CODE=1000 \
  make android-install profile=release serial=<serial>
```

安装后打开手机上的 **Conflua**（正式版），进入「客户端设置 → 关于」，即可端到端验证检查更新、下载、SHA-256 / 包名 / `versionCode` 校验以及拉起系统安装器覆盖升级。
