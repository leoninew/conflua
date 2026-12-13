# 桌面制品发布指南

## 本地构建

- [ ] 核对本版本是否改变安装、应用菜单或 Agent 首次回复流程；如有变化，同步更新使用指南、截图及适用版本，并核对 README 与菜单的帮助入口。

在目标平台运行 `make binary`：Windows x64 使用 GNU Make/Git Bash，macOS 分别使用 x86_64 或 arm64 Python。构建生成完整桌面应用和版本化 ZIP，保留 Windows 原有制品名，并新增 `conflua-<version>-macos-amd64.zip` 与 `conflua-<version>-macos-arm64.zip`。包内容与运行要求见 [Windows 指南](windows-desktop.md)和 [macOS 指南](macos-desktop.md)。

macOS 制品为包含 GUI 与 CLI 的 `Conflua.app`，不是 universal2 通用包；在各架构原生 runner 上分别构建。当前只使用 ad-hoc 签名，不包含 Developer ID 签名、公证或 DMG 安装器。

## 版本计算与更新

使用本项目的 `scripts/version-calc.py`，默认定位脚本所属仓库。先预览，确认后应用：

```bash
uv run --locked --no-sync python scripts/version-calc.py
uv run --locked --no-sync python scripts/version-calc.py --no-dry-run
# 如需手动指定版本号：
uv run --locked --no-sync python scripts/version-calc.py --version 0.106.0 --no-dry-run
```

版本从执行时 `HEAD` 可达的全部提交计算，按从旧到新的顺序处理：主版本固定为 `0`，提交标题以 `feat` 开头时次版本加一、修订号归零，其他提交使修订号加一。计算不依赖已有 tag，也不计入未提交修改；默认只输出结果。

