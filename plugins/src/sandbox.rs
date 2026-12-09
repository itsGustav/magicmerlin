//! Plugin execution sandbox.
//!
//! Provides `SandboxConfig` (workspace root, allow/deny lists, network access, env var
//! restrictions), `SandboxedCommand` (a `std::process::Command` wrapper that enforces
//! sandbox restrictions), and `execute_in_sandbox()` (runs a command within the sandbox
//! and returns a `SandboxResult`).

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

/// Configuration for the plugin execution sandbox.
#[derive(Debug, Clone)]
pub struct SandboxConfig {
    /// Root directory that plugin scripts may access.
    pub workspace_root: PathBuf,
    /// If `Some`, only these binaries may be executed.
    pub allowed_binaries: Option<Vec<String>>,
    /// Binaries that are always blocked.
    pub denied_binaries: Vec<String>,
    /// Whether outbound network access is permitted (advisory; OS-level enforcement
    /// is out of scope for a pure-Rust sandbox).
    pub network_access: bool,
    /// If `Some`, only these environment variables are passed to the child process.
    pub env_allowlist: Option<Vec<String>>,
    /// Environment variables stripped from the child process.
    pub env_denylist: Vec<String>,
    /// Maximum execution time in seconds.
    pub timeout_seconds: Option<u64>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            workspace_root: PathBuf::from("."),
            allowed_binaries: None,
            denied_binaries: Vec::new(),
            network_access: false,
            env_allowlist: None,
            env_denylist: Vec::new(),
            timeout_seconds: None,
        }
    }
}

/// Result of a sandboxed command execution.
#[derive(Debug, Clone)]
pub struct SandboxResult {
    /// Exit status of the child process, if it ran.
    pub status: Option<i32>,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
    /// Whether sandbox restrictions were applied.
    pub sandboxed: bool,
    /// Any sandbox policy violations detected (non-empty means execution was blocked).
    pub violations: Vec<String>,
}

/// A `std::process::Command` wrapper that enforces sandbox restrictions.
pub struct SandboxedCommand {
    config: SandboxConfig,
    binary: String,
    args: Vec<String>,
}

impl SandboxedCommand {
    /// Create a new sandboxed command for the given binary.
    pub fn new(config: &SandboxConfig, binary: &str) -> Self {
        Self {
            config: config.clone(),
            binary: binary.to_string(),
            args: Vec::new(),
        }
    }

    /// Add an argument to the command.
    pub fn arg(mut self, arg: &str) -> Self {
        self.args.push(arg.to_string());
        self
    }

    /// Add multiple arguments to the command.
    pub fn args(mut self, args: &[String]) -> Self {
        self.args.extend(args.iter().cloned());
        self
    }

    /// Execute the command within the sandbox.
    pub fn execute(self) -> Result<SandboxResult> {
        execute_in_sandbox(&self.config, &self.binary, &self.args)
    }
}

/// Validates that a file path resolves within the workspace root.
fn validate_workspace_path(workspace_root: &Path, requested_path: &Path) -> bool {
    let root = normalize_path(workspace_root);
    let requested = if requested_path.is_absolute() {
        normalize_path(requested_path)
    } else {
        normalize_path(&workspace_root.join(requested_path))
    };
    requested.starts_with(&root)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// Executes a command within the sandbox restrictions.
pub fn execute_in_sandbox(config: &SandboxConfig, binary: &str, args: &[String]) -> Result<SandboxResult> {
    let mut violations = BTreeSet::new();

    // --- Binary allow/deny list check ---
    if let Some(ref allowed) = config.allowed_binaries {
        if !allowed.contains(&binary.to_string()) {
            violations.insert(format!("binary '{binary}' not in allowed list"));
        }
    }
    if config.denied_binaries.contains(&binary.to_string()) {
        violations.insert(format!("binary '{binary}' is in deny list"));
    }

    // --- Workspace path validation ---
    if binary.contains(std::path::MAIN_SEPARATOR) {
        let bin_path = Path::new(binary);
        if !validate_workspace_path(&config.workspace_root, bin_path) {
            violations.insert(format!("binary '{binary}' is outside workspace root"));
        }
    }

    // If any violations, block execution without spawning a child process.
    if !violations.is_empty() {
        return Ok(SandboxResult {
            status: None,
            stdout: String::new(),
            stderr: violations.iter().cloned().collect::<Vec<_>>().join("\n"),
            sandboxed: true,
            violations: violations.into_iter().collect(),
        });
    }

    // --- Build the sandboxed command ---
    let mut cmd = Command::new(binary);
    cmd.args(args);

    // Working directory is the workspace root.
    cmd.current_dir(&config.workspace_root);

    // --- Environment variable filtering ---
    if let Some(ref allowlist) = config.env_allowlist {
        cmd.env_clear();
        for key in allowlist {
            if let Ok(val) = std::env::var(key) {
                cmd.env(key, val);
            }
        }
    } else {
        // Remove denied env vars from the inherited environment.
        for key in &config.env_denylist {
            cmd.env_remove(key);
        }
    }

    // Capture stdout and stderr.
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    // --- Execute ---
    let output = cmd.output().with_context(|| format!("execute sandboxed {binary}"))?;

    let status = output.status.code();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    Ok(SandboxResult {
        status,
        stdout,
        stderr,
        sandboxed: true,
        violations: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_blocks_denied_binary() {
        let config = SandboxConfig {
            denied_binaries: vec!["rm".to_string()],
            ..SandboxConfig::default()
        };
        let result = execute_in_sandbox(&config, "rm", &["-rf".to_string(), "/".to_string()])
            .expect("run");
        assert!(!result.violations.is_empty());
        assert!(result.violations[0].contains("rm"));
        assert_eq!(result.status, None);
    }

    #[test]
    fn sandbox_blocks_binary_not_in_allowlist() {
        let config = SandboxConfig {
            allowed_binaries: Some(vec!["echo".to_string()]),
            ..SandboxConfig::default()
        };
        let result = execute_in_sandbox(&config, "cat", &["/etc/passwd".to_string()])
            .expect("run");
        assert!(!result.violations.is_empty());
    }

    #[test]
    fn sandbox_allows_allowed_binary() {
        let config = SandboxConfig {
            allowed_binaries: Some(vec!["echo".to_string()]),
            ..SandboxConfig::default()
        };
        let result = execute_in_sandbox(&config, "echo", &["hello".to_string()])
            .expect("run");
        assert!(result.violations.is_empty());
        assert_eq!(result.stdout, "hello");
    }

    #[test]
    fn sandbox_validates_workspace_path() {
        let root = PathBuf::from("/workspace");
        assert!(validate_workspace_path(&root, Path::new("project/file.txt")));
        assert!(!validate_workspace_path(&root, Path::new("../etc/passwd")));
    }

    #[test]
    fn sandboxed_command_builder_works() {
        let config = SandboxConfig {
            allowed_binaries: Some(vec!["echo".to_string()]),
            ..SandboxConfig::default()
        };
        let result = SandboxedCommand::new(&config, "echo")
            .arg("sandboxed")
            .execute()
            .expect("run");
        assert!(result.violations.is_empty());
        assert_eq!(result.stdout, "sandboxed");
    }
}
