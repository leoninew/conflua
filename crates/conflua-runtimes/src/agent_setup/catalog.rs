use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use conflua_domain::models::AgentRuntime;

use super::types::{
    AgentAlternativeInstall, AgentInstallGuide, AgentInstallShell, AgentPrerequisite,
    AgentRecommendedInstall, AgentSetupPlatform,
};

pub const GIT_BASH_DOCS_URL: &str = "https://git-scm.com/downloads/win";

#[derive(Debug, Clone)]
pub struct PlatformInstallSpec {
    pub shell: AgentInstallShell,
    pub script_url: &'static str,
    pub display_command: &'static str,
    pub source_domain: &'static str,
    pub target_dir: &'static str,
    pub requires_node: bool,
    pub alternatives: Vec<AgentAlternativeInstall>,
}

#[derive(Debug, Clone)]
pub struct AgentCatalogEntry {
    pub runtime: AgentRuntime,
    pub default_command: &'static str,
    pub docs_url: &'static str,
    pub login_args: &'static [&'static str],
    pub login_command: &'static str,
    pub verify_command: &'static str,
    pub extra_install_env: Vec<(&'static str, &'static str)>,
}

pub fn detect_platform() -> AgentSetupPlatform {
    if cfg!(windows) {
        AgentSetupPlatform::Windows
    } else if cfg!(target_os = "macos") {
        AgentSetupPlatform::Macos
    } else {
        AgentSetupPlatform::Linux
    }
}

pub fn get_catalog_entry(runtime: AgentRuntime) -> AgentCatalogEntry {
    match runtime {
        AgentRuntime::Codex => AgentCatalogEntry {
            runtime,
            default_command: "codex",
            docs_url: "https://developers.openai.com/codex/cli/",
            login_args: &["login"],
            login_command: "codex login",
            verify_command: "codex login status",
            extra_install_env: vec![("CODEX_NON_INTERACTIVE", "1")],
        },
        AgentRuntime::Antigravity => AgentCatalogEntry {
            runtime,
            default_command: "agy",
            docs_url: "https://antigravity.google/docs/getting-started?tab=cli",
            login_args: &[],
            login_command: "agy",
            verify_command: "agy --version",
            extra_install_env: Vec::new(),
        },
        AgentRuntime::Grok => AgentCatalogEntry {
            runtime,
            default_command: "grok",
            docs_url: "https://docs.x.ai/build/overview",
            login_args: &["login"],
            login_command: "grok login",
            verify_command: "grok --version",
            extra_install_env: Vec::new(),
        },
        AgentRuntime::Claude => AgentCatalogEntry {
            runtime,
            default_command: "claude",
            docs_url: "https://docs.anthropic.com/en/docs/claude-code/overview",
            login_args: &[],
            login_command: "claude",
            verify_command: "claude auth status",
            extra_install_env: Vec::new(),
        },
    }
}

fn alt(id: &str, command: &str, requires_node: bool) -> AgentAlternativeInstall {
    AgentAlternativeInstall {
        id: id.to_string(),
        command: command.to_string(),
        requires_node,
    }
}

