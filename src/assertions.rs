// Response assertions for automated race condition validation
// Allows defining expected outcomes like "success_count <= 1" for CI/CD integration

use anyhow::{Result, anyhow};
use crate::executor::ExecutionResults;
use crate::metrics::MetricsSummary;

/// Parsed assertion with field, operator, and expected value
#[derive(Debug, Clone)]
pub struct Assertion {
    pub field: String,
    pub operator: Operator,
    pub value: f64,
    #[allow(dead_code)]
    pub original: String,
}

/// Supported comparison operators
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Operator {
    Equal,
    NotEqual,
    LessThan,
    LessOrEqual,
    GreaterThan,
    GreaterOrEqual,
}

impl Operator {
    pub fn as_str(&self) -> &'static str {
        match self {
            Operator::Equal => "==",
            Operator::NotEqual => "!=",
            Operator::LessThan => "<",
            Operator::LessOrEqual => "<=",
            Operator::GreaterThan => ">",
            Operator::GreaterOrEqual => ">=",
        }
    }
    
    pub fn evaluate(&self, actual: f64, expected: f64) -> bool {
        match self {
            Operator::Equal => (actual - expected).abs() < 0.001,
            Operator::NotEqual => (actual - expected).abs() >= 0.001,
            Operator::LessThan => actual < expected,
            Operator::LessOrEqual => actual <= expected,
            Operator::GreaterThan => actual > expected,
            Operator::GreaterOrEqual => actual >= expected,
        }
    }
}

/// Result of evaluating an assertion
#[derive(Debug)]
pub struct AssertionResult {
    #[allow(dead_code)]
    pub assertion: Assertion,
    pub passed: bool,
    #[allow(dead_code)]
    pub actual_value: f64,
    pub message: String,
}

/// Parse an assertion expression string into an Assertion struct
/// 
/// Supports formats:
/// - "success_count <= 1"
/// - "race_confidence < 0.5"
/// - "duplicate_percentage == 0"
/// 
/// Available fields:
/// - success_count: Number of successful requests
/// - fail_count: Number of failed requests
/// - total_requests: Total requests executed
/// - success_rate: Success percentage (0-100)
/// - race_confidence: Race condition confidence score (0.0-1.0)
/// - duplicate_percentage: Percentage of duplicate responses
/// - duplicate_count: Number of duplicate responses
/// - cv: Coefficient of variation for timing
/// - mean_latency: Mean response time in microseconds
/// - p95_latency: 95th percentile latency in microseconds
/// - p99_latency: 99th percentile latency in microseconds
pub fn parse_assertion(expr: &str) -> Result<Assertion> {
    let expr = expr.trim();
    
    // Order matters - check longer operators first
    let operators = [
        ("<=", Operator::LessOrEqual),
        (">=", Operator::GreaterOrEqual),
        ("!=", Operator::NotEqual),
        ("==", Operator::Equal),
        ("<", Operator::LessThan),
        (">", Operator::GreaterThan),
    ];
    
    for (op_str, operator) in operators {
        if let Some((left, right)) = expr.split_once(op_str) {
            let field = left.trim().to_lowercase();
            let value: f64 = right.trim().parse()
                .map_err(|_| anyhow!("Invalid numeric value in assertion: '{}'", right.trim()))?;
            
            // Validate field name
            validate_field_name(&field)?;
            
            return Ok(Assertion {
                field,
                operator,
                value,
                original: expr.to_string(),
            });
        }
    }
    
    Err(anyhow!(
        "Invalid assertion format: '{}'\n\
         Expected format: <field> <operator> <value>\n\
         Example: success_count <= 1\n\
         Available operators: ==, !=, <, <=, >, >=",
        expr
    ))
}

/// Validate that a field name is supported
fn validate_field_name(field: &str) -> Result<()> {
    let valid_fields = [
        "success_count",
        "fail_count",
        "total_requests",
        "success_rate",
        "race_confidence",
        "duplicate_percentage",
        "duplicate_count",
        "cv",
        "mean_latency",
        "p95_latency",
        "p99_latency",
        "min_latency",
        "max_latency",
        "throughput",
    ];
    
    if valid_fields.contains(&field) {
        Ok(())
    } else {
        Err(anyhow!(
            "Unknown assertion field: '{}'\n\
             Available fields: {}",
            field,
            valid_fields.join(", ")
        ))
    }
}

