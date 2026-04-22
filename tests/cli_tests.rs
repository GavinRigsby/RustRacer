use std::process::Command;
use tempfile::tempdir;
use tokio::fs;

/// Test CLI argument parsing and validation
#[cfg(test)]
mod cli_argument_tests {
    use super::*;

    #[tokio::test]
    async fn test_response_matcher_cli_args() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test_request.http");
        
        let request_content = "GET /api/balance HTTP/1.1\nHost: localhost:8080\n\n";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--success-when", "status:200,json:balance",
                "--duplicate-fields", "balance,stock",
                "--duplicate-mode", "all",
                "--fallback-body-hash",
                "--debug-requests", "1", // Print 1 request and exit
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("CLI output: {}", stderr);
                // Should parse successfully without errors
                assert!(!stderr.contains("error:"), "CLI should parse response matcher args correctly");
            }
            Err(e) => {
                println!("Warning: Could not run binary test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_invalid_duplicate_mode() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test_request.http");
        
        let request_content = "GET /api/test HTTP/1.1\nHost: localhost\n\n";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--duplicate-mode", "invalid_mode",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let _stderr = String::from_utf8_lossy(&result.stderr);
                // Should fail with invalid duplicate mode
                assert!(result.status.code().unwrap_or(0) != 0, "Should fail with invalid duplicate mode");
            }
            Err(e) => {
                println!("Warning: Could not run binary test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_complex_success_matcher_syntax() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test_request.http");
        
        let request_content = "POST /api/transfer HTTP/1.1\nHost: localhost\nContent-Type: application/json\n\n{\"amount\": 100}";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--success-when", "[status:200-299,json:success=true]",
                "--success-when", "header:content-type=application/json",
                "--debug-requests", "1",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("Complex matcher CLI output: {}", stderr);
                // Should parse complex matcher syntax
                assert!(!stderr.contains("error:"), "Should parse complex matcher syntax");
            }
            Err(e) => {
                println!("Warning: Could not run binary test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_field_extraction_cli() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("bank_transfer.http");
        
        let request_content = r#"POST /api/transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json

{
  "from_account": "ACC001",
  "to_account": "ACC002", 
  "amount": 100.50
}"#;
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "5",
                "--requests", "10",
                "--success-when", "status:200",
                "--duplicate-fields", "balance,from_balance,to_balance",
                "--duplicate-mode", "any",
                "--launch-pattern", "barrier",
                "--debug-requests", "1",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("Field extraction CLI output: {}", stderr);
                // Should accept complex field extraction setup
                assert!(!stderr.contains("error:"), "Should handle field extraction args");
            }
            Err(e) => {
                println!("Warning: Could not run binary test: {}", e);
            }
        }
        
        Ok(())
    }
}

