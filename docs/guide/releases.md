# 桌面制品发布指南

## 本地构建

- [ ] 核对本版本是否改变安装、应用菜单或 Agent 首次回复流程；如有变化，同步更新使用指南、截图及适用版本，并核对 README 与菜单的帮助入口。

在目标平台运行 `make desktop-build`（Windows x64 使用 GNU Make/Git Bash，macOS 分别使用 x86_64 或 arm64 原生环境，均需 Rust 1.90+ 工具链；默认构建 Rust 后端 sidecar `conflua-cli`，如需应急回退至 PyInstaller Python sidecar 可传 `sidecar=python` 或设 `CONFLUA_DESKTOP_SIDECAR=python`）：

- **Windows x64**：`make desktop-build` 产出 `dist/conflua/`（`conflua.exe`、`conflua-cli.exe`、`_internal/resources/`），通过结构与 CLI 冒烟校验（回退 `sidecar=python` 时额外执行 PYZ 洁净校验）后归档为便携包 `dist/conflua-<version>-windows-x64.zip` 及 `.sha256`；`make desktop-bundle` 自动合并 `.env.release`（终端环境变量优先），配置了 `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PATH` 时产出按用户安装 NSIS 安装包 `dist/conflua-<version>-windows-x64-setup.exe` 及 `.sha256`、`.sig`、`dist/latest.json`、`dist/latest.json.sha256`，本地未配置私钥且未设 `CONFLUA_WINDOWS_REQUIRE_SIGNED=1` 时自动回退为未签名 NSIS（跳过 `.sig` 与 `latest.json`）。
- **macOS `amd64` / `arm64`**：`make desktop-build` 组装并签名 `dist/Conflua.app`（`Contents/Resources/backend/{conflua-cli,_internal/resources}`），保留 `_internal/resources/` 布局以兼容存量 Python 桌面版原地升级校验，通过架构、签名与冒烟校验后归档为 `dist/conflua-<version>-macos-amd64.zip` 或 `dist/conflua-<version>-macos-arm64.zip` 及对应 `.sha256`。
- 无头容器镜像（`Dockerfile` / `Dockerfile.cn`）同样默认采用多阶段 Rust `conflua-server` 构建，保持端口 `80`、静态目录 `./static` 与 `appuser (10001)` 契约不变。
- 包内布局、冒烟检查（`make desktop-smoke`）、本地重建重启/替换应用（`make desktop-build restart=1`）与运行要求见 [Windows 指南](windows-desktop.md) 和 [macOS 指南](macos-desktop.md)。

macOS 制品为包含 Tauri 2 外壳与 `Contents/Resources/backend/conflua-cli` 的 `Conflua.app`，不是 universal2 通用包；在各架构原生 runner 上分别构建。构建脚本支持通过 `.env.release` 或 GitHub Secrets 注入固定 `.p12` 代码签名证书（含临时钥匙串与 Designated Requirement 强校验）：GitHub CI 全量强制要求 `.p12` 不回退，仅本地未配置证书且未开严格模式时回退规范 `ad-hoc` 签名（见 [macOS 签名与发布指南](./macos-signing-release.md)）；当前尚未接入 Apple Developer ID 公证与 DMG 安装器。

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
- 确认桌面端与 Android **13 项必填资产**齐备后（`scripts/release.py github release` 自动校验全部 13 项；已统一移除 `-tauri` 后缀）：
  - **Windows x64（7 项）**：`conflua-<ver>-windows-x64-setup.exe`、`.sha256`、`.sig`、`latest.json`、`latest.json.sha256`、`conflua-<ver>-windows-x64.zip`、`.sha256`
  - **macOS `amd64`（2 项）**：`conflua-<ver>-macos-amd64.zip`、`.sha256`
  - **macOS `arm64`（2 项）**：`conflua-<ver>-macos-arm64.zip`、`.sha256`
  - **Android（2 项）**：`conflua-<ver>-android.apk`、`.sha256`
- 补齐中英双语说明（控制在 2000 字符内以免应用内更新截断）并手动发布：

```bash
gh release edit vX.Y.Z --notes-file release-notes.md --draft=false
```