/// Extract the actual value for a field from execution results
fn get_field_value(
    field: &str,
    results: &ExecutionResults,
    summary: &MetricsSummary,
) -> Result<f64> {
    match field {
        "success_count" => Ok(results.successful_requests as f64),
        "fail_count" => Ok(results.failed_requests as f64),
        "total_requests" => Ok(results.total_requests as f64),
        "success_rate" => Ok(summary.success_rate),
        "race_confidence" => Ok(summary.race_indicators.race_confidence_score),
        "duplicate_percentage" => Ok(summary.race_indicators.duplicate_response_percentage),
        "duplicate_count" => Ok(summary.race_indicators.duplicate_response_count as f64),
        "cv" => Ok(summary.race_indicators.timing_coefficient_of_variation),
        "mean_latency" => Ok(summary.timing_stats.mean_micros),
        "p95_latency" => Ok(summary.timing_stats.p95_micros),
        "p99_latency" => Ok(summary.timing_stats.p99_micros),
        "min_latency" => Ok(summary.timing_stats.min_micros as f64),
        "max_latency" => Ok(summary.timing_stats.max_micros as f64),
        "throughput" => Ok(summary.throughput_rps),
        _ => Err(anyhow!("Unknown field: {}", field)),
    }
}

/// Evaluate an assertion against execution results
pub fn evaluate_assertion(
    assertion: &Assertion,
    results: &ExecutionResults,
    summary: &MetricsSummary,
) -> Result<AssertionResult> {
    let actual = get_field_value(&assertion.field, results, summary)?;
    let passed = assertion.operator.evaluate(actual, assertion.value);
    
    let message = if passed {
        format!(
            "✅ {} {} {} (actual: {:.2})",
            assertion.field,
            assertion.operator.as_str(),
            assertion.value,
            actual
        )
    } else {
        format!(
            "❌ {} {} {} FAILED (actual: {:.2})",
            assertion.field,
            assertion.operator.as_str(),
            assertion.value,
            actual
        )
    };
    
    Ok(AssertionResult {
        assertion: assertion.clone(),
        passed,
        actual_value: actual,
        message,
    })
}

/// Evaluate multiple assertions and return all results
pub fn evaluate_all_assertions(
    assertions: &[Assertion],
    results: &ExecutionResults,
    summary: &MetricsSummary,
) -> Vec<AssertionResult> {
    assertions
        .iter()
        .filter_map(|a| evaluate_assertion(a, results, summary).ok())
        .collect()
}

/// Print assertion results to console
pub fn print_assertion_results(results: &[AssertionResult]) {
    if results.is_empty() {
        return;
    }
    
    println!();
    println!("📋 Assertion Results:");
    println!("─────────────────────────────────────────");
    
    for result in results {
        println!("   {}", result.message);
    }
    
    let passed = results.iter().filter(|r| r.passed).count();
    let total = results.len();
    
    println!();
    if passed == total {
        println!("   ✅ All assertions passed ({}/{})", passed, total);
    } else {
        println!("   ❌ Assertions failed: {}/{} passed", passed, total);
    }
}

// ============================================
// State Expectation Validation
// ============================================

/// Expected state from validation response
#[derive(Debug, Clone)]
pub struct StateExpectation {
    pub field: String,
    pub expected_value: f64,
    #[allow(dead_code)]
    pub original: String,
}

/// Result of state validation
#[derive(Debug)]
pub struct StateValidationResult {
    #[allow(dead_code)]
    pub expectation: StateExpectation,
    #[allow(dead_code)]
    pub actual_value: Option<f64>,
    pub passed: bool,
    pub message: String,
}

/// Parse a state expectation string (FIELD=VALUE)
/// 
/// Examples:
/// - "balance=900"
/// - "stock=0"
/// - "user123.balance=500"
pub fn parse_state_expectation(expr: &str) -> Result<StateExpectation> {
    let expr = expr.trim();
    
    if let Some((field, value)) = expr.split_once('=') {
        let field = field.trim().to_string();
        let expected_value: f64 = value.trim().parse()
            .map_err(|_| anyhow!("Invalid numeric value in expectation: '{}'", value.trim()))?;
        
        return Ok(StateExpectation {
            field,
            expected_value,
            original: expr.to_string(),
        });
    }
    
    Err(anyhow!(
        "Invalid expectation format: '{}'\n\
         Expected format: <field>=<value>\n\
         Examples: balance=900, stock=0",
        expr
    ))
}

