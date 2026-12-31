pub mod client;
mod commands;
mod desktop_host;
pub mod local;
mod logging;
mod mcp;
mod migrate;

pub use commands::OutputFormat;

use clap::{Parser, Subcommand};
use conflua_domain::cli_version_line;

use crate::client::{
    default_session_id, resolve_base_url, ApiResult, ConfluaClient, ConfluaClientError,
    DEFAULT_BASE_URL,
};
use crate::commands::{
    agy, channel, codex, delivery, emit_failure, emit_success, hook, image, inbox, member, message,
    preferences, queue, room, session, task, worktree,
};

#[derive(Debug, Parser)]
#[command(
    name = "conflua",
    bin_name = "conflua",
    about = "管理 Conflua 聊天室与智能体会话。",
    disable_version_flag = true,
    disable_help_subcommand = true,
    propagate_version = false
)]
struct Cli {
    /// Show the version and exit.
    #[arg(short = 'V', long = "version", global = true)]
    version: bool,

    /// 频道 ID；频道资源操作必须指定
    #[arg(
        id = "global_channel_id",
        long = "channel-id",
        env = "CONFLUA_CHANNEL_ID",
        global = true
    )]
    channel_id: Option<String>,

    /// 绑定会话 ID；CLI 默认依次读取 CODEX_THREAD_ID 和 ANTIGRAVITY_CONVERSATION_ID
    #[arg(
        id = "global_session_id",
        long = "session-id",
        env = "CONFLUA_SESSION_ID"
    )]
    session_id: Option<String>,

    /// Conflua 服务地址
    #[arg(long = "base-url", env = "CONFLUA_URL", global = true)]
    base_url: Option<String>,

    /// 单次 HTTP 请求超时秒数。默认按操作类型自动分档（15s/60s/120s），显式设置覆盖所有请求。
    #[arg(id = "global_timeout", long = "timeout", env = "CONFLUA_HTTP_TIMEOUT")]
    timeout: Option<f64>,

    /// 输出格式；仅显式选择 json 时输出 JSON
    #[arg(
        short = 'o',
        long = "output",
        global = true,
        value_enum,
        default_value_t = OutputFormat::Text
    )]
    output: OutputFormat,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run internal runtime hooks (hidden from top-level help).
    #[command(hide = true)]
    Hook(hook::HookArgs),

    /// 启动 stdio MCP 服务，连接同一 Conflua HTTP 服务
    Mcp,

    /// Run the windowless desktop host sidecar using the D02 JSON Lines protocol.
    #[command(name = "desktop-host", hide = true)]
    DesktopHost {
        /// Native shell adapter identifier (only "tauri" is supported).
        #[arg(long)]
        shell: String,

        /// Parent native shell process ID for watchdog shutdown.
        #[arg(long = "parent-pid")]
        parent_pid: Option<u32>,

        /// Updater mode ("bridge" or "tauri").
        #[arg(long = "updater-mode", default_value = "bridge")]
        updater_mode: String,

        /// Override listening port (defaults to CONFLUA_SERVER__PORT or 9081 with fallback).
        #[arg(long)]
        port: Option<u16>,
    },

    /// 管理 Codex、Antigravity、Grok Build 和 Claude Code 的服务端会话。
    Session(session::SessionArgs),

    /// 查看与修改全局偏好及智能体运行时配置。
    Preferences(preferences::PreferencesArgs),

    /// 查询本机共享 Codex daemon 模型、会话与等待队列（不连接 Conflua 服务）。
    Codex(codex::CodexArgs),

    /// 查询本机 Antigravity CLI/ACP 会话与模型（不连接 Conflua 服务）。
    Agy(agy::AgyArgs),

    /// 按项目同级目录规范管理本机 Git worktree（不连接 Conflua 服务）。
    Worktree(worktree::WorktreeArgs),

    /// 执行数据库 schema 迁移（不连接 Conflua 服务）
    Migrate,

    /// 聊天室。
    Room(room::RoomArgs),

    /// 频道、工作目录与频道状态。
    Channel(channel::ChannelArgs),

    /// 成员和会话。
    Member(member::MemberArgs),

    /// 消息和发布。
    Message(message::MessageArgs),

    /// 频道任务。
    Task(task::TaskArgs),

    /// 查询和清空当前有效消息队列。
    Queue(queue::QueueArgs),

    /// 查询持久投递。
    Delivery(delivery::DeliveryArgs),

    /// 上传图片并定位图片读取地址。
    Image(image::ImageArgs),

    /// 外部非托管会话收件箱拉取、确认与事件驱动等待。
    Inbox(inbox::InboxArgs),
}

