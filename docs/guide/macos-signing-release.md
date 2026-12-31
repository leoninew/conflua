# macOS 签名、临时钥匙串构建与 CI 发布指南

本文档说明 Conflua macOS 固定代码签名证书管理、本地 `.env.release` / 环境变量签名构建、GitHub Actions 自动签发、自用 Mac 信任验证以及未来切换到 Apple Developer ID 的路径。完整发版流程见 [releases.md](./releases.md)，macOS 外壳与构建说明见 [macos-desktop.md](./macos-desktop.md)。

> **安全边界**：严禁将任何 `.p12` / `.pfx` 私钥证书或 `.env.release` 提交到 Git。仓库根目录 `.gitignore` 已忽略 `/data/`、`*.p12`、`*.pfx` 与 `.env.*`。建议将证书主备份保存于离线加密存储，仅将本机构建副本放在已忽略的仓库 `data/` 目录（或显式指定绝对路径），不要混放进运行态数据目录 `~/.conflua/data/`。

## 1. 生成固定自签名代码签名证书（10 年期）

在尚无 Apple Developer 账号时，使用一张固定的自签名 **Code Signing** 证书（搭配固定的 Bundle ID `io.github.leoninew.conflua`）即可让已信任该证书公钥 `.cer` 的自用 Mac 在重建或覆盖升级 `Conflua.app` 时保留 TCC 隐私授权（辅助功能、自动化、目录访问等）。

> **连续性提示**：证书只需生成一次并长期复用。一旦开始使用某张证书签发，不要随意重建替换；更换证书后，所有已授权 Mac 的 TCC 授权记录都需要重新确认。

### 方式 A：通过 macOS「钥匙串访问」创建（推荐）

1. 打开 **钥匙串访问**，菜单栏选择 **钥匙串访问 → 证书助理 → 创建证书…**。
2. 填写：
   - **名称**：例如 `Conflua Local Codesign`
   - **身份类型**：**自签名根证书**
   - **证书类型**：**代码签名**
   - 勾选 **让我覆盖这些默认值**。
3. 在「证书信息」将 **有效期（天数）** 改为 `3650`（10 年），其余默认步骤连续点击「继续」完成创建（保存在「登录」钥匙串）。
4. 导出两个文件：
   - **私钥归档（`.p12`，仅用于本机/CI 签名与离线备份）**：同时展开该证书条目，右键证书（带下级私钥）→ **导出** → 选择「个人信息交换 (.p12)」，保存为 `data/conflua-macos-codesign.p12` 并设置强导出密码。
   - **公钥证书（`.cer`，用于分发给其他自用 Mac 信任）**：右键该证书 → **导出** → 选择「证书 (.cer)」，不含私钥。

### 方式 B：通过 OpenSSL 命令行生成（备选，含 OpenSSL 3 避坑）

若需要在脚本环境中生成，确保证书包含 `codeSigning` 扩展用途。使用 OpenSSL 3 导出 `.p12` 时**必须加 `-legacy`**（采用 macOS `security import` 兼容的传统加密算法，避免导出文件在导入临时钥匙串时报密码或 MAC 校验错误）：

```bash
mkdir -p data

cat > /tmp/conflua-codesign.cnf <<'EOF'
[req]
distinguished_name = dn
x509_extensions = v3_ext
prompt = no

[dn]
CN = Conflua Local Codesign

[v3_ext]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = codeSigning
subjectKeyIdentifier = hash
EOF

openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days 3650 \
  -config /tmp/conflua-codesign.cnf \
  -keyout /tmp/conflua-codesign.key \
  -out data/conflua-macos-codesign.cer

# OpenSSL 3 需显式加 -legacy 以兼容 macOS security import；OpenSSL 1.1.x 可省略该参数
openssl pkcs12 -export -legacy \
  -inkey /tmp/conflua-codesign.key \
  -in data/conflua-macos-codesign.cer \
  -name "Conflua Local Codesign" \
  -out data/conflua-macos-codesign.p12

rm -f /tmp/conflua-codesign.key /tmp/conflua-codesign.cnf
chmod 600 data/conflua-macos-codesign.p12
```