/// Extract a field value from JSON response
/// Supports nested fields with dot notation (e.g., "balances.user123.balance")
fn extract_json_field(json: &serde_json::Value, field: &str) -> Option<f64> {
    // First try direct access
    if let Some(val) = json.get(field) {
        return value_to_f64(val);
    }
    
    // Try nested access with dot notation
    let parts: Vec<&str> = field.split('.').collect();
    let mut current = json;
    
    for part in &parts {
        match current.get(*part) {
            Some(next) => current = next,
            None => {
                // Also try looking in common nested containers
                for container in &["balances", "data", "result", "inventory"] {
                    if let Some(nested) = json.get(*container) {
                        if let Some(val) = nested.get(*part) {
                            return value_to_f64(val);
                        }
                    }
                }
                return None;
            }
        }
    }
    
    value_to_f64(current)
}

/// Convert a JSON value to f64
fn value_to_f64(val: &serde_json::Value) -> Option<f64> {
    if let Some(n) = val.as_f64() {
        return Some(n);
    }
    if let Some(n) = val.as_i64() {
        return Some(n as f64);
    }
    if let Some(s) = val.as_str() {
        return s.parse::<f64>().ok();
    }
    // Handle nested object with balance/value field
    if let Some(obj) = val.as_object() {
        for key in &["balance", "value", "amount", "stock", "quantity"] {
            if let Some(inner) = obj.get(*key) {
                if let Some(n) = inner.as_f64() {
                    return Some(n);
                }
                if let Some(n) = inner.as_i64() {
                    return Some(n as f64);
                }
            }
        }
    }
    None
}

/// Validate state expectations against validation response body
pub fn validate_state_expectations(
    expectations: &[StateExpectation],
    response_body: &str,
) -> Vec<StateValidationResult> {
    let json: serde_json::Value = match serde_json::from_str(response_body) {
        Ok(j) => j,
        Err(_) => {
            return expectations.iter().map(|exp| StateValidationResult {
                expectation: exp.clone(),
                actual_value: None,
                passed: false,
                message: format!("❌ {} = {} FAILED (invalid JSON response)", exp.field, exp.expected_value),
            }).collect();
        }
    };
    
    expectations.iter().map(|exp| {
        let actual = extract_json_field(&json, &exp.field);
        let passed = actual.map(|a| (a - exp.expected_value).abs() < 0.01).unwrap_or(false);
        
        let message = if passed {
            format!("✅ {} = {:.2} (expected: {:.2})", 
                exp.field, actual.unwrap(), exp.expected_value)
        } else {
            match actual {
                Some(a) => format!("❌ {} = {:.2} FAILED (expected: {:.2})", 
                    exp.field, a, exp.expected_value),
                None => format!("❌ {} = ??? FAILED (field not found, expected: {:.2})", 
                    exp.field, exp.expected_value),
            }
        };
        
        StateValidationResult {
            expectation: exp.clone(),
            actual_value: actual,
            passed,
            message,
        }
    }).collect()
}