fn build_client_with_default_session(
    session_id: Option<String>,
    base_url: Option<&str>,
    timeout: Option<f64>,
    channel_id: Option<String>,
    validate_url: bool,
    use_default_session: bool,
) -> Result<ConfluaClient, ConfluaClientError> {
    let resolved_session = if use_default_session {
        session_id.or_else(default_session_id)
    } else {
        session_id
    };
    let resolved_base = resolve_base_url(base_url);
    let resolved_base = if resolved_base.is_empty() {
        DEFAULT_BASE_URL.to_string()
    } else {
        resolved_base
    };
    ConfluaClient::new(
        resolved_base,
        timeout,
        resolved_session,
        channel_id,
        validate_url,
    )
}

fn build_client(
    session_id: Option<String>,
    base_url: Option<&str>,
    timeout: Option<f64>,
    channel_id: Option<String>,
    validate_url: bool,
) -> Result<ConfluaClient, ConfluaClientError> {
    build_client_with_default_session(
        session_id,
        base_url,
        timeout,
        channel_id,
        validate_url,
        true,
    )
}

fn output_from_raw_args() -> OutputFormat {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if (arg == "-o" || arg == "--output") && i + 1 < args.len() {
            if args[i + 1] == "json" {
                return OutputFormat::Json;
            }
            if args[i + 1] == "text" {
                return OutputFormat::Text;
            }
            i += 1;
        } else if let Some(val) = arg.strip_prefix("--output=") {
            if val == "json" {
                return OutputFormat::Json;
            }
            if val == "text" {
                return OutputFormat::Text;
            }
        }
        i += 1;
    }
    OutputFormat::Text
}

fn finish_api(result: Result<ApiResult, ConfluaClientError>, output: OutputFormat) -> i32 {
    match result {
        Ok(res) => {
            emit_success(&res, output);
            0
        }
        Err(err) => {
            emit_failure(&err, output);
            err.exit_code
        }
    }
}

fn finish_opt_api(
    result: Result<Option<ApiResult>, ConfluaClientError>,
    output: OutputFormat,
) -> i32 {
    match result {
        Ok(Some(res)) => {
            emit_success(&res, output);
            0
        }
        Ok(None) => 0,
        Err(err) => {
            emit_failure(&err, output);
            err.exit_code
        }
    }
}

