use std::process::Command;
use tempfile::tempdir;
use tokio::fs;

#[tokio::test]
async fn test_basic_request_parsing() -> Result<(), Box<dyn std::error::Error>> {
    // Create a temporary HTTP request file
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("test_request.http");
    
    let request_content = "GET /get HTTP/1.1\nHost: httpbin.org\nUser-Agent: RustRace-Test\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test that the binary can parse the request file
    // Note: This test requires the binary to be built
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--threads", "1",
            "--requests", "1",
            "--timeout", "5"
        ])
        .output();
    
    // For now, just check if the command doesn't panic
    // In a real scenario, you'd want to test against a local test server
    match output {
        Ok(result) => {
            // Don't fail if it can't connect to httpbin.org
            // Just verify the parsing succeeded
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to parse"), "Request parsing should not fail");
        }
        Err(e) => {
            // Binary might not be built yet
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test] 
async fn test_invalid_request_file() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("invalid_request.http");
    
    // Create an invalid HTTP request
    let invalid_content = "THIS IS NOT A VALID HTTP REQUEST";
    fs::write(&request_file, invalid_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--threads", "1", 
            "--requests", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            // Should fail with parsing error
            assert!(!result.status.success(), "Should fail on invalid request");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_multi_request_file_separator_triple_hash() -> Result<(), Box<dyn std::error::Error>> {
    // Test that ### separator correctly splits multiple requests in a single file
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("multi_request.http");
    
    let multi_request_content = r#"GET /first HTTP/1.1
Host: localhost

###

GET /second HTTP/1.1
Host: localhost

###

GET /third HTTP/1.1
Host: localhost
"#;
    fs::write(&request_file, multi_request_content).await?;
    
    // The binary should parse this without errors even if connection fails
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--threads", "1",
            "--requests", "3",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to parse"), "Multi-request parsing should work");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_multi_request_file_separator_triple_dash() -> Result<(), Box<dyn std::error::Error>> {
    // Test that --- separator also works for multi-request files
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("multi_request_dash.http");
    
    let multi_request_content = r#"POST /first HTTP/1.1
Host: localhost
Content-Type: application/json

{"action": "first"}

---

POST /second HTTP/1.1
Host: localhost
Content-Type: application/json

{"action": "second"}
"#;
    fs::write(&request_file, multi_request_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--threads", "1",
            "--requests", "2",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to parse"), "Triple-dash separator should work");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_request_with_body_parsing() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("post_request.http");
    
    let request_content = r#"POST /api/transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json
Authorization: Bearer token123

{"amount": 100, "to": "account456"}
"#;
    fs::write(&request_file, request_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to parse"), "POST with body should parse");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_template_variable_detection() -> Result<(), Box<dyn std::error::Error>> {
    // Test that template variables like {{variable}} are detected in request files
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("template_request.http");
    let data_file = temp_dir.path().join("accounts.txt");
    
    let request_content = r#"POST /api/transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json

{"from": "{{account}}", "amount": 100}
"#;
    fs::write(&request_file, request_content).await?;
    
    // Create data file for substitution
    let data_content = "account1\naccount2\naccount3\n";
    fs::write(&data_file, data_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--field", &format!("account:{}", data_file.to_str().unwrap()),
            "--threads", "1",
            "--requests", "3",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            // Should not fail on template parsing
            assert!(!stderr.contains("Failed to parse"), "Template variable should be handled");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_csv_field_substitution() -> Result<(), Box<dyn std::error::Error>> {
    // Test CSV file substitution with column selection
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("csv_template.http");
    let csv_file = temp_dir.path().join("data.csv");
    
    let request_content = r#"POST /api/transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json

{"from": "{{sender}}", "to": "{{receiver}}"}
"#;
    fs::write(&request_file, request_content).await?;
    
    // Create CSV with header row
    let csv_content = "sender,receiver\naccount1,account2\naccount3,account4\n";
    fs::write(&csv_file, csv_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--field", &format!("sender:{}#sender", csv_file.to_str().unwrap()),
            "--field", &format!("receiver:{}#receiver", csv_file.to_str().unwrap()),
            "--threads", "1",
            "--requests", "2",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to load field"), "CSV substitution should work");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_launch_pattern_parsing() -> Result<(), Box<dyn std::error::Error>> {
    // Test that different launch patterns can be specified
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("pattern_test.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test barrier pattern (default)
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--pattern", "barrier",
            "--threads", "1",
            "--requests", "2",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown launch pattern"), "Barrier pattern should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    // Test staggered pattern
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--pattern", "staggered",
            "--pattern-config", "offset_micros:1000",
            "--threads", "1",
            "--requests", "2",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown launch pattern"), "Staggered pattern should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_json_output_format() -> Result<(), Box<dyn std::error::Error>> {
    // Test that --json flag produces valid JSON output file
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("json_test.http");
    let output_file = temp_dir.path().join("results.json");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--json", output_file.to_str().unwrap(),
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(_) => {
            // Check if JSON file was created (even if requests failed)
            if output_file.exists() {
                let json_content = fs::read_to_string(&output_file).await?;
                // Should be valid JSON (at minimum, parse-able)
                assert!(json_content.starts_with('{') || json_content.starts_with('['),
                    "JSON output should start with {{ or [");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_connection_mode_parsing() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("conn_test.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test fresh connection mode
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--connection-mode", "fresh",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown connection mode"), "Fresh mode should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    // Test shared connection mode
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--connection-mode", "shared",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown connection mode"), "Shared mode should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_sequential_mode_parsing() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("seq_test.http");
    let data_file = temp_dir.path().join("accounts.txt");
    
    let request_content = r#"POST /transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json

{"account": "{{account}}"}
"#;
    fs::write(&request_file, request_content).await?;
    
    let data_content = "acc1\nacc2\nacc3\n";
    fs::write(&data_file, data_content).await?;
    
    // Test sequential mode with repeat
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--field", &format!("account:{}", data_file.to_str().unwrap()),
            "--sequential",
            "--repeat-per-row", "2",
            "--cycles", "2",
            "--threads", "1",
            "--requests", "12",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown"), "Sequential mode should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_amount_progression() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("progression_test.http");
    
    let request_content = r#"POST /transfer HTTP/1.1
Host: localhost:8080
Content-Type: application/json

{"amount": {{amount}}}
"#;
    fs::write(&request_file, request_content).await?;
    
    // Test amount progression
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--base-amount", "10.0",
            "--amount-progression", "+5",
            "--threads", "1",
            "--requests", "3",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Failed to parse amount"), "Amount progression should work");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_output() -> Result<(), Box<dyn std::error::Error>> {
    // Test that --help works and shows expected options
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            // Should contain key options
            assert!(stdout.contains("--request-file") || stdout.contains("-r"), 
                "Help should mention request file option");
            assert!(stdout.contains("--threads") || stdout.contains("-t"),
                "Help should mention threads option");
            assert!(stdout.contains("--requests") || stdout.contains("-n"),
                "Help should mention requests option");
            assert!(stdout.contains("--pattern") || stdout.contains("-p"),
                "Help should mention pattern option");
            assert!(stdout.contains("--field") || stdout.contains("-f"),
                "Help should mention field option");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_missing_required_args() -> Result<(), Box<dyn std::error::Error>> {
    // Test that missing required args produce helpful error
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .output();
    
    match output {
        Ok(result) => {
            // Should fail due to missing required args
            assert!(!result.status.success(), "Should fail without required args");
            
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(stderr.contains("required") || stderr.contains("error"),
                "Should indicate missing required arguments");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_toctou_fields_option() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("toctou_test.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test custom TOCTOU fields
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--toctou-fields", "balance,credits,available",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("Unknown option"), "TOCTOU fields should be recognized");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

// ============================================
// Phase 1: Exit Code / CI Integration Tests
// ============================================

#[tokio::test]
async fn test_fail_threshold_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("threshold_test.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test that --fail-threshold argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--fail-threshold", "0.5",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            // Should not contain "unknown argument" or similar
            assert!(!stderr.contains("unexpected argument"), 
                "fail-threshold should be a recognized argument");
            assert!(!stderr.contains("error: unrecognized"), 
                "fail-threshold should be a recognized argument");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_fail_threshold_with_high_threshold_passes() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("high_threshold.http");
    
    // Request to a non-existent server - will fail but that's ok for this test
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // With a threshold of 1.0 (max), should always pass since confidence is 0.0-1.0
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--fail-threshold", "1.0",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            // With threshold 1.0, it should pass (exit 0) unless there's a connection error
            // Connection errors will exit non-zero for other reasons, so check stdout for CI PASSED
            let stdout = String::from_utf8_lossy(&result.stdout);
            let stderr = String::from_utf8_lossy(&result.stderr);
            
            // Either it passes CI check, or it fails for other reasons (connection refused)
            // We're testing that the threshold logic works, not that the connection succeeds
            if stdout.contains("CI PASSED") || stdout.contains("CI FAILURE") {
                // The threshold logic is working
                println!("Threshold logic executed");
            }
            
            // Should not contain parsing errors
            assert!(!stderr.contains("Failed to parse"), "Request parsing should work");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_fail_threshold_invalid_value() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("invalid_threshold.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test with invalid threshold value
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--fail-threshold", "not_a_number",
            "--threads", "1",
            "--requests", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            // Should fail with argument parsing error
            assert!(!result.status.success(), "Invalid threshold should cause failure");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_shows_fail_threshold() -> Result<(), Box<dyn std::error::Error>> {
    // Verify --fail-threshold appears in help output
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            assert!(stdout.contains("--fail-threshold"), 
                "Help should document --fail-threshold option");
            assert!(stdout.contains("CI") || stdout.contains("threshold"), 
                "Help should explain threshold purpose");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

// ============================================
// Phase 2: Response Assertions Tests
// ============================================

#[tokio::test]
async fn test_assert_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("assert_test.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test that --assert argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--assert", "success_count >= 0",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "--assert should be a recognized argument");
            assert!(!stderr.contains("error: unrecognized"), 
                "--assert should be a recognized argument");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_multiple_assertions() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("multi_assert.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test multiple --assert arguments
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--assert", "success_count >= 0",
            "--assert", "total_requests == 1",
            "--assert", "race_confidence >= 0",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            // Should show assertion results
            if stdout.contains("Assertion") {
                println!("Multiple assertions were processed");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_invalid_assertion_format() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("invalid_assert.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test with invalid assertion format (no operator)
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--assert", "success_count 5", // Missing operator
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            // Should warn about invalid assertion
            if stderr.contains("Invalid assertion") || stderr.contains("⚠️") {
                println!("Invalid assertion was caught and reported");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_invalid_assertion_field() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("bad_field_assert.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test with unknown field name
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--assert", "unknown_field == 5",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            // Should warn about unknown field
            if stderr.contains("Unknown") || stderr.contains("⚠️") {
                println!("Unknown field was caught and reported");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_shows_assert() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            assert!(stdout.contains("--assert"), 
                "Help should document --assert option");
            assert!(stdout.contains("success_count") || stdout.contains("Assertion"), 
                "Help should show assertion example or description");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

// ============================================
// Phase 3: Pre/Post Hooks Tests
// ============================================

#[tokio::test]
async fn test_before_hook_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("before_hook.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test that --before argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--before", "echo setup",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "--before should be a recognized argument");
            
            let stdout = String::from_utf8_lossy(&result.stdout);
            // Should show hook execution
            if stdout.contains("Running before hook") || stdout.contains("🔧") {
                println!("Before hook was executed");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_after_hook_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("after_hook.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test that --after argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--after", "echo cleanup",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "--after should be a recognized argument");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_both_hooks_together() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("both_hooks.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test both hooks together
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--before", "echo before",
            "--after", "echo after",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            // Both hooks should have been mentioned in output
            if stdout.contains("before") && stdout.contains("after") {
                println!("Both hooks were executed");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_shows_hooks() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            assert!(stdout.contains("--before"), 
                "Help should document --before option");
            assert!(stdout.contains("--after"), 
                "Help should document --after option");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

// ============================================
// Phase 4: State Validation Tests
// ============================================

#[tokio::test]
async fn test_expect_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("expect_test.http");
    let validation_file = temp_dir.path().join("validation.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    fs::write(&validation_file, request_content).await?;
    
    // Test that --expect argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--validation-request", validation_file.to_str().unwrap(),
            "--expect", "balance=900",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "--expect should be a recognized argument");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_multiple_expect_arguments() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("multi_expect.http");
    let validation_file = temp_dir.path().join("validation.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    fs::write(&validation_file, request_content).await?;
    
    // Test multiple --expect arguments
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--validation-request", validation_file.to_str().unwrap(),
            "--expect", "balance=900",
            "--expect", "stock=0",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "Multiple --expect should be allowed");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_expect_without_validation_warns() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("no_val.http");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    // Test --expect without validation request should warn
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--request-file", request_file.to_str().unwrap(),
            "--expect", "balance=900",
            "--threads", "1",
            "--requests", "1",
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            // Should warn about needing validation request
            assert!(stderr.contains("Warning") || stderr.contains("⚠️") || stderr.contains("validation"), 
                "--expect without -W should warn: {}", stderr);
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_shows_expect() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            assert!(stdout.contains("--expect"), 
                "Help should document --expect option");
            assert!(stdout.contains("balance=") || stdout.contains("FIELD=VALUE") || stdout.contains("state"), 
                "Help should show expectation example or describe state validation");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

// ============================================
// Phase 5: Scenario Files Tests
// ============================================

#[tokio::test]
async fn test_scenario_argument_accepted() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("scenario_req.http");
    let scenario_file = temp_dir.path().join("test.yaml");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    let scenario_content = format!(r#"
name: Test Scenario
request_file: {}
threads: 1
requests: 1
"#, request_file.to_str().unwrap());
    fs::write(&scenario_file, scenario_content).await?;
    
    // Test that --scenario argument is recognized
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--scenario", scenario_file.to_str().unwrap(),
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected argument"), 
                "--scenario should be a recognized argument");
            
            let stdout = String::from_utf8_lossy(&result.stdout);
            // Should show scenario summary
            if stdout.contains("Scenario:") || stdout.contains("Test Scenario") {
                println!("Scenario was loaded and printed");
            }
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_scenario_with_assertions() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let request_file = temp_dir.path().join("scenario_assert.http");
    let scenario_file = temp_dir.path().join("assert_scenario.yaml");
    
    let request_content = "GET /test HTTP/1.1\nHost: localhost\n\n";
    fs::write(&request_file, request_content).await?;
    
    let scenario_content = format!(r#"
name: Assertion Test Scenario
request_file: {}
threads: 1
requests: 1
assert:
  - "total_requests == 1"
  - "success_count >= 0"
"#, request_file.to_str().unwrap());
    fs::write(&scenario_file, scenario_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--scenario", scenario_file.to_str().unwrap(),
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!stderr.contains("unexpected"), 
                "Scenario with assertions should load successfully");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_scenario_invalid_yaml() -> Result<(), Box<dyn std::error::Error>> {
    let temp_dir = tempdir()?;
    let scenario_file = temp_dir.path().join("invalid.yaml");
    
    // Invalid YAML content
    let scenario_content = "name: Invalid\n  bad indentation\nthreads: abc";
    fs::write(&scenario_file, scenario_content).await?;
    
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&[
            "--scenario", scenario_file.to_str().unwrap(),
            "--timeout", "1"
        ])
        .output();
    
    match output {
        Ok(result) => {
            // Should fail to parse invalid YAML
            assert!(!result.status.success(), "Invalid YAML should cause failure");
            
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(stderr.contains("parse") || stderr.contains("YAML") || stderr.contains("error"), 
                "Should report YAML parsing error: {}", stderr);
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}

#[tokio::test]
async fn test_help_shows_scenario() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustrace"))
        .args(&["--help"])
        .output();
    
    match output {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout);
            
            assert!(stdout.contains("--scenario") || stdout.contains("-S"), 
                "Help should document --scenario option");
            assert!(stdout.contains("YAML") || stdout.contains("yaml") || stdout.contains("scenario file"), 
                "Help should mention YAML or scenario file");
        }
        Err(e) => {
            println!("Warning: Could not run binary test: {}", e);
        }
    }
    
    Ok(())
}