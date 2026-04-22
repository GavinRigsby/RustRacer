// Scenario files for reproducible race condition tests
// Allows defining complete test configurations in YAML format

use anyhow::{Result, Context};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Complete test scenario configuration
/// Can be loaded from YAML files for reproducible testing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scenario {
    /// Human-readable name for the scenario
    pub name: String,
    
    /// Optional description of what this scenario tests
    #[serde(default)]
    pub description: Option<String>,
    
    /// Path to the HTTP request file (relative to scenario file or absolute)
    pub request_file: String,
    
    /// Number of threads for concurrent execution
    #[serde(default = "default_threads")]
    pub threads: usize,
    
    /// Total number of requests to send
    #[serde(default = "default_requests")]
    pub requests: usize,
    
    /// Launch pattern (barrier, burst, staggered, etc.)
    #[serde(default = "default_pattern")]
    pub pattern: String,
    
    /// Pattern-specific configuration
    #[serde(default)]
    pub pattern_config: Vec<String>,
    
    /// Connection mode (shared or fresh)
    #[serde(default = "default_connection_mode")]
    pub connection_mode: String,
    
    /// Request timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout: u64,
    
    /// Field substitutions for template variables
    #[serde(default)]
    pub fields: Vec<String>,
    
    /// Substitution strategy (one-to-one or one-to-many)
    #[serde(default = "default_substitution_strategy")]
    pub substitution_strategy: String,
    
    /// Optional validation request file
    #[serde(default)]
    pub validation_request: Option<String>,
    
    /// Delay before validation request (seconds)
    #[serde(default = "default_validation_delay")]
    pub validation_delay: u64,
    
    /// Expected state values after validation
    #[serde(default)]
    pub expect: Vec<String>,
    
    /// Assertions to evaluate on results
    #[serde(default)]
    pub assert: Vec<String>,
    
    /// Race confidence threshold for CI failure
    #[serde(default)]
    pub fail_threshold: Option<f64>,
    
    /// Command to run before test
    #[serde(default)]
    pub before: Option<String>,
    
    /// Command to run after test
    #[serde(default)]
    pub after: Option<String>,
    
    /// Whether to use HTTP/2
    #[serde(default)]
    pub http2: bool,
    
    /// Whether to disable TLS certificate verification
    #[serde(default)]
    pub insecure: bool,
    
    /// HTTP/SOCKS5 proxy URL (e.g., "http://proxy:8080" or "user:pass@proxy:8080")
    #[serde(default)]
    pub proxy: Option<String>,
    
    /// TOCTOU fields to monitor
    #[serde(default = "default_toctou_fields")]
    pub toctou_fields: String,
    
    /// JSON output file path
    #[serde(default)]
    pub json_output: Option<String>,
    
    /// Whether to log response bodies
    #[serde(default)]
    pub log_responses: bool,
    
    /// Verbosity level (0-3)
    #[serde(default)]
    pub verbose: u8,

    /// Response success criteria matchers
    #[serde(default)]
    pub success_matchers: Vec<String>,

    /// Fields for duplicate detection (comma-separated)
    #[serde(default)]
    pub duplicate_fields: Option<String>,

    /// Duplicate detection mode
    #[serde(default = "default_duplicate_mode")]
    pub duplicate_mode: String,

    /// Fall back to body hash when field extraction fails
    #[serde(default)]
    pub fallback_body_hash: bool,
}

// Default value functions for serde
fn default_threads() -> usize { 10 }
fn default_requests() -> usize { 50 }
fn default_pattern() -> String { "barrier".to_string() }
fn default_connection_mode() -> String { "shared".to_string() }
fn default_timeout() -> u64 { 30 }
fn default_substitution_strategy() -> String { "one-to-one".to_string() }
fn default_validation_delay() -> u64 { 1 }
fn default_toctou_fields() -> String { "balance,stock,quantity,remaining_stock,available_balance".to_string() }
fn default_duplicate_mode() -> String { "all".to_string() }

impl Scenario {
    /// Load a scenario from a YAML file
    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read scenario file: {:?}", path))?;
        