> **从历史版本升级约定**：自 `v0.239.2` 起，Windows NSIS 安装版（走 `latest.json`）以及 Windows 便携 ZIP / macOS 桌面端（均支持无后缀 `.zip` 优先、`-tauri.zip` 回退双匹配）均可无缝自动升级至当前无 `-tauri` 后缀的正式版；若仍停留在早期 `v0.228.0` / `v0.237.1` 旧版，请先升级至过渡版 `v0.239.2` 或直接从 GitHub Releases 手动下载安装（升级保留 `~/.conflua/` 核心数据，Windows 命令行/MCP 入口为 `conflua-cli.exe`，macOS 跨 WebView 切换会重置 `localStorage` 轻量前端态）。

### 桌面端（Windows / macOS）

[Build desktop](../../.github/workflows/build-desktop.yml) 包含 `build-windows-tauri`（`windows-latest`）、`build-macos-tauri`（`macos-15-intel` / `macos-15`）与 `release`（`needs: [build-windows-tauri, build-macos-tauri]`），已在全部三个平台完整执行 `make check` 与 `make test`（不再保留旧 PyWebView `build` job），支持三类触发：

- `develop` 分支 `push` 与 PR：完成全部平台版本一致性校验、`make check`、`make test`、`make desktop-build` 与 `make desktop-smoke`；**GitHub CI 全量不回退**——`build-windows-tauri` 强制要求 `TAURI_SIGNING_PRIVATE_KEY`（并设 `CONFLUA_WINDOWS_REQUIRE_SIGNED=1`）构建并校验签名 NSIS 与 `latest.json`，`build-macos-tauri` 强制要求 `MACOS_SIGNING_CERT_P12_BASE64` 与 `MACOS_SIGNING_CERT_PASSWORD`（并设 `CONFLUA_MACOS_REQUIRE_SIGNED=1`）执行固定 `.p12` 签名，避免配置缺失拖到发版阶段才暴露（不创建 GitHub Release；同一分支并发推送自动取消旧运行）。
- `v*` tag `push` 与手动 `workflow_dispatch`（须填写已有版本 tag）：按 tag 检出并校验 `v<version>`，完成上述全量签名构建与冒烟后，`build-windows-tauri` 上传 5 项 NSIS 更新资产与 2 项 Windows 便携 ZIP（`conflua-<ver>-windows-x64.zip` + `.sha256`），`build-macos-tauri` 上传 4 项 macOS ZIP（`conflua-<ver>-macos-{amd64,arm64}.zip` + `.sha256`）资产。`release` job 汇总校验并上传全部 11 项桌面资产至对应 GitHub Release（首次创建为 **Draft**，已存在则通过 `--clobber` 覆盖同名资产，不自动公开）。

tag 必须等于 `src/conflua/__init__.py` 的 `__version__` 前加 `v`。

### macOS 固定代码签名（自签 `.p12` / 规范 `ad-hoc`）

macOS 构建使用临时钥匙串 `.p12` 签名链（GitHub CI 强制要求 `.p12` 不回退；本地未配置且非严格模式时回退规范 `ad-hoc`），本地配置、10 年期自签证书生成、GitHub Secrets（`MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY`）、自用 Mac 导入 `.cer` 信任与未来切换 Apple Developer ID 的步骤见 [macOS 签名与发布指南](./macos-signing-release.md)。

### Windows Tauri NSIS 签名更新包与 `latest.json`

Windows Tauri 2 正式版采用 **NSIS 按用户安装（`installMode: currentUser`）**，通过 Tauri Updater 静态清单 `latest.json`（托管于 GitHub Release：`https://github.com/leoninew/conflua/releases/latest/download/latest.json`）分发签名更新：

1. **minisign 密钥托管（已启用生产公钥）**：
   - `desktop/tauri.conf.json` 的 `plugins.updater.pubkey` 已写入生产 minisign 公钥，私钥与强口令托管于 GitHub Secrets（`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`）并已离线加密备份；严禁将私钥、口令或个人本机路径提交到仓库。
   - 后续轮换需要重新生成密钥对时，可任选其一（私钥务必设置强口令并离线加密备份）：

   ```bash
   # 方式 A：已安装 cargo-tauri
   cargo tauri signer generate -w ~/.tauri/conflua.key

   # 方式 B：通过 pnpm 临时调用 Tauri CLI
   pnpm dlx @tauri-apps/cli signer generate -w ~/.tauri/conflua.key
   ```

