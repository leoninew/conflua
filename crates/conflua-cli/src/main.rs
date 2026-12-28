mod desktop_host;
mod mcp;
mod migrate;

use clap::{Parser, Subcommand, ValueEnum};
use conflua_domain::cli_version_line;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "conflua",
    about = "Conflua CLI (Rust PoC)",
    disable_version_flag = true,
    propagate_version = false
)]
struct Cli {
    /// Show the version and exit.
    #[arg(short = 'V', long = "version", global = true)]
    version: bool,

    /// Output format (text or json).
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
    /// Run database schema migrations without connecting to the Conflua server.
    Migrate,

    /// Run the lightweight stdio MCP JSON-RPC 2.0 server.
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

        /// Override listening port (defaults to CONFLUA_SERVER__PORT or 0).
        #[arg(long)]
        port: Option<u16>,
    },
}

fn init_stderr_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

#[tokio::main]
async fn main() {
    init_stderr_logging();

    let cli = match Cli::try_parse() {
        Ok(parsed) => parsed,
        Err(err) => {
            let exit_code = err.exit_code();
            let _ = err.print();
            std::process::exit(exit_code);
        }
    };

    if cli.version {
        println!("{}", cli_version_line());
        return;
    }

    let exit_code = match cli.command {
        None => {
            use clap::CommandFactory;
            let _ = Cli::command().print_help();
            println!();
            0
        }
        Some(Commands::Migrate) => migrate::run(cli.output).await,
        Some(Commands::Mcp) => mcp::run().await,
        Some(Commands::DesktopHost {
            shell,
            parent_pid,
            updater_mode,
            port,
        }) => desktop_host::run(&shell, parent_pid, &updater_mode, port).await,
    };

    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
