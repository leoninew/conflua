# Intent / 意图：在 Conflua 插件中提供 SpecFlow

最后修改时间: 2026-12-01 15:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

用户通过现有 Conflua 插件使用 SpecFlow。保留意图、计划、实施、验证四阶段以及仓库文档约定，并使跨会话交接能直接使用 Conflua 的频道成员、工作目录和定向消息。

## Acceptance criteria / 验收标准

- A01：Conflua 插件含 `specflow` skill、相对路径可访问的模板和协作参考，以及上游 MIT 许可声明。
- A02：Conflua 频道内可根据权威计划向指定成员交接，执行者从频道工作目录开始核对，在文档记录事实后向主责回报。没有频道上下文时仍可使用同一套阶段流程。
- A03：源码安装和桌面打包沿用现有插件入口。文档说明如何在验证新入口后替换已安装的独立 SpecFlow 插件。

## Workload and decomposition / 工作量与拆分

同一会话改写 skill 和配套资料，并核对插件打包，使用一份总计划。

## User review notes / 用户审查记录

Conflua 频道消息 #21 确定插件合并与任务树为先后两项交付。消息 #23 授权先实现仓库内的插件合并，并要求适配 Conflua。
