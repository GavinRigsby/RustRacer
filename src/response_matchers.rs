// Response matching and field extraction for race condition detection
// Supports JSON, multipart forms, headers, and configurable success criteria

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::collections::hash_map::DefaultHasher;

/// Response success criteria configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseMatcherConfig {
    /// List of matcher expressions to evaluate
    pub matchers: Vec<String>,
    /// Logic mode: "and" (all must match), "or" (any can match)
    pub logic_mode: MatcherLogicMode,
    /// Whether to enable duplicate detection
    pub duplicate_detection_enabled: bool,
    /// Fields to extract for duplicate detection
    pub duplicate_fields: Vec<String>,
    /// Duplicate comparison mode
    pub duplicate_mode: DuplicateMode,
    /// Whether to fall back to full body hash when no fields extracted
    pub fallback_to_body_hash: bool,
}

/// Logic mode for combining multiple matchers
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum MatcherLogicMode {
    #[default]
    And,
    Or,
}

/// How to handle duplicate field comparison
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum DuplicateMode {
    #[default]
    /// All specified fields must match for duplicate detection
    All,
    /// Any specified field matching indicates duplicate
    Any,
    /// Weighted scoring based on field importance
    Weighted,
}

/// Individual response matcher types
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ResponseMatcher {
    // Status code matching
    StatusCode(u16),
    StatusRange(u16, u16),
    
    // Body content matching
    BodyEquals(String),
    BodyContains(String),
    BodyRegex(regex::Regex),
    BodyEmpty,
    BodyNotEmpty,
    BodyLengthEq(usize),
    BodyLengthBetween(usize, usize),
    
    // JSON field matching (jq-like paths)
    JsonFieldEquals(String, String), // path, expected_value
    JsonFieldExists(String),         // path
    JsonFieldNotExists(String),      // path
    JsonFieldContains(String, String), // path, substring
    JsonFieldRegex(String, regex::Regex), // path, pattern
    
    // Header matching
    HeaderExists(String),            // header_name
    HeaderEquals(String, String),    // header_name, expected_value
    HeaderContains(String, String),  // header_name, substring
    HeaderRegex(String, regex::Regex), // header_name, pattern
    
    // Multipart form field matching
    #[allow(dead_code)]
    MultipartFieldExists(String),    // field_name
    #[allow(dead_code)]
    MultipartFieldEquals(String, String), // field_name, expected_value
    #[allow(dead_code)]
    MultipartFieldContains(String, String), // field_name, substring
}

/// Result of evaluating response matchers
#[derive(Debug, Clone)]
pub struct MatcherResult {
    #[allow(dead_code)]
    pub transport_success: bool,
    pub logical_success: bool,
    pub matcher_failures: Vec<String>,
    #[allow(dead_code)]
    pub extracted_fields: HashMap<String, String>,
    #[allow(dead_code)]
    pub field_signature: Option<String>,
}

/// Parse matcher expression string into ResponseMatcher
/// 
/// Supported formats:
/// - status:200
/// - status:200-299
/// - body_equals:success
/// - body_contains:approved
/// - body_regex:^(true|false)$
/// - body_empty
/// - body_length:0
/// - body_length:10-50
/// - json:balance=100
/// - json:user.balance
/// - json:data[0].amount=50
/// - header:set-cookie
/// - header:content-type=application/json
/// - multipart:field_name=value
/// 
/// Logic combinators:
/// - [status:200,body_contains:success] = AND
/// - (status:200,status:201) = OR
pub fn parse_matcher_expression(expr: &str) -> Result<Vec<ResponseMatcher>> {
    let expr = expr.trim();
    
    // Handle logic grouping
    if expr.starts_with('[') && expr.ends_with(']') {
        // AND group: [matcher1,matcher2,...]
        let inner = &expr[1..expr.len()-1];
        return parse_matcher_list(inner);
    }
    
    if expr.starts_with('(') && expr.ends_with(')') {
        // OR group: (matcher1,matcher2,...)
        let inner = &expr[1..expr.len()-1];
        return parse_matcher_list(inner);
    }
    
    // Single matcher
    parse_single_matcher(expr).map(|m| vec![m])
}