        let scenario: Scenario = serde_yaml::from_str(&content)
            .with_context(|| format!("Failed to parse scenario YAML: {:?}", path))?;
        
        Ok(scenario)
    }
    
    /// Resolve relative paths based on scenario file location
    pub fn resolve_paths(&mut self, scenario_dir: &Path) {
        // Resolve request file path
        if !Path::new(&self.request_file).is_absolute() {
            if let Some(resolved) = scenario_dir.join(&self.request_file).to_str() {
                self.request_file = resolved.to_string();
            }
        }
        
        // Resolve validation request path
        if let Some(ref val_req) = self.validation_request {
            if !Path::new(val_req).is_absolute() {
                if let Some(resolved) = scenario_dir.join(val_req).to_str() {
                    self.validation_request = Some(resolved.to_string());
                }
            }
        }
        
        // Resolve field substitution paths
        self.fields = self.fields.iter().map(|field| {
            // Format: field_name:path or field_name:path#column
            if let Some((name, rest)) = field.split_once(':') {
                let (path, column) = if let Some((p, c)) = rest.split_once('#') {
                    (p, Some(c))
                } else {
                    (rest, None)
                };
                
                let resolved_path = if !Path::new(path).is_absolute() {
                    scenario_dir.join(path).to_str().unwrap_or(path).to_string()
                } else {
                    path.to_string()
                };
                
                match column {
                    Some(col) => format!("{}:{}#{}", name, resolved_path, col),
                    None => format!("{}:{}", name, resolved_path),
                }
            } else {
                field.clone()
            }
        }).collect();
    }
    
    /// Validate the scenario configuration
    pub fn validate(&self) -> Result<()> {
        if self.threads == 0 {
            anyhow::bail!("Scenario threads must be > 0");
        }
        
        if self.requests == 0 {
            anyhow::bail!("Scenario requests must be > 0");
        }
        
        match self.pattern.as_str() {
            "barrier" | "burst" | "ramp" | "staggered" | "poisson" => {}
            _ => anyhow::bail!("Invalid launch pattern: {}", self.pattern),
        }
        
        match self.connection_mode.as_str() {
            "shared" | "fresh" => {}
            _ => anyhow::bail!("Invalid connection mode: {}", self.connection_mode),
        }
        
        match self.substitution_strategy.as_str() {
            "one-to-one" | "one-to-many" => {}
            _ => anyhow::bail!("Invalid substitution strategy: {}", self.substitution_strategy),
        }
        
        if let Some(threshold) = self.fail_threshold {
            if !(0.0..=1.0).contains(&threshold) {
                anyhow::bail!("fail_threshold must be between 0.0 and 1.0");
            }
        }
        
        Ok(())
    }
    
    /// Print scenario summary
    pub fn print_summary(&self) {
        println!("📋 Scenario: {}", self.name);
        if let Some(ref desc) = self.description {
            println!("   {}", desc);
        }
        println!("─────────────────────────────────────────");
        println!("   Request: {}", self.request_file);
        println!("   Threads: {}, Requests: {}", self.threads, self.requests);
        println!("   Pattern: {}", self.pattern);
        if !self.pattern_config.is_empty() {
            println!("   Config: {:?}", self.pattern_config);
        }
        if let Some(ref val) = self.validation_request {
            println!("   Validation: {}", val);
        }
        if !self.assert.is_empty() {
            println!("   Assertions: {:?}", self.assert);
        }
        if !self.expect.is_empty() {
            println!("   Expectations: {:?}", self.expect);
        }
        if let Some(threshold) = self.fail_threshold {
            println!("   Fail Threshold: {:.2}", threshold);
        }
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    
    #[test]
    fn test_parse_minimal_scenario() {
        let yaml = r#"
name: Minimal Test
request_file: test.http
"#;
        let scenario: Scenario = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(scenario.name, "Minimal Test");
        assert_eq!(scenario.request_file, "test.http");
        // Check defaults
        assert_eq!(scenario.threads, 10);
        assert_eq!(scenario.requests, 50);
        assert_eq!(scenario.pattern, "barrier");
    }
    
    #[test]
    fn test_parse_full_scenario() {
        let yaml = r#"
name: Bank Transfer Race Test
description: Test for double-spend vulnerability
request_file: bank_transfer.http
threads: 20
requests: 100
pattern: staggered
pattern_config:
  - "offset_ms:15"
connection_mode: fresh
validation_request: balance_check.http
validation_delay: 2
expect:
  - "balance=900"
  - "stock=0"
assert:
  - "success_count <= 1"
  - "race_confidence < 0.5"
fail_threshold: 0.7
before: "curl -X POST http://localhost:8080/reset"
after: "echo 'Test complete'"
"#;
        let scenario: Scenario = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(scenario.name, "Bank Transfer Race Test");
        assert_eq!(scenario.threads, 20);
        assert_eq!(scenario.requests, 100);
        assert_eq!(scenario.pattern, "staggered");
        assert_eq!(scenario.pattern_config, vec!["offset_ms:15"]);
        assert_eq!(scenario.connection_mode, "fresh");
        assert_eq!(scenario.validation_request, Some("balance_check.http".to_string()));
        assert_eq!(scenario.expect.len(), 2);
        assert_eq!(scenario.assert.len(), 2);
        assert_eq!(scenario.fail_threshold, Some(0.7));
    }
    
    #[test]
    fn test_scenario_validation() {
        let mut scenario = Scenario {
            name: "Test".to_string(),
            description: None,
            request_file: "test.http".to_string(),
            threads: 10,
            requests: 50,
            pattern: "barrier".to_string(),
            pattern_config: vec![],
            connection_mode: "shared".to_string(),
            timeout: 30,
            fields: vec![],
            substitution_strategy: "one-to-one".to_string(),
            validation_request: None,
            validation_delay: 1,
            expect: vec![],
            assert: vec![],
            fail_threshold: None,
            before: None,
            after: None,
            http2: false,
            insecure: false,
            toctou_fields: "balance".to_string(),
            json_output: None,
            log_responses: false,
            verbose: 0,
            proxy: None,
        };
        
        // Valid scenario should pass
        assert!(scenario.validate().is_ok());
        
        // Zero threads should fail
        scenario.threads = 0;
        assert!(scenario.validate().is_err());
        scenario.threads = 10;
        
        // Zero requests should fail
        scenario.requests = 0;
        assert!(scenario.validate().is_err());
        scenario.requests = 50;
        
        // Invalid pattern should fail
        scenario.pattern = "invalid".to_string();
        assert!(scenario.validate().is_err());
        scenario.pattern = "barrier".to_string();
        
        // Invalid threshold should fail
        scenario.fail_threshold = Some(1.5);
        assert!(scenario.validate().is_err());
    }
    
    #[test]
    fn test_load_scenario_file() {
        let yaml = r#"
name: File Load Test
request_file: test.http
threads: 5
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();
        
        let scenario = Scenario::load(file.path()).unwrap();
        assert_eq!(scenario.name, "File Load Test");
        assert_eq!(scenario.threads, 5);
    }
    
    #[test]
    fn test_resolve_relative_paths() {
        let mut scenario = Scenario {
            name: "Path Test".to_string(),
            description: None,
            request_file: "requests/test.http".to_string(),
            threads: 10,
            requests: 50,
            pattern: "barrier".to_string(),
            pattern_config: vec![],
            connection_mode: "shared".to_string(),
            timeout: 30,
            fields: vec!["user:data/users.txt".to_string()],
            substitution_strategy: "one-to-one".to_string(),
            validation_request: Some("requests/validate.http".to_string()),
            validation_delay: 1,
            expect: vec![],
            assert: vec![],
            fail_threshold: None,
            before: None,
            after: None,
            http2: false,
            insecure: false,
            toctou_fields: "balance".to_string(),
            json_output: None,
            log_responses: false,
            verbose: 0,
            proxy: None,
        };
        
        let scenario_dir = Path::new("/home/user/scenarios");
        scenario.resolve_paths(scenario_dir);
        
        // Paths should be resolved relative to scenario directory
        assert!(scenario.request_file.contains("scenarios"));
        assert!(scenario.validation_request.as_ref().unwrap().contains("scenarios"));
    }
}
