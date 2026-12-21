# Go 质量门禁与 Taskfile 工作流参考

## 1. `golangci-lint v2` 与离线可复现基线

- **工具固定**：`golangci-lint`、`buf`、`sqlc` 等工具固定版本安装到项目 `./bin`，外部工具 `go install` 必须带 `GOTOOLCHAIN=local`；严禁使用 `@latest`、全局 linter 或 CI 预装版本。
- **工具链契约**：以仓库提交的 `toolchain` 指令、CI 或版本文件为准；`go.mod` 裸 `go` 指令仅代表语言下限，`go version` 仅反映本机环境（无契约来源报 `WARN`）。
- **只读与离线边界**：`deps` 完成模块下载与 `./bin` 安装；日常 `check` 必须带 `GOPROXY=off` 与 `GOSUMDB=off`（`--modules-download-mode=readonly` 只防改 `go.mod`，不替代断网边界）。
- **v2 日常三段式**（显式配置 `version: "2"`、`linters.default: none`、明确启用 `errcheck`/`govet`/`ineffassign`/`staticcheck`/`unused` 及 `formatters: [gofmt, goimports]`；超时由 CLI `--timeout` 传入）：

```bash
GOPROXY=off GOSUMDB=off ./bin/golangci-lint config verify
GOPROXY=off GOSUMDB=off ./bin/golangci-lint fmt --diff <packages>
GOPROXY=off GOSUMDB=off ./bin/golangci-lint run --modules-download-mode=readonly --timeout 5m <packages>
GOPROXY=off GOSUMDB=off go test <packages>
```

> 历史 v1 配置且本次不迁移时作为兼容例外保留：v1 无 `fmt` 子命令且 `config verify` 会联网，日常只运行启用 `gofmt`/`goimports` 的 `run`。

- **扫描范围**：从真实 module/workspace 布局推导 package 目标，防漏扫 `pkg/`、`api/`、`tools/`、`migrations/`，防误扫前端 `node_modules`、vendor、快照或临时目录；生成 Go 代码按生成器与提交策略最小化处理。

## 2. Go / Go + Web Taskfile 公共入口规范

只暴露项目真实需要的任务，透传标志统一用 `--` 与 `CLI_ARGS`（不用 Make 风格 `fix=1`）：

| Task | 职责 | 边界 |
| --- | --- | --- |
| `task`（无参数） | 列出可发现任务（不设带副作用的 `default`） | 零副作用 |
| `task deps` | `go mod download` + 固定工具安装进 `./bin` | `GOTOOLCHAIN=local` |
| `task install` | 安装用户级 CLI（如有） | 写用户安装目录 |
| `task check` / `task check -- --fix` | 只读 format + lint + 前端 check / 显式修复 | 默认只读离线 |
| `task test` / `task test -- --cov` | 安全默认单测 / 同范围附加覆盖率 | 不执行破坏性外部操作 |
| `task generate` | 生成需提交的代码（如有） | 不静默更新锁 |
| `task release` | 构建本地产物（如有） | 禁隐式上传/发布 |

跨平台注意：用 Task `env` 映射设置 `GOOS`/`GOARCH`/`CGO_ENABLED`，不写 POSIX 专用前缀；使用 `rm`/`mkdir -p` 等命令须声明 shell 前提并在目标平台实测。