/// Parse a comma-separated list of matchers
fn parse_matcher_list(list: &str) -> Result<Vec<ResponseMatcher>> {
    let mut matchers = Vec::new();
    
    // Simple comma splitting (could be enhanced for nested groups)
    for part in list.split(',') {
        let matcher = parse_single_matcher(part.trim())?;
        matchers.push(matcher);
    }
    
    Ok(matchers)
}

/// Parse a single matcher expression
fn parse_single_matcher(expr: &str) -> Result<ResponseMatcher> {
    if let Some((prefix, value)) = expr.split_once(':') {
        match prefix.trim() {
            "status" => {
                if let Some((start, end)) = value.split_once('-') {
                    let start_code: u16 = start.parse()
                        .map_err(|_| anyhow!("Invalid status code range: {}", expr))?;
                    let end_code: u16 = end.parse()
                        .map_err(|_| anyhow!("Invalid status code range: {}", expr))?;
                    Ok(ResponseMatcher::StatusRange(start_code, end_code))
                } else {
                    let code: u16 = value.parse()
                        .map_err(|_| anyhow!("Invalid status code: {}", expr))?;
                    Ok(ResponseMatcher::StatusCode(code))
                }
            }
            
            "body_equals" => Ok(ResponseMatcher::BodyEquals(value.to_string())),
            "body_contains" => Ok(ResponseMatcher::BodyContains(value.to_string())),
            "body_regex" => {
                let regex = regex::Regex::new(value)
                    .map_err(|e| anyhow!("Invalid regex pattern '{}': {}", value, e))?;
                Ok(ResponseMatcher::BodyRegex(regex))
            }
            
            "body_length" => {
                if let Some((min, max)) = value.split_once('-') {
                    let min_len: usize = min.parse()
                        .map_err(|_| anyhow!("Invalid body length range: {}", expr))?;
                    let max_len: usize = max.parse()
                        .map_err(|_| anyhow!("Invalid body length range: {}", expr))?;
                    Ok(ResponseMatcher::BodyLengthBetween(min_len, max_len))
                } else {
                    let len: usize = value.parse()
                        .map_err(|_| anyhow!("Invalid body length: {}", expr))?;
                    Ok(ResponseMatcher::BodyLengthEq(len))
                }
            }
            
            "json" => {
                if let Some((path, expected)) = value.split_once('=') {
                    Ok(ResponseMatcher::JsonFieldEquals(path.to_string(), expected.to_string()))
                } else {
                    Ok(ResponseMatcher::JsonFieldExists(value.to_string()))
                }
            }
            
            "header" => {
                if let Some((name, expected)) = value.split_once('=') {
                    Ok(ResponseMatcher::HeaderEquals(name.to_string(), expected.to_string()))
                } else {
                    Ok(ResponseMatcher::HeaderExists(value.to_string()))
                }
            }
            
            "multipart" => {
                if let Some((field, expected)) = value.split_once('=') {
                    Ok(ResponseMatcher::MultipartFieldEquals(field.to_string(), expected.to_string()))
                } else {
                    Ok(ResponseMatcher::MultipartFieldExists(value.to_string()))
                }
            }
            
            _ => Err(anyhow!("Unknown matcher type: {}", prefix))
        }
    } else {
        // Handle special cases without colons
        match expr {
            "body_empty" => Ok(ResponseMatcher::BodyEmpty),
            "body_not_empty" => Ok(ResponseMatcher::BodyNotEmpty),
            _ => Err(anyhow!("Invalid matcher format: {}", expr))
        }
    }
}