查看证书 SHA-1 指纹（推荐填入 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `MACOS_CODESIGN_IDENTITY`）：

```bash
openssl x509 -noout -fingerprint -sha1 -inform DER -in data/conflua-macos-codesign.cer 2>/dev/null \
  || openssl x509 -noout -fingerprint -sha1 -in data/conflua-macos-codesign.cer
# 去掉冒号即为 40 位十六进制 SHA-1 指纹
```

## 2. 本地签名打包与校验

`scripts/desktop_build.py` 与 `scripts/desktop_restart.py` 统一读取以下环境变量（优先级：**终端环境变量 > 仓库根 `.env.release`**）。这些签名专用环境变量不会被 Rust 运行时配置加载（`crates/conflua-domain/src/config.rs`、`conflua-server` 与 `conflua-desktop-runtime` 仅读取已知运行时配置键）消费或拒收，写入 `.env.release` 不影响应用运行。

| 变量名 | 默认行为与说明 |
| --- | --- |
| `CONFLUA_MACOS_SIGNING_P12_PATH` | `.p12` 证书显式路径（相对仓库根或绝对路径）；不做 `~/.conflua/data/` 或隐式 `data/` 自动扫描；显式设置但文件不存在时立即报错 |
| `CONFLUA_MACOS_SIGNING_P12_PASSWORD` | `.p12` 导入口令（与 `.p12` 配对，缺失时立即报错；日志与异常中绝不回显） |
| `CONFLUA_MACOS_CODESIGN_IDENTITY` | 可选，推荐 40 位 SHA-1 指纹或证书 CN；`.p12` 仅含一张代码签名证书时可自动提取；未提供 `.p12` 时回退从本机钥匙串按该身份签名 |
| `CONFLUA_MACOS_REQUIRE_SIGNED` | 设为 `1`/`true`/`yes` 时开启严格门禁：缺证、导入失败或最终产物非证书锚定签名立即中止 |
| `CONFLUA_MACOS_HARDENED_RUNTIME` | 留空时：身份以 `Developer ID Application:` 开头自动开启，自签名证书默认关闭（并使用 `--timestamp=none`） |
| `CONFLUA_MACOS_ENTITLEMENTS_FILE` | 开启 Hardened Runtime 时默认使用 `packaging/macos/entitlements.plist` |

无证书且未开启 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 时，构建脚本统一执行规范 `ad-hoc` 签名（显式 `--identifier io.github.leoninew.conflua`）。

### 签名执行方式

使用 `.p12` 时，`scripts/desktop_build.py` 在临时目录创建随机口令一次性钥匙串，执行 `security import`、`security set-key-partition-list -S apple-tool:,apple:,codesign:` 与 `security find-identity -p codesigning`（**不带 `-v`**，避免未信任自签证书被误判过滤），再以 `codesign --keychain <tmp>` **由内而外**签名（嵌套 Mach-O 与嵌套 bundle → `Contents/Resources/backend/conflua-cli` → `Contents/MacOS/conflua` → 外层 `Conflua.app`），并在 `finally` 块销毁临时钥匙串。

### 方式 A：写入 `.env.release`（推荐）

参考 [`.env.example`](../../.env.example) 在仓库根 `.env.release` 添加：

```dotenv
CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12
CONFLUA_MACOS_SIGNING_P12_PASSWORD=<p12-export-password>
# 可选：多证书或需严格锁定身份时指定 40 位 SHA-1 指纹
# CONFLUA_MACOS_CODESIGN_IDENTITY=<40-char-sha1>
# CONFLUA_MACOS_REQUIRE_SIGNED=1
```

随后直接执行构建或重启（日志仅打印脱敏后的签名模式摘要，不输出密码）：

```bash
make desktop-build
make desktop-build restart=1
make desktop-smoke
```

### 方式 B：终端临时环境变量

```bash
CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12 \
CONFLUA_MACOS_SIGNING_P12_PASSWORD="<p12-export-password>" \
CONFLUA_MACOS_REQUIRE_SIGNED=1 \
  make desktop-build
```

### 手动核验签名与 Designated Requirement