pub fn get_platform_spec(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
) -> PlatformInstallSpec {
    match (runtime, platform) {
        (AgentRuntime::Codex, AgentSetupPlatform::Windows) => PlatformInstallSpec {
            shell: AgentInstallShell::Powershell,
            script_url: "https://chatgpt.com/codex/install.ps1",
            display_command: "powershell -ExecutionPolicy ByPass -c \"irm https://chatgpt.com/codex/install.ps1 | iex\"",
            source_domain: "chatgpt.com",
            target_dir: r"%LOCALAPPDATA%\Programs\OpenAI\Codex\bin",
            requires_node: false,
            alternatives: vec![alt("npm", "npm install -g @openai/codex", true)],
        },
        (AgentRuntime::Codex, AgentSetupPlatform::Macos) => PlatformInstallSpec {
            shell: AgentInstallShell::Sh,
            script_url: "https://chatgpt.com/codex/install.sh",
            display_command: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
            source_domain: "chatgpt.com",
            target_dir: "~/.local/bin",
            requires_node: false,
            alternatives: vec![
                alt("brew", "brew install --cask codex", false),
                alt("npm", "npm install -g @openai/codex", true),
            ],
        },
        (AgentRuntime::Codex, AgentSetupPlatform::Linux) => PlatformInstallSpec {
            shell: AgentInstallShell::Sh,
            script_url: "https://chatgpt.com/codex/install.sh",
            display_command: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
            source_domain: "chatgpt.com",
            target_dir: "~/.local/bin",
            requires_node: false,
            alternatives: vec![alt("npm", "npm install -g @openai/codex", true)],
        },
        (AgentRuntime::Antigravity, AgentSetupPlatform::Windows) => PlatformInstallSpec {
            shell: AgentInstallShell::Powershell,
            script_url: "https://antigravity.google/cli/install.ps1",
            display_command: "irm https://antigravity.google/cli/install.ps1 | iex",
            source_domain: "antigravity.google",
            target_dir: r"%LOCALAPPDATA%\agy\bin",
            requires_node: false,
            alternatives: Vec::new(),
        },
        (AgentRuntime::Antigravity, AgentSetupPlatform::Macos | AgentSetupPlatform::Linux) => {
            PlatformInstallSpec {
                shell: AgentInstallShell::Bash,
                script_url: "https://antigravity.google/cli/install.sh",
                display_command: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
                source_domain: "antigravity.google",
                target_dir: "~/.local/bin",
                requires_node: false,
                alternatives: Vec::new(),
            }
        }
        (AgentRuntime::Grok, AgentSetupPlatform::Windows) => PlatformInstallSpec {
            shell: AgentInstallShell::Powershell,
            script_url: "https://x.ai/cli/unified/install.ps1",
            display_command: "irm https://x.ai/cli/unified/install.ps1 | iex",
            source_domain: "x.ai",
            target_dir: r"%USERPROFILE%\.grok\bin",
            requires_node: false,
            alternatives: vec![alt("npm", "npm install -g @xai-official/grok", true)],
        },
        (AgentRuntime::Grok, AgentSetupPlatform::Macos | AgentSetupPlatform::Linux) => {
            PlatformInstallSpec {
                shell: AgentInstallShell::Bash,
                script_url: "https://x.ai/cli/unified/install.sh",
                display_command: "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
                source_domain: "x.ai",
                target_dir: "~/.grok/bin",
                requires_node: false,
                alternatives: vec![alt("npm", "npm install -g @xai-official/grok", true)],
            }
        }
        (AgentRuntime::Claude, AgentSetupPlatform::Windows) => PlatformInstallSpec {
            shell: AgentInstallShell::Powershell,
            script_url: "https://claude.ai/install.ps1",
            display_command: "irm https://claude.ai/install.ps1 | iex",
            source_domain: "claude.ai",
            target_dir: r"%USERPROFILE%\.local\bin",
            requires_node: false,
            alternatives: vec![
                alt("winget", "winget install Anthropic.ClaudeCode", false),
                alt("npm", "npm install -g @anthropic-ai/claude-code", true),
            ],
        },
        (AgentRuntime::Claude, AgentSetupPlatform::Macos) => PlatformInstallSpec {
            shell: AgentInstallShell::Bash,
            script_url: "https://claude.ai/install.sh",
            display_command: "curl -fsSL https://claude.ai/install.sh | bash",
            source_domain: "claude.ai",
            target_dir: "~/.local/bin",
            requires_node: false,
            alternatives: vec![
                alt("brew", "brew install --cask claude-code", false),
                alt("npm", "npm install -g @anthropic-ai/claude-code", true),
            ],
        },
        (AgentRuntime::Claude, AgentSetupPlatform::Linux) => PlatformInstallSpec {
            shell: AgentInstallShell::Bash,
            script_url: "https://claude.ai/install.sh",
            display_command: "curl -fsSL https://claude.ai/install.sh | bash",
            source_domain: "claude.ai",
            target_dir: "~/.local/bin",
            requires_node: false,
            alternatives: vec![alt("npm", "npm install -g @anthropic-ai/claude-code", true)],
        },
    }
}

pub fn runtime_for_command_name(command_name: &str) -> Option<AgentRuntime> {
    let trimmed = command_name.trim().to_lowercase();
    let base = trimmed.strip_suffix(".exe").unwrap_or(&trimmed);
    match base {
        "codex" => Some(AgentRuntime::Codex),
        "agy" => Some(AgentRuntime::Antigravity),
        "grok" => Some(AgentRuntime::Grok),
        "claude" => Some(AgentRuntime::Claude),
        _ => None,
    }
}

pub fn build_install_guide(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
) -> AgentInstallGuide {
    let entry = get_catalog_entry(runtime);
    let spec = get_platform_spec(runtime, platform);
    AgentInstallGuide {
        docs_url: entry.docs_url.to_string(),
        recommended: AgentRecommendedInstall {
            id: "native".to_string(),
            shell: spec.shell,
            command: spec.display_command.to_string(),
            source_domain: spec.source_domain.to_string(),
            target_dir: spec.target_dir.to_string(),
            requires_node: spec.requires_node,
        },
        alternatives: spec.alternatives,
        login_command: entry.login_command.to_string(),
        verify_command: entry.verify_command.to_string(),
    }
}

fn find_in_path(name: &str, env: &BTreeMap<String, String>) -> Option<PathBuf> {
    let path_var = env.get("PATH").or_else(|| env.get("Path"))?;
    let sep = if cfg!(windows) { ';' } else { ':' };
    for dir in path_var.split(sep).filter(|s| !s.is_empty()) {
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let exe = Path::new(dir).join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn has_windows_git_bash(env: &BTreeMap<String, String>) -> bool {
    if let Some(configured) = env
        .get("CLAUDE_CODE_GIT_BASH_PATH")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if Path::new(configured).is_file() {
            return true;
        }
    }
    if find_in_path("git", env).is_some() {
        return true;
    }
    let mut roots = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(val) = env
            .get(var)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            roots.push(PathBuf::from(val).join("Git"));
        }
    }
    if let Some(local) = env
        .get("LOCALAPPDATA")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        roots.push(PathBuf::from(local).join("Programs").join("Git"));
    }
    if roots.is_empty() {
        roots.push(PathBuf::from(r"C:\Program Files\Git"));
        roots.push(PathBuf::from(r"C:\Program Files (x86)\Git"));
    }
    for root in roots {
        if root.join("bin").join("bash.exe").is_file()
            || root.join("usr").join("bin").join("bash.exe").is_file()
        {
            return true;
        }
    }
    false
}

pub fn check_prerequisites(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
    env: &BTreeMap<String, String>,
) -> Vec<AgentPrerequisite> {
    if runtime == AgentRuntime::Claude && platform == AgentSetupPlatform::Windows {
        return vec![AgentPrerequisite {
            id: "git-bash".to_string(),
            satisfied: has_windows_git_bash(env),
            required: true,
            docs_url: GIT_BASH_DOCS_URL.to_string(),
        }];
    }
    Vec::new()
}
