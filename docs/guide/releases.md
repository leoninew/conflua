# 桌面制品发布指南

## 本地构建

- [ ] 核对本版本是否改变安装、应用菜单或 Agent 首次回复流程；如有变化，同步更新使用指南、截图及适用版本，并核对 README 与菜单的帮助入口。

在目标平台运行 `make desktop-build`：Windows x64 使用 GNU Make/Git Bash，macOS 分别使用 x86_64 或 arm64 Python。构建生成完整桌面应用和版本化 ZIP，保留 Windows 原有制品名，并新增 `conflua-<version>-macos-amd64.zip` 与 `conflua-<version>-macos-arm64.zip`。包内容与运行要求见 [Windows 指南](windows-desktop.md)和 [macOS 指南](macos-desktop.md)。

macOS 制品为包含 GUI 与 CLI 的 `Conflua.app`，不是 universal2 通用包；在各架构原生 runner 上分别构建。构建脚本支持通过 `.env.prod` 或 GitHub Secrets 注入固定 `.p12` 代码签名证书（含临时钥匙串与 Designated Requirement 强校验），未配置时自动回退规范 `ad-hoc` 签名（见 [macOS 签名与发布指南](./macos-signing-release.md)）；当前尚未接入 Apple Developer ID 公证与 DMG 安装器。

## 版本计算与更新

使用本项目的 `scripts/version_calc.py`（或 `make version`），默认定位脚本所属仓库。先预览，确认后应用：

```bash
make version
make version apply=1
# 如需手动指定版本号：
make version apply=1 ver=0.106.0
```

版本从执行时 `HEAD` 可达的全部提交计算，按从旧到新的顺序处理：主版本固定为 `0`，提交标题以 `feat` 开头时次版本加一、修订号归零，其他提交使修订号加一。计算不依赖已有 tag，也不计入未提交修改；默认只输出结果。