`validate_package()` 会在构建与冒烟阶段自动执行以下校验，也可手工复核：

```bash
# 1. 严格完整性校验
codesign --verify --deep --strict --verbose=2 dist/Conflua.app

# 2. 检查 Signature 与 Designated Requirement (DR)
codesign -dv --requirements - dist/Conflua.app
```

固定证书模式下，输出必须**不包含** `Signature=adhoc`，且 `designated =>` 同时锚定 `identifier "io.github.leoninew.conflua"` 与 `certificate`（而不是仅包含 `cdhash`）。

## 3. GitHub Actions CI 自动签名与 Secrets 配置

[.github/workflows/build-desktop.yml](../../.github/workflows/build-desktop.yml) 的 `build-macos-tauri` job（`amd64` 与 `arm64` 矩阵）在所有分支、PR 与 tag 构建中**强制要求**配置固定签名 Secrets（不做 `ad-hoc` 回退，配置缺失立即暴露）：

- **Secrets 校验与注入**：缺少 `MACOS_SIGNING_CERT_P12_BASE64` 或 `MACOS_SIGNING_CERT_PASSWORD` 时直接失败；校验通过后将 `MACOS_SIGNING_CERT_P12_BASE64` 解码到 `$RUNNER_TEMP/conflua-macos-codesign.p12`（`chmod 600`），仅把 `CONFLUA_MACOS_SIGNING_P12_PATH` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1` 写入 `$GITHUB_ENV`；密码与身份仅在 build / smoke 步骤的 `env:` 中注入，严禁写入 `$GITHUB_ENV` 或打印日志；任务末尾通过 `if: always()` 删除 `$RUNNER_TEMP/conflua-macos-codesign.p12`。

### GitHub Repository Secrets

| Secret 名称 | 必填（开启 CI 签名） | 说明 |
| --- | --- | --- |
| `MACOS_SIGNING_CERT_P12_BASE64` | 是 | `.p12` 文件的单行 Base64 字符串（不含换行符） |
| `MACOS_SIGNING_CERT_PASSWORD` | 是 | `.p12` 导入口令 |
| `MACOS_CODESIGN_IDENTITY` | 否 | 签名身份（推荐 40 位 SHA-1 指纹；`.p12` 单证书时可留空自动提取） |

使用 `gh` 通过 stdin 写入（避免密码进入命令历史或进程参数）：

```bash
# macOS (BSD base64 无 -w 参数，统一使用 tr -d '\r\n')
base64 -i data/conflua-macos-codesign.p12 | tr -d '\r\n' | gh secret set MACOS_SIGNING_CERT_P12_BASE64

# Linux (GNU base64)
# base64 -w 0 data/conflua-macos-codesign.p12 | gh secret set MACOS_SIGNING_CERT_P12_BASE64

gh secret set MACOS_SIGNING_CERT_PASSWORD
# 可选：指定 40 位 SHA-1 指纹
gh secret set MACOS_CODESIGN_IDENTITY --body "<40-char-sha1>"
```

写入或轮换 Secrets 后，可按已有 Tag 手动重跑并覆盖 Draft/Release 资产：

```bash
gh workflow run build-desktop.yml -f tag=vX.Y.Z
```

## 4. 自用 Mac 信任 `.cer` 与 TCC 持久性验证

1. 将公钥证书 `conflua-macos-codesign.cer`（**不含私钥**）复制到目标自用 Mac。

> **避坑说明**：新版 macOS（15 / 26）直接双击 `.cer` 可能触发 `Error: -25294`（找不到默认钥匙串），且自签证书（`Issuer == Subject`）调用 `security add-trusted-cert` 时**必须传 `-r trustRoot`**（误传 `-r trustAsRoot` 会报 `SecTrustSettingsSetTrustSettings: One or more parameters passed to a function were not valid`）。推荐优先在终端执行以下命令：

```bash
# 仅当前用户生效（导入到「登录」钥匙串，弹出一次 Touch ID / 密码确认）
security add-trusted-cert -r trustRoot -p codeSign \
  -k ~/Library/Keychains/login.keychain-db \
  "<path>/conflua-macos-codesign.cer"

