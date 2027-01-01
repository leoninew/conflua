use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::acp::antigravity::ANTIGRAVITY_CHILD_ENV;
use crate::claude::resolve_claude_command;
use crate::codex::{resolve_codex_command, write_codex_config};
use crate::process::{
    apply_clean_std_env, child_environment, configure_process_group, terminate_process_tree,
};

use super::sync::PluginSyncHost;

const OUTPUT_SUMMARY_LIMIT: usize = 300;
const OUTPUT_SUMMARY_LINES: usize = 3;

pub(crate) fn summarize_output(stderr: &str, stdout: &str) -> String {
    let text = if !stderr.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .take(OUTPUT_SUMMARY_LINES)
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let summary = lines.join(" | ");
    if summary.chars().count() > OUTPUT_SUMMARY_LIMIT {
        let mut truncated: String = summary.chars().take(OUTPUT_SUMMARY_LIMIT - 3).collect();
        truncated.push_str("...");
        truncated
    } else {
        summary
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HostCliFailure {
    pub message: String,
    pub raw_output: String,
}

impl HostCliFailure {
    fn from_message(message: String) -> Self {
        Self {
            raw_output: message.clone(),
            message,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HostCli {
    pub host: PluginSyncHost,
    pub executable: String,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub deadline: Instant,
    pub command_timeout: Duration,
}

impl HostCli {
    pub fn timeout(&self, reserve: Duration) -> Result<Duration, String> {
        let now = Instant::now();
        let remaining_to_deadline = self.deadline.saturating_duration_since(now);
        if remaining_to_deadline <= reserve {
            return Err(format!(
                "{} plugin synchronization deadline reached",
                self.host.as_str()
            ));
        }
        let budget = remaining_to_deadline - reserve;
        Ok(budget.min(self.command_timeout))
    }

    pub fn build_command(&self, args: &[&str]) -> Result<Vec<String>, String> {
        let mut command = Vec::with_capacity(args.len() + 2);
        command.push(self.executable.clone());
        command.extend(args.iter().map(|s| (*s).to_string()));
        let merged_env = self.merged_env();

        match self.host {
            PluginSyncHost::Codex => {
                resolve_codex_command(&command, &merged_env).map_err(|err| err.to_string())
            }
            PluginSyncHost::Grok => {
                let mut out = Vec::with_capacity(args.len() + 2);
                out.push(self.executable.clone());
                out.push("--no-auto-update".to_string());
                out.extend(args.iter().map(|s| (*s).to_string()));
                Ok(out)
            }
            PluginSyncHost::Claude => {
                resolve_claude_command(&command).map_err(|err| err.to_string())
            }
            PluginSyncHost::Agy => {
                let ext = Path::new(&self.executable)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                if matches!(ext.as_deref(), Some("cmd" | "bat" | "ps1")) {
                    return Err(format!(
                        "Expected a native {} executable",
                        self.host.as_str()
                    ));
                }
                Ok(command)
            }
        }
    }

    pub(crate) fn merged_env(&self) -> BTreeMap<String, String> {
        let mut overrides = BTreeMap::new();
        if self.host == PluginSyncHost::Agy {
            for (k, v) in ANTIGRAVITY_CHILD_ENV {
                overrides.insert((*k).to_string(), (*v).to_string());
            }
        }
        for (k, v) in &self.env {
            overrides.insert(k.clone(), v.clone());
        }
        child_environment(Some(&overrides))
    }

    pub fn run(&self, args: &[&str]) -> Result<String, String> {
        self.run_with_reserve(args, Duration::ZERO)
    }

    pub(crate) fn run_detailed(&self, args: &[&str]) -> Result<String, HostCliFailure> {
        self.run_with_reserve_detailed(args, Duration::ZERO)
    }

    pub fn run_with_reserve(&self, args: &[&str], reserve: Duration) -> Result<String, String> {
        self.run_with_reserve_detailed(args, reserve)
            .map_err(|err| err.message)
    }

    pub(crate) fn run_with_reserve_detailed(
        &self,
        args: &[&str],
        reserve: Duration,
    ) -> Result<String, HostCliFailure> {
        let timeout = self
            .timeout(reserve)
            .map_err(HostCliFailure::from_message)?;
        let argv = self
            .build_command(args)
            .map_err(HostCliFailure::from_message)?;
        let Some((program, rest)) = argv.split_first() else {
            return Err(HostCliFailure::from_message(
                "empty host CLI command".into(),
            ));
        };
        let env = self.merged_env();

        let mut cmd = Command::new(program);
        cmd.args(rest)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_clean_std_env(&mut cmd, &env);
        configure_process_group(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| {
            HostCliFailure::from_message(format!("spawn {} failed: {err}", self.host.as_str()))
        })?;
        let pid = child.id();

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let stdout_handle = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout_pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        });
        let stderr_handle = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr_pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        });

        let wait_deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= wait_deadline {
                        terminate_process_tree(pid, Duration::from_millis(100));
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = stdout_handle.join();
                        let _ = stderr_handle.join();
                        return Err(HostCliFailure::from_message(format!(
                            "{} {} timed out after {:.1}s",
                            self.host.as_str(),
                            args.iter().take(3).copied().collect::<Vec<_>>().join(" "),
                            timeout.as_secs_f64()
                        )));
                    }
                    thread::sleep(Duration::from_millis(15));
                }
                Err(err) => {
                    terminate_process_tree(pid, Duration::from_millis(100));
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(HostCliFailure::from_message(format!(
                        "wait {} failed: {err}",
                        self.host.as_str()
                    )));
                }
            }
        };

        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();

        if !status.success() {
            let code = status.code().unwrap_or(-1);
            let detail = summarize_output(&stderr, &stdout);
            let prefix = args.iter().take(3).copied().collect::<Vec<_>>().join(" ");
            let mut message = format!("{prefix} exited with status {code}");
            if !detail.is_empty() {
                message.push_str(": ");
                message.push_str(&detail);
            }
            let raw_output = if stderr.is_empty() {
                stdout
            } else if stdout.is_empty() {
                stderr
            } else {
                format!("{stderr}\n{stdout}")
            };
            return Err(HostCliFailure {
                message,
                raw_output,
            });
        }
        Ok(stdout)
    }

    pub fn query(&self, args: &[&str]) -> Result<Value, String> {
        let mut with_json = Vec::with_capacity(args.len() + 1);
        with_json.extend_from_slice(args);
        with_json.push("--json");
        let stdout = self.run(&with_json)?;
        serde_json::from_str(&stdout).map_err(|err| {
            format!(
                "invalid JSON from {} {}: {err}",
                self.host.as_str(),
                args.join(" ")
            )
        })
    }

    pub fn write_codex_config(&self, key: &str, value: Value) -> Result<(), String> {
        let timeout = self.timeout(Duration::ZERO)?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| format!("build codex config runtime: {err}"))?;
        let env_overrides = if self.env.is_empty() {
            None
        } else {
            Some(&self.env)
        };
        rt.block_on(write_codex_config(
            &self.executable,
            key,
            value,
            env_overrides,
            timeout,
        ))
        .map_err(|err| err.to_string())
    }
}
