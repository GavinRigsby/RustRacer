// Pre/Post execution hooks for setup and cleanup
// Allows running commands before and after the test execution

use anyhow::{Context, Result};
use std::process::Command;
use tracing::{debug, info};

/// Run a shell command as a hook
/// 
/// # Arguments
/// * `command` - The shell command to execute
/// * `label` - A label for logging (e.g., "before", "after")
/// 
/// # Returns
/// * `Ok(())` if the command succeeds (exit code 0)
/// * `Err` if the command fails or cannot be executed
pub fn run_hook(command: &str, label: &str) -> Result<()> {
    info!("Running {} hook: {}", label, command);
    println!("🔧 Running {} hook: {}", label, command);
    
    let output = execute_shell_command(command)
        .with_context(|| format!("Failed to execute {} hook", label))?;
    
    if output.status.success() {
        debug!("{} hook completed successfully", label);
        if !output.stdout.is_empty() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            debug!("{} hook stdout: {}", label, stdout.trim());
        }
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        
        let exit_code = output.status.code().unwrap_or(-1);
        
        anyhow::bail!(
            "{} hook failed with exit code {}\nStdout: {}\nStderr: {}",
            label,
            exit_code,
            stdout.trim(),
            stderr.trim()
        )
    }
}

/// Execute a shell command based on the platform
#[cfg(windows)]
fn execute_shell_command(command: &str) -> Result<std::process::Output> {
    Command::new("cmd")
        .args(["/C", command])
        .output()
        .context("Failed to execute command via cmd.exe")
}

#[cfg(not(windows))]
fn execute_shell_command(command: &str) -> Result<std::process::Output> {
    Command::new("sh")
        .args(["-c", command])
        .output()
        .context("Failed to execute command via sh")
}

/// Run a hook and continue even if it fails (with warning)
pub fn run_hook_optional(command: &str, label: &str) -> bool {
    match run_hook(command, label) {
        Ok(_) => {
            println!("   ✅ {} hook completed", label);
            true
        }
        Err(e) => {
            eprintln!("   ⚠️  {} hook failed: {}", label, e);
            false
        }
    }
}