# 或全机生效（导入到「系统」钥匙串，终端输 sudo 密码）
sudo security add-trusted-cert -d -r trustRoot -p codeSign \
  -k /Library/Keychains/System.keychain \
  "<path>/conflua-macos-codesign.cer"

# 验证生效（输出 ...certificate verification successful. 即通过）
security verify-cert -p codeSign \
  -c "<path>/conflua-macos-codesign.cer"
```

2. 若证书已导入 **登录** 或 **系统** 钥匙串，也可直接打开「钥匙串访问」→ 双击该证书 → 展开 **信任** → 将 **代码签名** 设为 **始终信任**（关闭窗口输入系统密码确认），再用上面的 `security verify-cert -p codeSign` 核验。
3. 启动签名版 `Conflua.app` 并触发一次需要 TCC 授权的操作，完成授权后执行：
   - 记录 `codesign -dv --requirements - /Applications/Conflua.app` 输出；
   - 重建或用新版本签名包覆盖 `/Applications/Conflua.app` 后重启；
   - 核对 DR 锚定未变化，且既有隐私授权无需重复弹窗授权。

> **Gatekeeper 边界说明**：自签名证书仅保障已导入并信任 `.cer` 的自用或团队 Mac 的 TCC 授权连续性，**无法绕过**陌生电脑首次下载时的 Apple Gatekeeper 拦截。未信任该证书的用户首次启动时，仍需右键打开或在 **系统设置 → 隐私与安全性 → 仍要打开** 中手动放行。

## 5. 未来无缝切换至 Apple Developer ID 与公证

获得 Apple Developer Program 账号并签发 `Developer ID Application: <Team Name> (<TEAMID>)` 证书后：

1. 将新 `.p12` 与密码替换本机 `data/conflua-macos-codesign.p12` / `.env.release` 与 GitHub Secrets（若 `.p12` 含多张证书，同步更新 `MACOS_CODESIGN_IDENTITY`）。
2. `scripts/desktop_build.py` 会自动识别 `Developer ID Application:` 前缀（即使通过 SHA-1 传入也会从临时钥匙串反查证书标签），自动开启 `--options runtime --timestamp --entitlements packaging/macos/entitlements.plist`，无需修改签名脚本。
3. 提醒已信任旧自签证书的自用 Mac：首次切换到 Developer ID 证书时，TCC 授权需要重新确认一次。
4. Apple 公证（`xcrun notarytool` / `stapler`）与 DMG 安装包制作属后续独立工作，当前流水线尚未集成。

## 6. 常见问题排查

| 现象 | 原因与处理 |
| --- | --- |
| `security import` 失败 | 检查口令是否正确；若由 OpenSSL 3 生成 `.p12`，请确认导出时已加 `-legacy` |
| 担心自签证书触发 `CSSMERR_TP_NOT_TRUSTED` | 正常现象：未在 runner 导入信任的证书会被 `find-identity -v` 过滤；构建脚本已省略 `-v` 并在 `Valid identities only` 之前截断去重 |
| `CONFLUA_MACOS_SIGNING_P12_PASSWORD is required` | 已检测到 `.p12` 文件但未提供密码；在 `.env.release` 或环境变量补齐口令 |
| `Expected exactly 1 code-signing identity` | `.p12` 内包含多张代码签名证书；设置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 为目标 40 位 SHA-1 指纹 |
| `Expected certificate-anchored macOS signature, got Signature=adhoc` | 严格模式下产物未用证书签出或 DR 退化为纯 `cdhash`；检查 `.p12` 密钥权限与 `codesign -dv --requirements -` 输出 |
| 双击 `.cer` 报 `Error: -25294` | 新版 macOS（15 / 26）可能无法定位默认钥匙串；改用第 4 节的 `security add-trusted-cert -r trustRoot -p codeSign` 命令导入 |
| `SecTrustSettingsSetTrustSettings: One or more parameters passed to a function were not valid` | 自签证书（`Issuer == Subject`）误传了 `-r trustAsRoot`；改为 `-r trustRoot` 重试，或直接在「钥匙串访问」中对已导入证书设为「始终信任」 |