`src/conflua/__init__.py` 中的 `__version__` 是 Python 侧唯一版本真源，`pyproject.toml` 通过 Hatchling 动态读取该值，`uv.lock` 也不再固化项目版本号。应用命令统一更新 `src/conflua/__init__.py`、三份插件清单（`plugins/conflua/plugin.json`、`plugins/conflua/.codex-plugin/plugin.json`、`plugins/conflua/.claude-plugin/plugin.json`），以及 `mobile/android/app/build.gradle` 中的默认 `androidVersionName` 与 `androidVersionCode`（按 `max(1, major*1_000_000 + minor*1_000 + patch)` 计算，要求 `minor < 1000`、`patch < 1000` 且不超过 int32 上限，同时保留 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE` 环境变量覆盖）；任一文件写入失败时自动回滚全部变更；脚本不提交或创建 tag，也不更新已安装环境。

“关于”通过 `/api/app` 读取当前服务代码的 `__version__`，CLI `--version` 也直接读取同一真源。源码运行、wheel 安装和 WebView EXE 使用同一规则，版本随代码发布；本机另一个 tool 或虚拟环境的安装元数据不参与取值。`make binary` 会校验运行版本与三份插件清单、发布 tag 一致，ZIP 文件名沿用该版本。

## GitHub Release 与持续构建

### Draft 发布门禁（避免半成品 Release）

`Build desktop` 与 `Build Android` 两条工作流在推送 `v*` tag 后并行构建，但**都不会自动将 GitHub Release 转为公开状态**：

- 先完成的构建 job 会为对应 tag 创建 **Draft** 状态的 GitHub Release 并上传该端产物与 `.sha256` 校验文件；
- 后完成的构建 job（或后续重跑）检测到同 tag Release 已存在后，仅通过 `--clobber` 追加或覆盖资产，不改变发布状态；
- 桌面端与 Android 应用内更新检查会自动忽略 `draft: true` 的草稿版本，因此任一端构建失败都不会产生面向用户的半成品 Release；
- 确认四端 8 个资产（Windows x64、macOS amd64/arm64、Android APK 及各自 `.sha256`）齐备后，补齐中英双语说明（控制在 2000 字符内以免应用内更新截断）并手动发布：

```bash
gh release edit vX.Y.Z --notes-file release-notes.md --draft=false
```

### 桌面端（Windows / macOS）

[Build desktop](../../.github/workflows/build-desktop.yml) 支持三类触发：

- `develop` 分支 `push`：在 Windows x64、macOS Intel（`macos-15-intel`）和 macOS Apple Silicon（`macos-15`）runner 上检出当前提交，依次执行 `make deps`、版本一致性校验、`make check`、`make test`、`make binary`、`scripts/binary.py --smoke`（CLI 与 stdio MCP 冒烟检查）及平台产物核验，但不上传 Actions Artifacts、也不创建 GitHub Release（同一分支并发推送自动取消旧运行）。
- `v*` tag `push` 与手动 `workflow_dispatch`（须填写已有版本 tag）：按 tag 检出并校验 `v<version>`，完成上述全部三平台构建与验证后，将三个已验证 ZIP 上传为 Actions Artifacts，并由同一上传 job 生成对应的 `.sha256` 校验文件（`conflua-<version>-windows-x64.zip.sha256`、`conflua-<version>-macos-amd64.zip.sha256`、`conflua-<version>-macos-arm64.zip.sha256`），与 ZIP 一并挂到对应 GitHub Release（首次创建为 **Draft**，已存在则覆盖同名资产，不自动公开）。

tag 必须等于 `src/conflua/__init__.py` 的 `__version__` 前加 `v`。

### Android APK

[Build Android](../../.github/workflows/build-android.yml) 同样支持 `develop` 分支 `push`、`v*` tag `push` 与手动 `workflow_dispatch`（`tag` 为可选输入）：

- `develop` 分支 `push` 或不填 `tag` 的 `workflow_dispatch`：在 `ubuntu-latest` 上安装 mobile 依赖并执行 `cap:sync`、`./gradlew testDebugUnitTest`、构建并核验 Debug APK（`conflua-<short_sha>-android-debug.apk`，包名 `cn.preflite.conflua.debug`、应用名 `Conflua Debug`，可与正式版同机并存调试）；当 4 个 Keystore Secrets 均已配置时同步构建并校验签名 Release APK（`conflua-<short_sha>-android-release.apk`，包名 `cn.preflite.conflua`、应用名 `Conflua`），仅上传 Actions Artifacts，不创建 GitHub Release。
- `v*` tag `push` 或填写 `tag` 的 `workflow_dispatch`：按 tag 检出并校验 `vMAJOR.MINOR.PATCH`，由 tag 计算 `CONFLUA_ANDROID_VERSION_NAME` 与 `CONFLUA_ANDROID_VERSION_CODE`（`max(1, major*1000000 + minor*1000 + patch)`），上传 Debug APK Artifact（`conflua-<version>-android-debug.apk`，`cn.preflite.conflua.debug` / `Conflua Debug` / `<version>-debug`）；当 `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 均已配置时，构建并通过 `apksigner` 校验签名 Release APK（`conflua-<version>-android.apk`，`cn.preflite.conflua` / `Conflua`），生成 `conflua-<version>-android.apk.sha256`，将 APK 与 `.sha256` 一并上传至对应 GitHub Release（首次创建为 **Draft**，已存在则覆盖同名资产，不自动公开）。若缺少任一 Keystore Secret，则仅产出 Debug APK Artifact 并在 Job Summary 中提示跳过 Release 上传。

Keystore 生成与 GitHub Secrets 配置见 [Android 外壳文档](../../mobile/README.md#6-github-actions-自动打包与-keystore-secrets-配置)。各平台压缩包、APK 与 `.sha256` 校验文件在仓库页的 **Releases** 下载，**Packages** 用于独立的包仓库。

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

1. `package_windows` 检查版本，执行现有依赖安装、静态检查、单元测试和 `make binary`，将完整 ZIP 上传至 Generic Package Registry。
2. `create_release` 在上传成功后创建该 tag 的 GitLab Release，添加 **Windows x64 desktop package** 下载链接。

## 下载与保留

Release 链接指向以下持久文件：

```text
<GitLab API>/projects/<project-id>/packages/generic/conflua/<tag>/conflua-windows-x64.zip
```

在项目的 Release 页面或 **Packages and registries → Package Registry** 下载。私有项目下载需要相应访问权限。Package Registry 的文件独立于 pipeline artifact；保留发布版本时，不要通过清理策略删除这些包。

pipeline artifact 保留一周，用于临时下载。重复运行已发布 tag 不会更新已有 Release，创建 job 会失败；发布新版本应使用新的版本号与 tag。GitHub Actions 构建成功后，仍需把版本 tag 推到 GitLab 才会触发这条发布链。