`src/conflua/__init__.py` 中的 `__version__` 是 Python 侧唯一版本真源，`pyproject.toml` 通过 Hatchling 动态读取该值，`uv.lock` 也不再固化项目版本号。应用命令原子更新 `src/conflua/__init__.py`、`agent.json`、三份插件清单（`plugins/conflua/.antigravity-plugin/plugin.json`、`plugins/conflua/.codex-plugin/plugin.json`、`plugins/conflua/.claude-plugin/plugin.json`）、`mobile/android/app/build.gradle` 中的默认 `androidVersionName` 与 `androidVersionCode`（按 `max(1, major*1_000_000 + minor*1_000 + patch)` 计算，要求 `minor < 1000`、`patch < 1000` 且不超过 int32 上限，同时保留 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE` 环境变量覆盖），以及 Tauri/Rust 桌面清单（`desktop/tauri.conf.json`、`desktop/Cargo.toml` 的 `[package]` 段与 `desktop/Cargo.lock` 的 `conflua-desktop` 包段）；任一文件写入失败时自动回滚全部变更；脚本不提交或创建 tag，也不更新已安装环境。

“关于”通过 `/api/app` 读取当前服务代码的 `__version__`，CLI `--version` 也直接读取同一真源。源码运行、wheel 安装和桌面版使用同一规则，版本随代码发布；本机另一个 tool 或虚拟环境的安装元数据不参与取值。`scripts/desktop_build.py --check-version` 与打包流程会校验运行版本、三份插件清单、`desktop/tauri.conf.json`、`desktop/Cargo.toml` 以及发布 tag 一致，ZIP 文件名沿用该版本。

## GitHub Release 与持续构建

### Draft 发布门禁（避免半成品 Release）

`Build desktop` 与 `Build Android` 两条工作流在推送 `v*` tag 后并行构建，但**都不会自动将 GitHub Release 转为公开状态**：

- 先完成的构建 job 会为对应 tag 创建 **Draft** 状态的 GitHub Release 并上传该端产物与 `.sha256` 校验文件；
- 后完成的构建 job（或后续重跑）检测到同 tag Release 已存在后，仅通过 `--clobber` 追加或覆盖资产，不改变发布状态；
- 桌面端与 Android 应用内更新检查会自动忽略 `draft: true` 的草稿版本，因此任一端构建失败都不会产生面向用户的半成品 Release；
- 确认桌面端与 Android 资产（Windows PyWebView / Tauri ZIP、macOS amd64/arm64 PyWebView 与 Tauri ZIP、Android APK 及各自 `.sha256`；若配置 Windows updater 私钥则另含 NSIS 安装包及 `.sig` / `latest.json`）齐备后（`scripts/release.py github release` 自动校验全部 14 项基础资产），补齐中英双语说明（控制在 2000 字符内以免应用内更新截断）并手动发布：

```bash
gh release edit vX.Y.Z --notes-file release-notes.md --draft=false
```

> **两跳切纯 Tauri 命名约定**：过渡版并行发布 PyWebView 与带 `-tauri` 后缀的双平台 Tauri 资产；后续纯 Tauri 版本停止发布 PyWebView，并**继续保留 `-tauri` 资产名**，以便存量 `v0.228.0` 及过渡版 PyWebView 用户自动经 `/releases?per_page=10` 完成两跳原地升级。

### 桌面端（Windows / macOS）

[Build desktop](../../.github/workflows/build-desktop.yml) 包含 `build`（PyWebView 3 平台，已安装 Rust 工具链以支撑 `make check` / `make test`）、`build-windows-tauri`、`build-macos-tauri`（`amd64` / `arm64`）与 `release`（`needs: [build, build-windows-tauri, build-macos-tauri]`），支持三类触发：

- `develop` 分支 `push` 与 PR：完成全部平台版本一致性校验、`make check`、`make test`、打包与冒烟检查（`build-macos-tauri` 上传 `macos-tauri-*` workflow artifact 供抽查，不创建 GitHub Release；同一分支并发推送自动取消旧运行）。
- `v*` tag `push` 与手动 `workflow_dispatch`（须填写已有版本 tag）：按 tag 检出并校验 `v<version>`，完成上述全部构建与验证后，将 PyWebView 3 平台 ZIP、Windows Tauri ZIP、macOS `amd64`/`arm64` Tauri ZIP（及可选签名 NSIS 更新产物）上传为 Actions Artifacts，并由 `release` job 汇总上传至对应 GitHub Release（首次创建为 **Draft**，已存在则通过 `--clobber` 覆盖同名资产，不自动公开）。当仓库尚未录入 `TAURI_SIGNING_PRIVATE_KEY` Secret 时，Windows Tauri job 会打印跳过提示，不影响便携 ZIP 上传；当未配置 `MACOS_SIGNING_CERT_P12_BASE64` / `MACOS_SIGNING_CERT_PASSWORD` 时，macOS job 会在 Job Summary 记录并回退规范 `ad-hoc` 签名。

tag 必须等于 `src/conflua/__init__.py` 的 `__version__` 前加 `v`。

### macOS 固定代码签名（自签 `.p12` / 规范 `ad-hoc`）

macOS 的 PyWebView 与 Tauri 2 构建共用一套临时钥匙串 `.p12` 签名链（未配置且非严格模式时回退规范 `ad-hoc`），本地配置、10 年期自签证书生成、GitHub Secrets（`MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY`）、自用 Mac 导入 `.cer` 信任与未来切换 Apple Developer ID 的步骤见 [macOS 签名与发布指南](./macos-signing-release.md)。

### Windows Tauri NSIS 签名更新包与 `latest.json`

Windows Tauri 2 安装版采用 **NSIS 按用户安装（`installMode: currentUser`）**，通过 Tauri Updater 静态清单 `latest.json`（托管于 GitHub Release：`https://github.com/leoninew/conflua/releases/latest/download/latest.json`）分发签名更新：

1. **生成 minisign 密钥对**（任选其一，私钥务必设置强口令并离线加密备份至团队密码库，禁止提交到仓库）：

   ```bash
   # 方式 A：已安装 cargo-tauri
   cargo tauri signer generate -w ~/.tauri/conflua.key

   # 方式 B：通过 pnpm 临时调用 Tauri CLI
   pnpm dlx @tauri-apps/cli signer generate -w ~/.tauri/conflua.key
   ```