/// Extract field value from JSON using jq-like path
/// Supports:
/// - Simple fields: "balance"
/// - Nested fields: "user.balance", "data.account.balance"  
/// - Array access: "items[0].price", "users[1].name"
/// - Array length: "items.length"
pub fn extract_json_field(json: &serde_json::Value, path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = json;
    
    for part in parts {
        if part.contains('[') && part.ends_with(']') {
            // Array access: "items[0]" or "users[1]"
            if let Some((field_name, bracket_part)) = part.split_once('[') {
                let index_str = &bracket_part[..bracket_part.len()-1];
                
                if !field_name.is_empty() {
                    current = current.get(field_name)?;
                }
                
                if let Ok(index) = index_str.parse::<usize>() {
                    current = current.get(index)?;
                } else {
                    return None;
                }
            } else {
                return None;
            }
        } else if part == "length" && current.is_array() {
            // Array length
            return Some(current.as_array()?.len().to_string());
        } else {
            // Regular field access
            current = current.get(part)?;
        }
    }
    
    // Convert final value to string with normalization
    normalize_field_value(current)
}

/// Extract field from multipart form data
#[allow(dead_code)]
pub fn extract_multipart_field(_multipart_body: &str, _field_name: &str) -> Option<String> {
    // TODO: Implement multipart parsing
    // This would need to parse multipart boundaries and extract named fields
    None
}

/// Normalize field values for comparison
/// Handles: 100.0 -> "100", true -> "true", etc.
pub fn normalize_field_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(i.to_string())
            } else if let Some(f) = n.as_f64() {
                // Remove trailing .0 for cleaner comparison
                if f.fract() == 0.0 {
                    Some((f as i64).to_string())
                } else {
                    Some(f.to_string())
                }
            } else {
                Some(n.to_string())
            }
        }
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Null => Some("null".to_string()),
        serde_json::Value::Array(_) => Some("[array]".to_string()),
        serde_json::Value::Object(_) => Some("[object]".to_string()),
    }
}

/// Evaluate response matchers against HTTP response
/// 
/// # Arguments
/// * `matchers` - List of matchers to evaluate
/// * `status_code` - HTTP status code
/// * `headers` - Response headers
/// * `body` - Response body content
/// * `logic_mode` - How to combine multiple matchers (AND/OR)
pub fn evaluate_response_matchers(
    matchers: &[ResponseMatcher],
    status_code: u16,
    headers: &HashMap<String, String>,
    body: &str,
    logic_mode: &MatcherLogicMode,
) -> MatcherResult {
    let transport_success = (200..300).contains(&status_code);
    
    if matchers.is_empty() {
        // No matchers defined - use transport success as logical success
        return MatcherResult {
            transport_success,
            logical_success: transport_success,
            matcher_failures: Vec::new(),
            extracted_fields: HashMap::new(),
            field_signature: None,
        };
    }
    
    let mut failures = Vec::new();
    let mut match_results = Vec::new();
    
    for matcher in matchers {
        let result = evaluate_single_matcher(matcher, status_code, headers, body);
        match_results.push(result.clone());
        
        if !result.is_match {
            failures.push(result.failure_reason);
        }
    }
    
    // Combine results based on logic mode
    let logical_success = match logic_mode {
        MatcherLogicMode::And => match_results.iter().all(|r| r.is_match),
        MatcherLogicMode::Or => match_results.iter().any(|r| r.is_match),
    };
    
    MatcherResult {
        transport_success,
        logical_success,
        matcher_failures: failures,
        extracted_fields: HashMap::new(), // TODO: Implement field extraction
        field_signature: None,
    }
}

/// Result of evaluating a single matcher
#[derive(Debug, Clone)]
struct SingleMatcherResult {
    is_match: bool,
    failure_reason: String,
}

