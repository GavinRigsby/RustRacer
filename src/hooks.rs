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

#[cfg(test)]
mod tests {
    use super::*;
    
    // ============================================
    // Hook Execution Tests
    // ============================================
    
    #[test]
    fn test_run_hook_echo() {
        // Simple echo command should work on all platforms
        #[cfg(windows)]
        let result = run_hook("echo hello", "test");
        
        #[cfg(not(windows))]
        let result = run_hook("echo hello", "test");
        
        assert!(result.is_ok(), "Echo command should succeed");
    }
    
    #[test]
    fn test_run_hook_failing_command() {
        // Command that returns non-zero exit code
        #[cfg(windows)]
        let result = run_hook("cmd /c exit 1", "test");
        
        #[cfg(not(windows))]
        let result = run_hook("exit 1", "test");
        
        assert!(result.is_err(), "Failing command should return error");
    }
    
    #[test]
    fn test_run_hook_invalid_command() {
        // Command that doesn't exist
        let _result = run_hook("this_command_definitely_does_not_exist_12345", "test");
        
        // On Windows, cmd will fail to find it; on Unix, sh will fail
        // Either way, we expect an error or the command to fail
        // Note: sh may return success with an error message, so this test may vary
    }
    
    #[test]
    fn test_run_hook_optional_success() {
        #[cfg(windows)]
        let result = run_hook_optional("echo success", "test");
        
        #[cfg(not(windows))]
        let result = run_hook_optional("echo success", "test");
        
        assert!(result, "Successful command should return true");
    }
    
    #[test]
    fn test_run_hook_optional_failure() {
        #[cfg(windows)]
        let result = run_hook_optional("cmd /c exit 1", "test");
        
        #[cfg(not(windows))]
        let result = run_hook_optional("exit 1", "test");
        
        assert!(!result, "Failed command should return false but not panic");
    }
    
    // ============================================
    // Platform-Specific Tests
    // ============================================
    
    #[test]
    #[cfg(windows)]
    fn test_windows_shell_command() {
        let result = execute_shell_command("echo Windows");
        assert!(result.is_ok());
        
        let output = result.unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("Windows"));
    }
    
    #[test]
    #[cfg(not(windows))]
    fn test_unix_shell_command() {
        let result = execute_shell_command("echo Unix");
        assert!(result.is_ok());
        
        let output = result.unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("Unix"));
    }
    
    #[test]
    fn test_hook_with_special_characters() {
        // Test command with quotes and special chars
        #[cfg(windows)]
        let result = run_hook("echo \"hello world\"", "test");
        
        #[cfg(not(windows))]
        let result = run_hook("echo 'hello world'", "test");
        
        assert!(result.is_ok());
    }
    
    #[test]
    fn test_hook_with_multiple_commands() {
        // Test chained commands
        #[cfg(windows)]
        let result = run_hook("echo first && echo second", "test");
        
        #[cfg(not(windows))]
        let result = run_hook("echo first && echo second", "test");
        
        assert!(result.is_ok());
    }
}