2. **GitHub Secrets 与可选扩展钩子**：
   - `scripts/desktop_build.py --bundle` 会经 `cargo tauri build --config` 动态注入 `bundle.resources`（平级打入 `conflua-cli.exe` 与 `_internal/`）并使用 `desktop/tauri.conf.json` 中的 `plugins.updater.pubkey`（也可通过 `TAURI_UPDATER_PUBKEY` 或 `--updater-pubkey` 在构建期显式覆盖）。
   - 在 GitHub 仓库 **Settings → Secrets and variables → Actions** 配置：
     - `TAURI_SIGNING_PRIVATE_KEY`：私钥文件完整文本内容（本地构建也可使用 `TAURI_SIGNING_PRIVATE_KEY_PATH`）；
     - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`：私钥口令（如未设口令可留空）；
     - `TAURI_UPDATER_PUBKEY`（可选）：覆盖 `desktop/tauri.conf.json` 内置公钥；
     - `CONFLUA_WIN_SIGN_COMMAND`（可选，预留 Windows Authenticode 代码签名扩展钩子）：未配置时自动跳过；配置后会在打包前对 `conflua-cli.exe` 执行签名，并将命令转换为 Tauri v2 `bundle.windows.signCommand`（`{file}` 映射为 `%1`，未写占位符时末尾追加 `%1`）经 `--config` 注入，由 Tauri 在生成 minisign `.sig` **之前**完成对 `conflua.exe` 与 NSIS 安装包的 Authenticode 签名，避免破坏 `.sig` 验签。

3. **本地构建与校验**：

   `scripts/desktop_build.py --bundle` 自动读取仓库根 `.env.release`（优先级：**终端环境变量 > `.env.release`**，支持显式配置的相对或绝对 `TAURI_SIGNING_PRIVATE_KEY_PATH`，不做 `~/.conflua/data/` 或隐式 `data/` 扫描）：

   ```dotenv
   # 仓库根 .env.release（已忽略，私钥副本建议放在已忽略的 data/ 目录）
   TAURI_SIGNING_PRIVATE_KEY_PATH=data/conflua-tauri-updater.key
   TAURI_SIGNING_PRIVATE_KEY_PASSWORD=<minisign-password>
   # CONFLUA_WINDOWS_REQUIRE_SIGNED=1
   ```

   ```bash
   # 已配置私钥时签出完整 5 件套；本地未配置私钥且未开严格模式时自动回退为未签名 NSIS（跳过 .sig 与 latest.json）
   make desktop-bundle

   # 即使已配置私钥也强制跳过签名（不可与 CONFLUA_WINDOWS_REQUIRE_SIGNED=1 同时启用）
   make desktop-bundle unsigned=1
   ```

   若显式配置的 `TAURI_SIGNING_PRIVATE_KEY_PATH` 文件不存在、仅配置了口令却未配置私钥，或开启了 `CONFLUA_WINDOWS_REQUIRE_SIGNED=1` 却缺少私钥，脚本都会立即 Fail-Fast 报错退出。

4. **密钥持有人与轮换流程（双公钥过渡）**：
   - 私钥离线备份与主持有人信息由发布负责人登记于团队密码库（至少保留两份独立离线备份）。
   - 轮换或怀疑私钥泄露时**不得直接替换线上公钥**，必须执行双公钥过渡：
     1. 生成新密钥对，先发布一个过渡版本：在 updater 验签配置中同时信任旧公钥与新公钥（并用旧私钥签名该过渡版本，使存量客户端能无缝升级）；
     2. 确认存量活跃用户已升级到过渡版本后，将 GitHub Secrets 切换为新私钥与口令，并发布使用新私钥签名的新版本；
     3. 在后续主/次版本中移除旧公钥并作废旧私钥。
   - 若已发布版本发现严重缺陷，撤下该 GitHub Release 中的 `latest.json` 即可立即阻止存量 Tauri 安装版继续发现该版本。

5. **旧版（`v0.228.0` / `v0.237.1`）迁入 NSIS 说明**：
   - `v0.239.2` 为最后一个保留 `-tauri-setup.exe` 命名的过渡版本，可供存量 `v0.228.0` / `v0.237.1` PyWebView 与旧便携 ZIP 客户端自动迁入签名 NSIS 安装版，再经 `latest.json` 自动升级至无后缀新版（也可直接下载最新 `-setup.exe` 手动安装）；迁入后旧便携目录原样保留，新安装版首次启动通过 `portable-migration.json` / `GET /local/desktop/shell` 提示用户手动清理（程序绝不自动删除旧目录），命令行入口由 `conflua.com` 切换为 `conflua-cli.exe`。

### Android APK

[Build Android](../../.github/workflows/build-android.yml) 同样支持 `develop` 分支 `push`、`v*` tag `push` 与手动 `workflow_dispatch`（`tag` 为可选输入）：

- `develop` 分支 `push` 或不填 `tag` 的 `workflow_dispatch`：在 `ubuntu-latest` 上安装 mobile 依赖并执行 `cap:sync`、`./gradlew testDebugUnitTest`、构建并核验 Debug APK（`conflua-<short_sha>-android-debug.apk`，包名 `cn.preflite.conflua.debug`、应用名 `Conflua Debug`，可与正式版同机并存调试）；同时**强制要求 4 个 Keystore Secrets 齐全**（缺失立即 Fail-Fast），构建并校验签名 Release APK（`conflua-<short_sha>-android-release.apk`，包名 `cn.preflite.conflua`、应用名 `Conflua`），仅上传 Actions Artifacts，不创建 GitHub Release。
- `v*` tag `push` 或填写 `tag` 的 `workflow_dispatch`：按 tag 检出并校验 `vMAJOR.MINOR.PATCH`，由 tag 计算 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE`（`max(1, major*1000000 + minor*1000 + patch)`），上传 Debug APK Artifact（`conflua-<version>-android-debug.apk`，`cn.preflite.conflua.debug` / `Conflua Debug` / `<version>-debug`）；强制要求 `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 全部存在，构建并通过 `apksigner` 校验签名 Release APK（`conflua-<version>-android.apk`，`cn.preflite.conflua` / `Conflua`），生成 `conflua-<version>-android.apk.sha256`，将 APK 与 `.sha256` 一并上传至对应 GitHub Release（首次创建为 **Draft**，已存在则覆盖同名资产，不自动公开）。

Keystore 生成与 GitHub Secrets 配置见 [Android 签名与发布指南](./android-signing-release.md)。各平台压缩包、APK 与 `.sha256` 校验文件在仓库页的 **Releases** 下载，**Packages** 用于独立的包仓库。

## GitLab 项目准备

[.gitlab-ci.yml](../../.gitlab-ci.yml) 目前仍只发布 Windows 制品，使用两个 runner：

| Runner tag     | 配置与工具                                                                                                                                                    |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `windows-bash` | Windows x64，Shell executor，`shell = "pwsh"`；将 Git Bash 的 `bash.exe`、GNU Make、Python、Node.js、Rust（1.90+）、NSIS、uv、Corepack 和 `curl.exe` 放入 runner 服务账户的 `PATH`，并配置 `TAURI_SIGNING_PRIVATE_KEY`（及可选 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`） |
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

1. `package_windows` 检查版本，执行依赖安装、静态检查、单元测试、`make desktop-build`、`make desktop-smoke` 与 `make desktop-bundle`，将 NSIS 安装包、便携 ZIP 及各自 `.sha256` 上传至 Generic Package Registry（pipeline artifact 一并保留 `.sig`、`latest.json` 与 `latest.json.sha256`）。
2. `create_release` 在上传成功后创建该 tag 的 GitLab Release，添加 **Windows x64 NSIS installer**、**Windows x64 portable ZIP** 及各自 SHA-256 下载链接。

## 下载与保留

Release 链接指向以下持久文件：

```text
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64-setup.exe
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64-setup.exe.sha256
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64.zip
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64.zip.sha256
```

在项目的 Release 页面或 **Packages and registries → Package Registry** 下载。私有项目下载需要相应访问权限。Package Registry 的文件独立于 pipeline artifact；保留发布版本时，不要通过清理策略删除这些包。

pipeline artifact 保留一周，用于临时下载。重复运行已发布 tag 不会更新已有 Release，创建 job 会失败；发布新版本应使用新的版本号与 tag。GitHub Actions 构建成功后，仍需把版本 tag 推到 GitLab 才会触发这条发布链。