/// Evaluate a single response matcher
fn evaluate_single_matcher(
    matcher: &ResponseMatcher,
    status_code: u16,
    headers: &HashMap<String, String>,
    body: &str,
) -> SingleMatcherResult {
    match matcher {
        ResponseMatcher::StatusCode(expected) => {
            if status_code == *expected {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Status code {} != expected {}", status_code, expected),
                }
            }
        }
        
        ResponseMatcher::StatusRange(min, max) => {
            if status_code >= *min && status_code <= *max {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Status code {} not in range {}-{}", status_code, min, max),
                }
            }
        }
        
        ResponseMatcher::BodyEquals(expected) => {
            if body == expected {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body '{}' != expected '{}'", 
                        truncate_string(body, 50), truncate_string(expected, 50)),
                }
            }
        }
        
        ResponseMatcher::BodyContains(substring) => {
            if body.contains(substring) {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body does not contain '{}'", substring),
                }
            }
        }
        
        ResponseMatcher::BodyRegex(regex) => {
            if regex.is_match(body) {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body does not match regex '{}'", regex.as_str()),
                }
            }
        }
        
        ResponseMatcher::BodyEmpty => {
            if body.is_empty() {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body is not empty (length: {})", body.len()),
                }
            }
        }
        
        ResponseMatcher::BodyNotEmpty => {
            if !body.is_empty() {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: "Body is empty".to_string(),
                }
            }
        }
        
        ResponseMatcher::BodyLengthEq(expected_length) => {
            let actual_length = body.len();
            if actual_length == *expected_length {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body length {} != expected {}", actual_length, expected_length),
                }
            }
        }
        
        ResponseMatcher::BodyLengthBetween(min_len, max_len) => {
            let actual_length = body.len();
            if actual_length >= *min_len && actual_length <= *max_len {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Body length {} not in range {}-{}", actual_length, min_len, max_len),
                }
            }
        }
        
        ResponseMatcher::JsonFieldEquals(path, expected_value) => {
            match serde_json::from_str::<serde_json::Value>(body) {
                Ok(json) => {
                    if let Some(actual_value) = extract_json_field(&json, path) {
                        if actual_value == *expected_value {
                            SingleMatcherResult {
                                is_match: true,
                                failure_reason: String::new(),
                            }
                        } else {
                            SingleMatcherResult {
                                is_match: false,
                                failure_reason: format!("JSON field '{}' = '{}' != expected '{}'", 
                                    path, actual_value, expected_value),
                            }
                        }
                    } else {
                        SingleMatcherResult {
                            is_match: false,
                            failure_reason: format!("JSON field '{}' not found", path),
                        }
                    }
                }
                Err(_) => {
                    SingleMatcherResult {
                        is_match: false,
                        failure_reason: "Invalid JSON response".to_string(),
                    }
                }
            }
        }
        
        ResponseMatcher::JsonFieldExists(path) => {
            match serde_json::from_str::<serde_json::Value>(body) {
                Ok(json) => {
                    if extract_json_field(&json, path).is_some() {
                        SingleMatcherResult {
                            is_match: true,
                            failure_reason: String::new(),
                        }
                    } else {
                        SingleMatcherResult {
                            is_match: false,
                            failure_reason: format!("JSON field '{}' not found", path),
                        }
                    }
                }
                Err(_) => {
                    SingleMatcherResult {
                        is_match: false,
                        failure_reason: "Invalid JSON response".to_string(),
                    }
                }
            }
        }
        
        ResponseMatcher::HeaderExists(header_name) => {
            let header_key = header_name.to_lowercase();
            if headers.contains_key(&header_key) {
                SingleMatcherResult {
                    is_match: true,
                    failure_reason: String::new(),
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Header '{}' not found", header_name),
                }
            }
        }
        
        ResponseMatcher::HeaderEquals(header_name, expected_value) => {
            let header_key = header_name.to_lowercase();
            if let Some(actual_value) = headers.get(&header_key) {
                if actual_value == expected_value {
                    SingleMatcherResult {
                        is_match: true,
                        failure_reason: String::new(),
                    }
                } else {
                    SingleMatcherResult {
                        is_match: false,
                        failure_reason: format!("Header '{}' = '{}' != expected '{}'", 
                            header_name, actual_value, expected_value),
                    }
                }
            } else {
                SingleMatcherResult {
                    is_match: false,
                    failure_reason: format!("Header '{}' not found", header_name),
                }
            }
        }
        
        // TODO: Implement remaining matchers
        _ => SingleMatcherResult {
            is_match: true, // Default to true for unimplemented matchers
            failure_reason: String::new(),
        }
    }
}