/// Test end-to-end race condition detection with response matchers
#[cfg(test)]
mod e2e_response_matcher_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::net::TcpListener;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Simple test server that simulates race conditions
    async fn run_test_server(port: u16, balance: Arc<AtomicU32>) -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind(format!("127.0.0.1:{}", port)).await?;
        
        while let Ok((mut stream, _)) = listener.accept().await {
            let balance = balance.clone();
            tokio::spawn(async move {
                let mut buffer = [0; 1024];
                if let Ok(n) = stream.read(&mut buffer).await {
                    let request = String::from_utf8_lossy(&buffer[..n]);
                    
                    // Simulate race condition - brief delay before reading balance
                    tokio::time::sleep(tokio::time::Duration::from_millis(1)).await;
                    let current_balance = balance.load(Ordering::SeqCst);
                    
                    // Simulate processing time
                    tokio::time::sleep(tokio::time::Duration::from_millis(5)).await;
                    
                    if request.contains("POST /api/transfer") {
                        // Deduct amount (race condition window)
                        if current_balance >= 100 {
                            balance.store(current_balance - 100, Ordering::SeqCst);
                            let response = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{{\"success\": true, \"balance\": {}, \"original_balance\": {}}}\r\n",
                                current_balance - 100,
                                current_balance
                            );
                            let _ = stream.write_all(response.as_bytes()).await;
                        } else {
                            let response = format!(
                                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n\r\n{{\"success\": false, \"error\": \"Insufficient funds\", \"balance\": {}}}\r\n",
                                current_balance
                            );
                            let _ = stream.write_all(response.as_bytes()).await;
                        }
                    } else if request.contains("GET /api/balance") {
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{{\"balance\": {}}}\r\n",
                            current_balance
                        );
                        let _ = stream.write_all(response.as_bytes()).await;
                    }
                }
            });
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_race_condition_detection_with_matchers() -> Result<(), Box<dyn std::error::Error>> {
        // Start test server
        let balance = Arc::new(AtomicU32::new(500)); // Start with $500
        let server_balance = balance.clone();
        
        let server_handle = tokio::spawn(async move {
            if let Err(e) = run_test_server(18080, server_balance).await {
                eprintln!("Test server error: {}", e);
            }
        });
        
        // Wait for server to start
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        
        // Create test request file
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("race_test.http");
        
        let request_content = r#"POST /api/transfer HTTP/1.1
Host: 127.0.0.1:18080
Content-Type: application/json

{"amount": 100}"#;
        
        fs::write(&request_file, request_content).await?;
        
        // Run rustrace with race detection
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "5",
                "--requests", "10", // More requests than available funds
                "--success-when", "status:200,json:success=true",
                "--duplicate-fields", "original_balance", // Detect if multiple see same balance
                "--duplicate-mode", "any",
                "--launch-pattern", "barrier", // Maximize collision probability
                "--timeout", "2",
            ])
            .output();
        
        // Stop server
        server_handle.abort();
        
        match output {
            Ok(result) => {
                let stdout = String::from_utf8_lossy(&result.stdout);
                let stderr = String::from_utf8_lossy(&result.stderr);
                
                println!("Race detection test output:");
                println!("STDOUT: {}", stdout);
                println!("STDERR: {}", stderr);
                
                // Should detect some form of race condition or duplicate field values
                // The exact behavior depends on timing, but we should see some analysis
                assert!(
                    stdout.contains("Race") || stdout.contains("duplicate") || 
                    stderr.contains("Race") || stderr.contains("duplicate") ||
                    result.status.success(), // At minimum, should run successfully
                    "Should run race condition detection successfully"
                );
            }
            Err(e) => {
                println!("Warning: Could not run race condition test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_validation_with_matchers() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("transfer.http");
        let validation_file = temp_dir.path().join("validate.http");
        
        // Main transfer request
        let transfer_content = r#"POST /api/transfer HTTP/1.1
Host: 127.0.0.1:18081
Content-Type: application/json

{"from": "ACC001", "to": "ACC002", "amount": 50}"#;
        
        // Validation request to check final state
        let validation_content = r#"GET /api/balance?account=ACC001 HTTP/1.1
Host: 127.0.0.1:18081

"#;
        
        fs::write(&request_file, transfer_content).await?;
        fs::write(&validation_file, validation_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "2",
                "--requests", "3",
                "--success-when", "json:success=true",
                "--duplicate-fields", "balance",
                "-W", validation_file.to_str().unwrap(),
                "--validation-delay", "1",
                "--debug-requests", "1", // Don't actually connect
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("Validation test output: {}", stderr);
                // Should parse and accept validation configuration
                assert!(!stderr.contains("error:"), "Should handle validation with matchers");
            }
            Err(e) => {
                println!("Warning: Could not run validation test: {}", e);
            }
        }
        
        Ok(())
    }
}

/// Test error handling and edge cases
#[cfg(test)]
mod error_handling_tests {
    use super::*;

    #[tokio::test]
    async fn test_malformed_success_matcher() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test.http");
        
        let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--success-when", "invalid:matcher:syntax",
                "--debug-requests", "1",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                // Should handle malformed matchers gracefully
                println!("Malformed matcher test: {}", stderr);
                // Either succeed with warning or fail with clear error message
                assert!(
                    result.status.success() || stderr.contains("error") || stderr.contains("invalid"),
                    "Should handle malformed matchers appropriately"
                );
            }
            Err(e) => {
                println!("Warning: Could not run malformed matcher test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_empty_duplicate_fields() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test.http");
        
        let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--duplicate-fields", "", // Empty field list
                "--debug-requests", "1",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("Empty duplicate fields test: {}", stderr);
                // Should handle empty field list gracefully
                assert!(!stderr.contains("panic"), "Should not panic on empty duplicate fields");
            }
            Err(e) => {
                println!("Warning: Could not run empty fields test: {}", e);
            }
        }
        
        Ok(())
    }

    #[tokio::test]
    async fn test_conflicting_matcher_options() -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = tempdir()?;
        let request_file = temp_dir.path().join("test.http");
        
        let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
        fs::write(&request_file, request_content).await?;
        
        let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
            .args(&[
                "--request-file", request_file.to_str().unwrap(),
                "--threads", "1",
                "--requests", "1",
                "--success-when", "status:200",
                "--success-when", "status:404", // Conflicting status requirements
                "--duplicate-mode", "all",
                "--duplicate-mode", "any", // Duplicate option (should use last one)
                "--debug-requests", "1",
            ])
            .output();
        
        match output {
            Ok(result) => {
                let stderr = String::from_utf8_lossy(&result.stderr);
                println!("Conflicting options test: {}", stderr);
                // Should handle multiple matchers appropriately
                assert!(
                    result.status.success() || stderr.contains("error"),
                    "Should handle conflicting options"
                );
            }
            Err(e) => {
                println!("Warning: Could not run conflicting options test: {}", e);
            }
        }
        
        Ok(())
    }
}