#[tokio::main]
async fn main() {
    let cli = match Cli::try_parse() {
        Ok(parsed) => parsed,
        Err(err) => {
            let exit_code = err.exit_code();
            let raw_args_empty = std::env::args_os().len() <= 1;
            if exit_code == 2 && !raw_args_empty {
                let output = output_from_raw_args();
                let failure =
                    ConfluaClientError::new(2, "invalid_arguments", err.to_string().trim());
                emit_failure(&failure, output);
            } else {
                let _ = err.print();
            }
            std::process::exit(exit_code);
        }
    };

    if cli.version {
        println!("{}", cli_version_line());
        return;
    }

    // Defer global subscriber initialization for `desktop-host` so it can attach
    // the rotating `~/.conflua/logs/conflua.log` writer before any tracing event,
    // and skip it for hidden `hook` commands to stay silent and fast.
    if !matches!(
        cli.command,
        Some(Commands::DesktopHost { .. } | Commands::Hook(_))
    ) {
        logging::init_stderr_logging();
    }

    let output = cli.output;
    let client_session = cli.session_id;
    let client_base = cli.base_url;
    let client_timeout = cli.timeout;
    let client_channel = cli.channel_id;
    let exit_code = match cli.command {
        None => {
            use clap::CommandFactory;
            let _ = Cli::command().print_help();
            println!();
            0
        }
        Some(Commands::Hook(args)) => hook::run(args),
        Some(Commands::Migrate) => migrate::run(output).await,
        Some(Commands::Mcp) => match build_client_with_default_session(
            client_session,
            client_base.as_deref(),
            client_timeout,
            client_channel,
            true,
            false,
        ) {
            Ok(client) => mcp::run(client).await,
            Err(err) => {
                emit_failure(&err, output);
                err.exit_code
            }
        },
        Some(Commands::DesktopHost {
            shell,
            parent_pid,
            updater_mode,
            port,
        }) => desktop_host::run(&shell, parent_pid, &updater_mode, port).await,
        Some(Commands::Codex(args)) => finish_opt_api(codex::run(args, output), output),
        Some(Commands::Agy(args)) => finish_opt_api(agy::run(args, output), output),
        Some(Commands::Worktree(args)) => finish_api(worktree::run(args), output),
        Some(cmd) => {
            let effective_http_timeout = match &cmd {
                Commands::Inbox(inbox::InboxArgs {
                    command: inbox::InboxCommand::Wait { .. },
                }) => None,
                _ => client_timeout,
            };
            match build_client(
                client_session,
                client_base.as_deref(),
                effective_http_timeout,
                client_channel,
                true,
            ) {
                Err(err) => {
                    emit_failure(&err, output);
                    err.exit_code
                }
                Ok(client) => match cmd {
                    Commands::Room(args) => finish_api(room::run(&client, args).await, output),
                    Commands::Channel(args) => {
                        finish_api(channel::run(&client, args).await, output)
                    }
                    Commands::Member(args) => finish_api(member::run(&client, args).await, output),
                    Commands::Message(args) => {
                        finish_api(message::run(&client, args).await, output)
                    }
                    Commands::Task(args) => finish_api(task::run(&client, args).await, output),
                    Commands::Queue(args) => finish_api(queue::run(&client, args).await, output),
                    Commands::Delivery(args) => {
                        finish_api(delivery::run(&client, args).await, output)
                    }
                    Commands::Image(args) => finish_api(image::run(&client, args).await, output),
                    Commands::Inbox(args) => finish_api(inbox::run(&client, args).await, output),
                    Commands::Session(args) => {
                        finish_api(session::run(&client, args).await, output)
                    }
                    Commands::Preferences(args) => {
                        finish_api(preferences::run(&client, args).await, output)
                    }
                    _ => unreachable!(),
                },
            }
        }
    };

    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_command_tree_passes_clap_debug_assert() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn cli_parses_global_output_before_and_after_subcommand() {
        let before = Cli::try_parse_from(["conflua", "-o", "json", "room", "list"]).unwrap();
        assert_eq!(before.output, OutputFormat::Json);

        let after = Cli::try_parse_from(["conflua", "room", "list", "-o", "json"]).unwrap();
        assert_eq!(after.output, OutputFormat::Json);

        let eq = Cli::try_parse_from(["conflua", "migrate", "--output=json"]).unwrap();
        assert_eq!(eq.output, OutputFormat::Json);
    }

    #[test]
    fn cli_parses_version_and_all_14_command_groups() {
        assert!(
            Cli::try_parse_from(["conflua", "--version"])
                .unwrap()
                .version
        );
        assert!(Cli::try_parse_from(["conflua", "-V"]).unwrap().version);

        for argv in [
            vec!["conflua", "room", "list"],
            vec!["conflua", "channel", "list", "r1"],
            vec!["conflua", "member", "tree", "--channel-id", "c1"],
            vec!["conflua", "message", "list", "--channel-id", "c1"],
            vec!["conflua", "task", "list", "--channel-id", "c1"],
            vec!["conflua", "queue", "list", "--channel-id", "c1"],
            vec!["conflua", "delivery", "list", "m1", "--channel-id", "c1"],
            vec!["conflua", "image", "read", "img1", "--channel-id", "c1"],
            vec!["conflua", "inbox", "pull", "--channel-id", "c1"],
            vec![
                "conflua",
                "inbox",
                "ack",
                "--channel-id",
                "c1",
                "--up-to-seq",
                "3",
            ],
            vec![
                "conflua",
                "inbox",
                "wait",
                "--channel-id",
                "c1",
                "--timeout",
                "5",
                "--watch-tasks",
                "--task-id",
                "t1",
                "--auto-ack",
                "-o",
                "json",
            ],
            vec![
                "conflua",
                "member",
                "add",
                "--channel-id",
                "c1",
                "--name",
                "lead",
                "--session-id",
                "0194f1c1-1111-7000-8000-000000000001",
                "--hosting-mode",
                "external",
            ],
            vec![
                "conflua",
                "member",
                "update",
                "m1",
                "--channel-id",
                "c1",
                "--hosting-mode",
                "managed",
            ],
            vec!["conflua", "session", "models"],
            vec!["conflua", "preferences", "get"],
            vec!["conflua", "codex", "models"],
            vec!["conflua", "agy", "models"],
            vec!["conflua", "worktree", "create", "feat-1"],
            vec!["conflua", "migrate"],
            vec!["conflua", "mcp"],
            vec!["conflua", "desktop-host", "--shell", "tauri"],
        ] {
            assert!(
                Cli::try_parse_from(&argv).is_ok(),
                "failed parsing {argv:?}"
            );
        }
    }

    #[test]
    fn cli_parses_subcommand_channel_id_and_capability_flags() {
        let parsed = Cli::try_parse_from([
            "conflua",
            "message",
            "publish",
            "--channel-id",
            "ch-9",
            "--publication-id",
            "pub-1",
            "--content",
            "hello",
            "--mention",
            "m1",
            "--skill",
            "flow=Flow Skill",
            "--mcp-server",
            "conflua",
        ])
        .unwrap();
        assert!(matches!(parsed.command, Some(Commands::Message(_))));
    }

    #[test]
    fn cli_parses_positional_uuid_session_subcommands_without_global_session_collision() {
        let sid = "a853edae-e83f-4509-8dcf-6c8f13b9ce53";
        let caller_sid = "11111111-2222-4333-8444-555555555555";
        for argv in [
            vec!["conflua", "codex", "session", "get", sid],
            vec!["conflua", "codex", "queue", "list", sid],
            vec!["conflua", "agy", "session", "get", sid],
            vec!["conflua", "session", "get", sid],
            vec!["conflua", "--session-id", caller_sid, "session", "get", sid],
            vec!["conflua", "session", "rename", sid, "--name", "Renamed"],
            vec!["conflua", "session", "close", sid],
            vec!["conflua", "session", "bindings", sid],
            vec![
                "conflua",
                "member",
                "bind",
                "m1",
                "--channel-id",
                "c1",
                "--session-id",
                sid,
            ],
            vec![
                "conflua",
                "member",
                "model-update",
                "m1",
                "--channel-id",
                "c1",
                "--session-id",
                sid,
                "--model",
                "gpt-5.4",
            ],
        ] {
            let parsed = Cli::try_parse_from(&argv);
            assert!(parsed.is_ok(), "failed parsing {argv:?}: {parsed:?}");
        }
    }

    #[test]
    fn cli_isolates_root_session_id_and_timeout_from_subcommand_flags() {
        let caller_sid = "0194f1c1-1111-7000-8000-000000000001";
        let target_sid = "0194f1c1-2222-7000-8000-000000000002";

        let add_model = Cli::try_parse_from([
            "conflua",
            "--session-id",
            caller_sid,
            "member",
            "add",
            "--channel-id",
            "ch1",
            "--name",
            "worker",
            "--model",
            "gpt-5.4",
        ])
        .unwrap();
        assert_eq!(add_model.session_id.as_deref(), Some(caller_sid));
        match add_model.command {
            Some(Commands::Member(member::MemberArgs {
                command:
                    member::MemberCommand::Add {
                        session_id, model, ..
                    },
            })) => {
                assert_eq!(session_id, None);
                assert_eq!(model.as_deref(), Some("gpt-5.4"));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let add_existing = Cli::try_parse_from([
            "conflua",
            "--session-id",
            caller_sid,
            "member",
            "add",
            "--channel-id",
            "ch1",
            "--name",
            "lead",
            "--session-id",
            target_sid,
            "--hosting-mode",
            "external",
        ])
        .unwrap();
        assert_eq!(add_existing.session_id.as_deref(), Some(caller_sid));
        match add_existing.command {
            Some(Commands::Member(member::MemberArgs {
                command: member::MemberCommand::Add { session_id, .. },
            })) => {
                assert_eq!(session_id.as_deref(), Some(target_sid));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let wait_default = Cli::try_parse_from([
            "conflua",
            "--timeout",
            "0.3",
            "inbox",
            "wait",
            "--channel-id",
            "ch1",
        ])
        .unwrap();
        assert_eq!(wait_default.timeout, Some(0.3));
        match wait_default.command {
            Some(Commands::Inbox(inbox::InboxArgs {
                command: inbox::InboxCommand::Wait { timeout, .. },
            })) => {
                assert!((timeout - 300.0).abs() < f64::EPSILON);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let wait_explicit = Cli::try_parse_from([
            "conflua",
            "--timeout",
            "10",
            "inbox",
            "wait",
            "--channel-id",
            "ch1",
            "--timeout",
            "45",
        ])
        .unwrap();
        assert_eq!(wait_explicit.timeout, Some(10.0));
        match wait_explicit.command {
            Some(Commands::Inbox(inbox::InboxArgs {
                command: inbox::InboxCommand::Wait { timeout, .. },
            })) => {
                assert!((timeout - 45.0).abs() < f64::EPSILON);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let add_new_default = Cli::try_parse_from([
            "conflua",
            "member",
            "add",
            "--channel-id",
            "ch1",
            "--name",
            "worker",
            "--new",
            "--runtime",
            "antigravity",
        ])
        .unwrap();
        match add_new_default.command {
            Some(Commands::Member(member::MemberArgs {
                command:
                    member::MemberCommand::Add {
                        new_session, model, ..
                    },
            })) => {
                assert!(new_session);
                assert_eq!(model, None);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let session_default = Cli::try_parse_from([
            "conflua",
            "session",
            "create",
            "--cwd",
            "/tmp/ws",
            "--runtime",
            "codex",
        ])
        .unwrap();
        match session_default.command {
            Some(Commands::Session(session::SessionArgs {
                command: session::SessionCommand::Create { model, .. },
            })) => {
                assert_eq!(model, None);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let prefs_upd = Cli::try_parse_from([
            "conflua",
            "preferences",
            "update",
            "--codex-default-model",
            "gpt-5.4",
            "--codex-model-reasoning-efforts",
            r#"{"gpt-5.4":"high"}"#,
        ])
        .unwrap();
        match prefs_upd.command {
            Some(Commands::Preferences(preferences::PreferencesArgs {
                command: preferences::PreferencesCommand::Update(u),
            })) => {
                assert_eq!(u.codex_default_model.as_deref(), Some("gpt-5.4"));
                assert_eq!(
                    u.codex_model_reasoning_efforts.as_deref(),
                    Some(r#"{"gpt-5.4":"high"}"#)
                );
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