2. **配置公钥与 GitHub Secrets**：
   - 将生成的 `.pub` 公钥内容写入 `desktop/tauri.conf.json` 的 `plugins.updater.pubkey`（或在构建期通过 `TAURI_UPDATER_PUBKEY` Secret / `--updater-pubkey` 参数注入，`scripts/desktop_build.py --edition tauri --bundle` 会经 `cargo tauri build --config` 动态注入 `bundle.resources`（平级打入 `conflua-cli.exe` 与 `_internal/`）与非空 `plugins.updater.pubkey`）；
   - 在 GitHub 仓库 **Settings → Secrets and variables → Actions** 录入：
     - `TAURI_SIGNING_PRIVATE_KEY`：私钥文件完整文本内容（推荐直接粘贴内容；本地构建也可使用 `TAURI_SIGNING_PRIVATE_KEY_PATH`）；
     - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`：私钥口令（如未设口令可留空）；
     - `TAURI_UPDATER_PUBKEY`（当 `desktop/tauri.conf.json` 的 `plugins.updater.pubkey` 留空时必填）：与私钥配对的 minisign 公钥内容；
     - `CONFLUA_WIN_SIGN_COMMAND`（可选，预留 Windows Authenticode 代码签名扩展钩子）：未配置时自动跳过；配置后会在打包前对 `conflua-cli.exe` 执行签名，并将命令转换为 Tauri v2 `bundle.windows.signCommand`（`{file}` 映射为 `%1`，未写占位符时末尾追加 `%1`）经 `--config` 注入，由 Tauri 在生成 minisign `.sig` **之前**完成对 `conflua.exe` 与 NSIS 安装包的 Authenticode 签名，避免破坏 `.sig` 验签。

3. **本地构建与校验**：

   ```bash
   # 使用签名密钥构建 NSIS 安装包、.sig、latest.json 与 .sha256
   make desktop-tauri-bundle

   # 无签名私钥时进行本地未签名构建验证（不产出 .sig 与 latest.json）
   make desktop-tauri-bundle unsigned=1
   ```

   未使用 `unsigned=1` 且缺少 `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PATH` 时，脚本会直接报错退出并提示缺失的环境变量。

4. **密钥持有人与轮换流程（双公钥过渡）**：
   - 私钥离线备份与主持有人信息由发布负责人登记于团队密码库（至少保留两份独立离线备份）。
   - 轮换或怀疑私钥泄露时**不得直接替换线上公钥**，必须执行双公钥过渡：
     1. 生成新密钥对，先发布一个过渡版本：在 updater 验签配置中同时信任旧公钥与新公钥（并用旧私钥签名该过渡版本，使存量客户端能无缝升级）；
     2. 确认存量活跃用户已升级到过渡版本后，将 GitHub Secrets 切换为新私钥与口令，并发布使用新私钥签名的新版本；
     3. 在后续主/次版本中移除旧公钥并作废旧私钥。
   - 若已发布版本发现严重缺陷，撤下该 GitHub Release 中的 `latest.json` 即可立即阻止存量 Tauri 安装版继续发现该版本。

5. **便携 ZIP → NSIS 桥接升级**：
   - 便携 ZIP 版的 `desktop_update` 在 Windows Tauri 轨道检查更新时，会优先匹配同版本 Release 中的 `conflua-<version>-windows-x64-tauri-setup.exe`（配 `.sha256`）；若该 Release 尚未提供 NSIS 安装包，则无缝回退到 `conflua-<version>-windows-x64-tauri.zip`。
   - 桥接升级前强制校验 `.sha256`（失败拒绝安装，保留旧便携版可继续启动）；启动 NSIS 半静默安装（`/S`）前写入 `~/.conflua/portable-migration.json` 记录旧便携目录，供新安装版首次启动提示用户手动清理，**绝不自动删除旧目录**。

### Android APK

[Build Android](../../.github/workflows/build-android.yml) 同样支持 `develop` 分支 `push`、`v*` tag `push` 与手动 `workflow_dispatch`（`tag` 为可选输入）：

- `develop` 分支 `push` 或不填 `tag` 的 `workflow_dispatch`：在 `ubuntu-latest` 上安装 mobile 依赖并执行 `cap:sync`、`./gradlew testDebugUnitTest`、构建并核验 Debug APK（`conflua-<short_sha>-android-debug.apk`，包名 `cn.preflite.conflua.debug`、应用名 `Conflua Debug`，可与正式版同机并存调试）；当 4 个 Keystore Secrets 均已配置时同步构建并校验签名 Release APK（`conflua-<short_sha>-android-release.apk`，包名 `cn.preflite.conflua`、应用名 `Conflua`），仅上传 Actions Artifacts，不创建 GitHub Release。
- `v*` tag `push` 或填写 `tag` 的 `workflow_dispatch`：按 tag 检出并校验 `vMAJOR.MINOR.PATCH`，由 tag 计算 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE`（`max(1, major*1000000 + minor*1000 + patch)`），上传 Debug APK Artifact（`conflua-<version>-android-debug.apk`，`cn.preflite.conflua.debug` / `Conflua Debug` / `<version>-debug`）；当 `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 均已配置时，构建并通过 `apksigner` 校验签名 Release APK（`conflua-<version>-android.apk`，`cn.preflite.conflua` / `Conflua`），生成 `conflua-<version>-android.apk.sha256`，将 APK 与 `.sha256` 一并上传至对应 GitHub Release（首次创建为 **Draft**，已存在则覆盖同名资产，不自动公开）。若缺少任一 Keystore Secret，则仅产出 Debug APK Artifact 并在 Job Summary 中提示跳过 Release 上传。

Keystore 生成与 GitHub Secrets 配置见 [Android 签名与发布指南](./android-signing-release.md)。各平台压缩包、APK 与 `.sha256` 校验文件在仓库页的 **Releases** 下载，**Packages** 用于独立的包仓库。

## GitLab 项目准备

[.gitlab-ci.yml](../../.gitlab-ci.yml) 目前仍只发布 Windows 制品，使用两个 runner：

| Runner tag     | 配置与工具                                                                                                                                                    |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `windows-bash` | Windows x64，Shell executor，`shell = "pwsh"`；将 Git Bash 的 `bash.exe`、GNU Make、Python、Node.js、uv、Corepack 和 `curl.exe` 放入 runner 服务账户的 `PATH` |
| `linux-docker` | Linux Docker executor，可拉取 `registry.gitlab.com/gitlab-org/cli:latest` 镜像执行 Release job                                                                |

Windows runner 的 Python 与 Node.js 版本分别按 `.python-version`、`.node-version` 准备；pnpm 版本按 `web/package.json` 的 `packageManager` 准备。可先在 `web/` 中执行 `corepack.cmd enable` 和 `corepack.cmd pnpm --version`。`PATH` 中 Git Bash 的 `bash.exe` 应排在 WSL 的同名入口之前；构建 job 通过 PowerShell 调用 Git Bash 执行现有 Makefile。Release job 使用支持 glab 发布的 GitLab 与 GitLab Runner 18.4+ 环境。

在 GitLab 项目中启用 **Package Registry**。上传与 Release 创建使用自动提供的 `CI_JOB_TOKEN`，无需另设个人访问令牌。将 `v*` 配置为 protected tags，并允许负责发布的成员和 runner 执行。

## 触发 GitLab Release

先按上述流程同步并提交项目版本、运行版本和锁文件，再向 GitLab 仓库推送对应 tag。例如，项目版本为 `0.23.1`、GitLab remote 名为 `gitlab`：

```bash
git tag -a v0.23.1 -m "Release v0.23.1"
git push gitlab v0.23.1
```

仅 `vMAJOR.MINOR.PATCH` 格式的 tag 创建 pipeline；分支 push 不触发发布。tag 与项目版本不一致时，版本检查失败。tag 指向的提交须包含 `.gitlab-ci.yml`。若从 GitHub 镜像到 GitLab，需确认镜像同步了 tag。

pipeline 依次执行：

1. `package_windows` 检查版本，执行现有依赖安装、静态检查、单元测试和 `make desktop-build`，将完整 ZIP 上传至 Generic Package Registry。
2. `create_release` 在上传成功后创建该 tag 的 GitLab Release，添加 **Windows x64 desktop package** 下载链接。

## 下载与保留

Release 链接指向以下持久文件：

```text
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64.zip
```

在项目的 Release 页面或 **Packages and registries → Package Registry** 下载。私有项目下载需要相应访问权限。Package Registry 的文件独立于 pipeline artifact；保留发布版本时，不要通过清理策略删除这些包。

pipeline artifact 保留一周，用于临时下载。重复运行已发布 tag 不会更新已有 Release，创建 job 会失败；发布新版本应使用新的版本号与 tag。GitHub Actions 构建成功后，仍需把版本 tag 推到 GitLab 才会触发这条发布链。
