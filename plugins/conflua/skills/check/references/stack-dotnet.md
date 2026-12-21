# .NET / C# 质量门禁参考

## 1. 标准只读检查顺序

在目标 `.slnx` / `.sln` 目录（按需先 `dotnet restore`）依次运行：

```bash
dotnet format <Solution>.slnx --verify-no-changes --no-restore -v m
dotnet build <Solution>.slnx --no-restore --configuration Debug -v m
dotnet test <Solution>.slnx --no-restore --no-build --configuration Debug -v m
```

- 仅修改局部文件且历史无关示例目录存在旧格式差异时，可用 `--include <changed-files>` 核对改动文件零漂移，同时如实说明全量格式差异来源。
- 生产与底座项目默认开启 `<Nullable>enable</Nullable>` 与 `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>`，编译必须达到 **0 Warning(s) / 0 Error(s)**。

## 2. 生成物与 EF 模型检查

- 涉及实体/配置改动时，验证各数据库方言（如 SQLite 与 PostgreSQL）`DbContext` 均无未生成迁移的挂起模型变更（`dotnet ef migrations has-pending-model-changes`）。
- 涉及 HTTP DTO 改动且前端使用 `Reinforced.Typings` 生成 `contracts.ts` 时，通过项目声明的 `-p:GenerateHttpContracts=true`（或 `make` 入口）触发自动生成并核对 diff，绝不手改生成物。

## 3. 代码卫生速查

- 一文件一顶层类型（非 EF 生成文件）；UTF-8 无 BOM + 项目既定换行；显式构造函数 + `private readonly` 字段 + Allman 花括号；零表达式/条件内嵌 `await`。
