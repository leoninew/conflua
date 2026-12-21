# Web / 前端质量门禁（TypeScript + ESLint + Prettier + Corepack）参考

## 1. 工具职责与包管理器

- 沿用项目锁文件与包管理器（新项目默认 `.node-version` + `corepack pnpm` + `pnpm-lock.yaml`，禁止混用 lockfile）。
- 正交分工：`vue-tsc` / `tsc --noEmit` 管类型，ESLint 管代码质量与 import 路径解析，Prettier 管机械格式（不通过 ESLint 或 `@stylistic/*` 重复管格式）。
- 推荐只读顺序：`typecheck` → `lint`（只读）→ `format`（`prettier --check`）→ `build`；写入修复显式走 `lint:fix`（默认 `--fix-type=problem`）与 `format:fix`，并以 Prettier 收尾。

## 2. ESLint Peer-Closed 路线选择（禁止混搭）

配置或排查前先确认项目 ESLint major 与 import 插件版本，向用户明确两条闭合路线后落地：

| 路线 | 组合 | 规则名 | 适用场景 |
| --- | --- | --- | --- |
| **路线 A（ESLint 9）** | `eslint@^9` + `@eslint/js@^9` + `typescript-eslint@^8` + `eslint-plugin-import@^2` + `eslint-import-resolver-typescript@^4` | `import/no-unresolved` | 已有 ESLint 9 / `eslint-plugin-import`、重视稳定低迁移成本 |
| **路线 B（ESLint 10）** | `eslint@^10` + `@eslint/js@^10` + `typescript-eslint@^8` + `eslint-plugin-import-x@^4` + `eslint-import-resolver-typescript@^4` | `import-x/no-unresolved` | 新项目或升级 ESLint 10（`eslint-plugin-import@2` peer 仅到 ESLint 9，**严禁与 ESLint 10 混搭**） |

- Vue 3 + TS 必须由 `vue-eslint-parser` 作为 `.vue` 顶层 parser，通过 `parserOptions.parser` 指向 `tseslint.parser`，不可用 TS parser 覆盖 Vue parser。
- `eslint-config-prettier` 置于 flat config 末尾关闭冲突格式规则。
- **可复用模板（位于本技能 `assets/frontend/`）**：
  - [../assets/frontend/eslint9-import.config.template.js](../assets/frontend/eslint9-import.config.template.js)
  - [../assets/frontend/eslint9-import-alias-fallback.config.template.js](../assets/frontend/eslint9-import-alias-fallback.config.template.js)
  - [../assets/frontend/eslint10-import-x.config.template.js](../assets/frontend/eslint10-import-x.config.template.js)

## 3. Prettier 与生成代码边界

- **`endOfLine` 默认 `"auto"`**（避免在 Windows 仓库制造整文件换行 diff，并核对 `.editorconfig` 未冲突覆写）。
- 通过 `.prettierignore` 排除 `dist`、`coverage`、非目标 Markdown/docs 与确认不可手改的最小生成路径（如 `src/gen/http/contracts.ts`），不把长 glob 塞进 `package.json` scripts，也不用宽泛 `src/**` 或 `gen/**` 掩盖周边手写适配代码。

## 4. Import Resolver 正反例探针验证

配置或修复 ESLint import 解析后，严禁仅看命令退出 0 就宣称完成，必须使用探针完成正反例闭环后删除临时文件：
- 正例探针：[../assets/frontend/import-positive.probe.ts](../assets/frontend/import-positive.probe.ts)（替换为真实存在的 alias、`.vue` 与 npm 包，预期通过）；
- 负例探针：[../assets/frontend/import-negative.probe.ts](../assets/frontend/import-negative.probe.ts)（不存在的 alias、`.vue` 与相对路径均须报 unresolved）。
- 同步验证 `format:fix` → `lint:fix` → `format` → `lint` → `typecheck` 之间无来回改写打架。
- 关键排查点：`project` 是否指向真实承载 `paths` 的 `tsconfig.app.json`（而非仅含 references 的根 `tsconfig.json`）；Vite `resolve.alias` 是否与 tsconfig `paths` 一致；Vite 虚拟模块精确配置而非关闭整条 unresolved 规则。