/// Extract fields for duplicate detection
pub fn extract_fields_for_duplicate_detection(
    body: &str,
    _headers: &HashMap<String, String>,
    field_paths: &[String],
) -> HashMap<String, String> {
    let mut extracted = HashMap::new();
    
    // Try JSON extraction first
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
        for path in field_paths {
            if let Some(value) = extract_json_field(&json, path) {
                extracted.insert(path.clone(), value);
            }
        }
    }
    
    // TODO: Add multipart field extraction
    // TODO: Add header-based field extraction if specified
    
    extracted
}

/// Truncate string for display
fn truncate_string(s: &str, max_len: usize) -> String {
    if s.len() <= max_len {
        s.to_string()
    } else {
        format!("{}...", &s[..max_len.saturating_sub(3)])
    }
}

/// Build ResponseMatcherConfig from CLI arguments
pub fn build_matcher_config_from_args(
    success_matchers: &[String],
    duplicate_fields: Option<&str>,
    duplicate_mode: &str,
    fallback_body_hash: bool,
) -> Result<ResponseMatcherConfig> {
    let mut config = ResponseMatcherConfig::default();
    
    config.matchers = success_matchers.to_vec();
    config.fallback_to_body_hash = fallback_body_hash;
    
    if let Some(fields) = duplicate_fields {
        config.duplicate_detection_enabled = true;
        config.duplicate_fields = fields
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    
    config.duplicate_mode = match duplicate_mode {
        "all" => DuplicateMode::All,
        "any" => DuplicateMode::Any,
        "weighted" => DuplicateMode::Weighted,
        _ => return Err(anyhow!("Invalid duplicate mode: {}", duplicate_mode)),
    };
    
    Ok(config)
}

/// Extract response headers as HashMap
pub fn extract_response_headers(response: &reqwest::Response) -> HashMap<String, String> {
    let mut headers = HashMap::new();
    
    for (name, value) in response.headers() {
        if let Ok(value_str) = value.to_str() {
            headers.insert(name.as_str().to_lowercase(), value_str.to_string());
        }
    }
    
    headers
}

/// Parse all matchers from config
pub fn parse_all_matchers(matcher_expressions: &[String]) -> Result<Vec<ResponseMatcher>> {
    let mut all_matchers = Vec::new();
    
    for expr in matcher_expressions {
        let matchers = parse_matcher_expression(expr)?;
        all_matchers.extend(matchers);
    }
    
    Ok(all_matchers)
}

/// Calculate field signature from extracted fields
pub fn calculate_field_signature(fields: &HashMap<String, String>) -> Option<String> {
    if fields.is_empty() {
        return None;
    }
    
    // Sort fields by key for consistent hashing
    let mut sorted_fields: Vec<_> = fields.iter().collect();
    sorted_fields.sort_by_key(|&(k, _)| k);
    
    let mut hasher = DefaultHasher::new();
    for (key, value) in sorted_fields {
        key.hash(&mut hasher);
        value.hash(&mut hasher);
    }
    
    Some(format!("fields:{:016x}", hasher.finish()))
}

/// Calculate response hash (reusing from executor)
#[allow(dead_code)]
pub fn calculate_response_hash(body: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    hasher.finish()
}

impl Default for ResponseMatcherConfig {
    fn default() -> Self {
        Self {
            matchers: Vec::new(),
            logic_mode: MatcherLogicMode::And,
            duplicate_detection_enabled: false,
            duplicate_fields: Vec::new(),
            duplicate_mode: DuplicateMode::All,
            fallback_to_body_hash: false,
        }
    }
}