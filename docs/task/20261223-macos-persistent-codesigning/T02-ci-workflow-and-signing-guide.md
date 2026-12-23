# Task / 子任务 T02：ci-workflow-and-signing-guide

最后修改时间: 2026-12-23 14:24:00

## Review status / 审查状态

Draft

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-macos-persistent-codesigning.md](../../intent/20261223-macos-persistent-codesigning.md)
  - 总计划：[20261223-macos-persistent-codesigning.md](../../plan/20261223-macos-persistent-codesigning.md)（`rev-1`）
  - 对应频道任务：`T8`（`0SM6AJZH408DN`，父任务 `T6` / `0SM6ACZ200A0C`）
- **交付目标与验收**：
  - 将 `T01` 定义的 macOS 固定证书签名契约接入 GitHub Actions `build-desktop.yml`（支持可选 `.p12` 临时钥匙串导入与 `if: always()` 安全清理），并编写完整可复现的 macOS 代码签名操作指南。
  - 覆盖意图验收标准：`A04`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：`T01`（`T7`，依赖其最终确认的环境变量契约与校验入口）。
  - **可写文件边界**：
    - `.github/workflows/build-desktop.yml`
    - `docs/guide/macos-signing.md`（新增）
    - `docs/guide/releases.md`
    - `docs/guide/macos-desktop.md`
  - **共享约束**：不得修改 `packaging/` 与 `scripts/`（属 `T01`）；CI 中严禁打印任何 Secrets、证书内容或临时钥匙串密码；未配置 Secrets 时不得导致 `develop` push 或 fork PR 失败。
- **实施步骤与检查入口**：
  1. 在 `.github/workflows/build-desktop.yml` 的 `build` job（仅 `matrix.platform == 'macos'`）增加可选签名准备步骤：
     - 探测 `MACOS_SIGNING_CERT_P12_BASE64`、`MACOS_SIGNING_CERT_PASSWORD`、`MACOS_CODESIGN_IDENTITY` 三个 Secrets 是否齐全；
     - 齐全时：创建随机密码临时钥匙串 `build-signing.keychain-db`，`base64 --decode` 写入 `$RUNNER_TEMP/conflua-signing.p12`，执行 `security import` + `security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k ...`，将其加入钥匙串搜索列表，并通过 `$GITHUB_ENV` 注入 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1`；
     - 缺失时：保持 `adhoc` 模式并在 `$GITHUB_STEP_SUMMARY` 中记录提示；
     - 增加 `if: always() && matrix.platform == 'macos'` 清理步骤，删除临时 `.p12` 与临时钥匙串。
  2. 新增 `docs/guide/macos-signing.md`：
     - 解释为什么 `adhoc` 签名会导致每次重打包丢失 macOS TCC 授权（`cdhash` 变化）；
     - 给出**方式一（零成本本机自签 Code Signing 证书）**的完整步骤：在钥匙串访问（或命令行 `openssl` + `security import`）创建 10 年期 Code Signing 证书 → 在本机信任 → 在 `.zshrc` / shell 中配置 `CONFLUA_MACOS_CODESIGN_IDENTITY` 与 `CONFLUA_MACOS_REQUIRE_SIGNED=1` → 执行 `make desktop-build` / `make desktop-restart` → 用 `codesign -dv --requirements - /Applications/Conflua.app` 验证证书锚定；
     - 给出**多台 Mac 与 GitHub Actions 共享同一 `.p12`** 的步骤（导出 `.p12`、编码 Base64 写入 3 个 GitHub Secrets），确保下载的 GitHub Release 包与本机构建共享同一 TCC 身份；
     - 给出**方式二（升级为 Apple Developer ID Application）**的切换说明与 Hardened Runtime / 公证边界说明；
     - 补充锁屏/SSH 场景下登录钥匙串解锁排查提示。
  3. 更新 `docs/guide/releases.md` 与 `docs/guide/macos-desktop.md`：修正"当前只使用 ad-hoc 签名"的过时描述并链接至 `docs/guide/macos-signing.md`。
  4. 必跑检查：YAML 语法校验、`git diff --check`、确认文档中零私有域名/个人路径/真实密钥泄露。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：待实施（依赖 `T01` 完成后启动）
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：依赖 `T01` 完成。