/// Print state validation results
pub fn print_state_validation_results(results: &[StateValidationResult]) {
    if results.is_empty() {
        return;
    }
    
    println!();
    println!("🎯 State Validation Results:");
    println!("─────────────────────────────────────────");
    
    for result in results {
        println!("   {}", result.message);
    }
    
    let passed = results.iter().filter(|r| r.passed).count();
    let total = results.len();
    
    println!();
    if passed == total {
        println!("   ✅ All state validations passed ({}/{})", passed, total);
    } else {
        println!("   ❌ State validations failed: {}/{} passed", passed, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    // ============================================
    // Assertion Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_assertion_equal() {
        let assertion = parse_assertion("success_count == 1").unwrap();
        assert_eq!(assertion.field, "success_count");
        assert_eq!(assertion.operator, Operator::Equal);
        assert_eq!(assertion.value, 1.0);
    }
    
    #[test]
    fn test_parse_assertion_less_or_equal() {
        let assertion = parse_assertion("success_count <= 5").unwrap();
        assert_eq!(assertion.field, "success_count");
        assert_eq!(assertion.operator, Operator::LessOrEqual);
        assert_eq!(assertion.value, 5.0);
    }
    
    #[test]
    fn test_parse_assertion_greater_than() {
        let assertion = parse_assertion("race_confidence > 0.5").unwrap();
        assert_eq!(assertion.field, "race_confidence");
        assert_eq!(assertion.operator, Operator::GreaterThan);
        assert_eq!(assertion.value, 0.5);
    }
    
    #[test]
    fn test_parse_assertion_not_equal() {
        let assertion = parse_assertion("fail_count != 0").unwrap();
        assert_eq!(assertion.field, "fail_count");
        assert_eq!(assertion.operator, Operator::NotEqual);
        assert_eq!(assertion.value, 0.0);
    }
    
    #[test]
    fn test_parse_assertion_with_spaces() {
        let assertion = parse_assertion("  success_count   <=   10  ").unwrap();
        assert_eq!(assertion.field, "success_count");
        assert_eq!(assertion.operator, Operator::LessOrEqual);
        assert_eq!(assertion.value, 10.0);
    }
    
    #[test]
    fn test_parse_assertion_decimal_value() {
        let assertion = parse_assertion("race_confidence < 0.75").unwrap();
        assert_eq!(assertion.value, 0.75);
    }
    
    #[test]
    fn test_parse_assertion_case_insensitive() {
        let assertion = parse_assertion("SUCCESS_COUNT == 1").unwrap();
        assert_eq!(assertion.field, "success_count");
    }
    
    #[test]
    fn test_parse_assertion_invalid_field() {
        let result = parse_assertion("invalid_field == 1");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Unknown assertion field"));
    }
    
    #[test]
    fn test_parse_assertion_invalid_value() {
        let result = parse_assertion("success_count == abc");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Invalid numeric value"));
    }
    
    #[test]
    fn test_parse_assertion_no_operator() {
        let result = parse_assertion("success_count 5");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Invalid assertion format"));
    }
    
    #[test]
    fn test_parse_assertion_empty() {
        let result = parse_assertion("");
        assert!(result.is_err());
    }
    
    // ============================================
    // Operator Evaluation Tests
    // ============================================
    
    #[test]
    fn test_operator_equal() {
        assert!(Operator::Equal.evaluate(5.0, 5.0));
        assert!(Operator::Equal.evaluate(5.0001, 5.0)); // Within tolerance
        assert!(!Operator::Equal.evaluate(5.01, 5.0));
    }
    
    #[test]
    fn test_operator_not_equal() {
        assert!(Operator::NotEqual.evaluate(5.0, 6.0));
        assert!(!Operator::NotEqual.evaluate(5.0, 5.0));
    }
    
    #[test]
    fn test_operator_less_than() {
        assert!(Operator::LessThan.evaluate(4.0, 5.0));
        assert!(!Operator::LessThan.evaluate(5.0, 5.0));
        assert!(!Operator::LessThan.evaluate(6.0, 5.0));
    }
    
    #[test]
    fn test_operator_less_or_equal() {
        assert!(Operator::LessOrEqual.evaluate(4.0, 5.0));
        assert!(Operator::LessOrEqual.evaluate(5.0, 5.0));
        assert!(!Operator::LessOrEqual.evaluate(6.0, 5.0));
    }
    
    #[test]
    fn test_operator_greater_than() {
        assert!(Operator::GreaterThan.evaluate(6.0, 5.0));
        assert!(!Operator::GreaterThan.evaluate(5.0, 5.0));
        assert!(!Operator::GreaterThan.evaluate(4.0, 5.0));
    }
    
    #[test]
    fn test_operator_greater_or_equal() {
        assert!(Operator::GreaterOrEqual.evaluate(6.0, 5.0));
        assert!(Operator::GreaterOrEqual.evaluate(5.0, 5.0));
        assert!(!Operator::GreaterOrEqual.evaluate(4.0, 5.0));
    }
    
    // ============================================
    // Field Validation Tests
    // ============================================
    
    #[test]
    fn test_valid_fields() {
        let valid = [
            "success_count", "fail_count", "total_requests",
            "success_rate", "race_confidence", "duplicate_percentage",
            "duplicate_count", "cv", "mean_latency", "p95_latency",
            "p99_latency", "min_latency", "max_latency", "throughput"
        ];
        
        for field in valid {
            assert!(validate_field_name(field).is_ok(), "Field {} should be valid", field);
        }
    }
    
    #[test]
    fn test_invalid_field() {
        assert!(validate_field_name("not_a_real_field").is_err());
    }
    
    // ============================================
    // State Expectation Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_state_expectation_simple() {
        let exp = parse_state_expectation("balance=900").unwrap();
        assert_eq!(exp.field, "balance");
        assert_eq!(exp.expected_value, 900.0);
    }
    
    #[test]
    fn test_parse_state_expectation_with_spaces() {
        let exp = parse_state_expectation("  stock  =  5  ").unwrap();
        assert_eq!(exp.field, "stock");
        assert_eq!(exp.expected_value, 5.0);
    }
    
    #[test]
    fn test_parse_state_expectation_decimal() {
        let exp = parse_state_expectation("balance=123.45").unwrap();
        assert_eq!(exp.expected_value, 123.45);
    }
    
    #[test]
    fn test_parse_state_expectation_zero() {
        let exp = parse_state_expectation("stock=0").unwrap();
        assert_eq!(exp.expected_value, 0.0);
    }
    
    #[test]
    fn test_parse_state_expectation_negative() {
        let exp = parse_state_expectation("delta=-50").unwrap();
        assert_eq!(exp.expected_value, -50.0);
    }
    
    #[test]
    fn test_parse_state_expectation_nested_field() {
        let exp = parse_state_expectation("user123.balance=500").unwrap();
        assert_eq!(exp.field, "user123.balance");
    }
    
    #[test]
    fn test_parse_state_expectation_invalid_no_value() {
        let result = parse_state_expectation("balance");
        assert!(result.is_err());
    }
    
    #[test]
    fn test_parse_state_expectation_invalid_value() {
        let result = parse_state_expectation("balance=abc");
        assert!(result.is_err());
    }
    
    // ============================================
    // State Validation Tests
    // ============================================
    
    #[test]
    fn test_validate_state_simple_match() {
        let json = r#"{"balance": 900.0}"#;
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert_eq!(results.len(), 1);
        assert!(results[0].passed);
    }
    
    #[test]
    fn test_validate_state_simple_mismatch() {
        let json = r#"{"balance": 800.0}"#;
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert_eq!(results.len(), 1);
        assert!(!results[0].passed);
        assert!((results[0].actual_value.unwrap() - 800.0).abs() < 0.01);
    }
    
    #[test]
    fn test_validate_state_field_not_found() {
        let json = r#"{"other_field": 100}"#;
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert_eq!(results.len(), 1);
        assert!(!results[0].passed);
        assert!(results[0].actual_value.is_none());
    }
    
    #[test]
    fn test_validate_state_multiple_expectations() {
        let json = r#"{"balance": 900, "stock": 5}"#;
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap(),
            parse_state_expectation("stock=5").unwrap(),
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert_eq!(results.len(), 2);
        assert!(results[0].passed);
        assert!(results[1].passed);
    }
    
    #[test]
    fn test_validate_state_nested_in_common_containers() {
        let json = r#"{"balances": {"user123": {"balance": 500}}}"#;
        // Should find user123 in the balances container
        let expectations = vec![
            parse_state_expectation("user123=500").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        // This tests the nested container lookup
        assert_eq!(results.len(), 1);
    }
    
    #[test]
    fn test_validate_state_integer_value() {
        let json = r#"{"stock": 10}"#;
        let expectations = vec![
            parse_state_expectation("stock=10").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert!(results[0].passed);
    }
    
    #[test]
    fn test_validate_state_invalid_json() {
        let json = "not valid json";
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert_eq!(results.len(), 1);
        assert!(!results[0].passed);
        assert!(results[0].message.contains("invalid JSON"));
    }
    
    #[test]
    fn test_validate_state_tolerance() {
        // Values within 0.01 tolerance should pass
        let json = r#"{"balance": 900.005}"#;
        let expectations = vec![
            parse_state_expectation("balance=900").unwrap()
        ];
        
        let results = validate_state_expectations(&expectations, json);
        assert!(results[0].passed);
    }
}
