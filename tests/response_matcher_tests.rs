use rustrace::response_matchers::*;
use serde_json;
use std::collections::HashMap;

/// Test basic ResponseMatcherConfig structure
#[test]
fn test_response_matcher_config_creation() {
    let config = ResponseMatcherConfig {
        matchers: vec!["status:200".to_string()],
        logic_mode: MatcherLogicMode::And,
        duplicate_detection_enabled: true,
        duplicate_fields: vec!["id".to_string()],
        duplicate_mode: DuplicateMode::All,
        fallback_to_body_hash: true,
    };
    
    assert_eq!(config.matchers.len(), 1);
    assert_eq!(config.matchers[0], "status:200");
    assert!(config.duplicate_detection_enabled);
    assert!(config.fallback_to_body_hash);
}

/// Test ResponseMatcherConfig default implementation
#[test]
fn test_response_matcher_config_default() {
    let config = ResponseMatcherConfig::default();
    
    assert!(config.matchers.is_empty());
    assert!(matches!(config.logic_mode, MatcherLogicMode::And));
    assert!(!config.duplicate_detection_enabled);
    assert!(config.duplicate_fields.is_empty());
    assert!(matches!(config.duplicate_mode, DuplicateMode::All));
    assert!(!config.fallback_to_body_hash);
}

/// Test MatcherLogicMode enum
#[test] 
fn test_matcher_logic_mode_variants() {
    let and_mode = MatcherLogicMode::And;
    let or_mode = MatcherLogicMode::Or;
    
    match and_mode {
        MatcherLogicMode::And => assert!(true),
        _ => panic!("Expected And mode"),
    }
    
    match or_mode {
        MatcherLogicMode::Or => assert!(true),  
        _ => panic!("Expected Or mode"),
    }
}

/// Test DuplicateMode enum
#[test]
fn test_duplicate_mode_variants() {
    let all_mode = DuplicateMode::All;
    let any_mode = DuplicateMode::Any;
    let weighted_mode = DuplicateMode::Weighted;
    
    match all_mode {
        DuplicateMode::All => assert!(true),
        _ => panic!("Expected All mode"),
    }
    
    match any_mode {
        DuplicateMode::Any => assert!(true),
        _ => panic!("Expected Any mode"),
    }
    
    match weighted_mode {
        DuplicateMode::Weighted => assert!(true),
        _ => panic!("Expected Weighted mode"),
    }
}

/// Test parse_matcher_expression function
#[test]
fn test_parse_matcher_expression_status() {
    let result = parse_matcher_expression("status:200");
    assert!(result.is_ok());
    let matchers = result.unwrap();
    assert_eq!(matchers.len(), 1);
}

/// Test parse_matcher_expression with invalid format
#[test]
fn test_parse_matcher_expression_invalid() {
    let result = parse_matcher_expression("invalid_format");
    assert!(result.is_err());
}

/// Test extract_json_field function
#[test]
fn test_extract_json_field_simple() {
    let json = serde_json::json!({"name": "test", "value": 42});
    
    let name = extract_json_field(&json, "name");
    assert_eq!(name, Some("test".to_string()));
    
    let value = extract_json_field(&json, "value");
    assert_eq!(value, Some("42".to_string()));
    
    let missing = extract_json_field(&json, "missing");
    assert_eq!(missing, None);
}

/// Test extract_json_field with nested paths
#[test]
fn test_extract_json_field_nested() {
    let json = serde_json::json!({
        "user": {
            "profile": {
                "name": "John"
            }
        }
    });
    
    let name = extract_json_field(&json, "user.profile.name");
    assert_eq!(name, Some("John".to_string()));
    
    let missing = extract_json_field(&json, "user.profile.age");
    assert_eq!(missing, None);
}

/// Test normalize_field_value function
#[test]
fn test_normalize_field_value() {
    let string_val = serde_json::Value::String("test".to_string());
    let number_val = serde_json::Value::Number(serde_json::Number::from(42));
    let bool_val = serde_json::Value::Bool(true);
    let null_val = serde_json::Value::Null;
    
    assert_eq!(normalize_field_value(&string_val), Some("test".to_string()));
    assert_eq!(normalize_field_value(&number_val), Some("42".to_string()));
    assert_eq!(normalize_field_value(&bool_val), Some("true".to_string()));
    assert_eq!(normalize_field_value(&null_val), Some("null".to_string()));
}

/// Test parse_all_matchers function 
#[test]
fn test_parse_all_matchers() {
    let expressions = vec![
        "status:200".to_string(),
        "json:balance>100".to_string()
    ];
    
    let result = parse_all_matchers(&expressions);
    assert!(result.is_ok());
    let matchers = result.unwrap();
    assert_eq!(matchers.len(), 2);
}

/// Test parse_all_matchers with invalid expression
#[test]
fn test_parse_all_matchers_with_invalid() {
    let expressions = vec![
        "status:200".to_string(),
        "invalid_format".to_string()
    ];
    
    let result = parse_all_matchers(&expressions);
    assert!(result.is_err());
}

/// Test calculate_field_signature function
#[test]
fn test_calculate_field_signature() {
    let mut fields = HashMap::new();
    fields.insert("name".to_string(), "John".to_string());
    fields.insert("age".to_string(), "30".to_string());
    
    let signature = calculate_field_signature(&fields);
    assert!(signature.is_some());
    
    // Same fields should produce same signature
    let mut fields2 = HashMap::new();
    fields2.insert("name".to_string(), "John".to_string());
    fields2.insert("age".to_string(), "30".to_string());
    
    let signature2 = calculate_field_signature(&fields2);
    assert_eq!(signature, signature2);
}

/// Test calculate_field_signature with empty fields
#[test]
fn test_calculate_field_signature_empty() {
    let fields = HashMap::new();
    let signature = calculate_field_signature(&fields);
    assert_eq!(signature, None);
}

/// Test calculate_response_hash function
#[test]
fn test_calculate_response_hash() {
    let body1 = "same content";
    let body2 = "same content";
    let body3 = "different content";
    
    let hash1 = calculate_response_hash(body1);
    let hash2 = calculate_response_hash(body2);
    let hash3 = calculate_response_hash(body3);
    
    assert_eq!(hash1, hash2);
    assert_ne!(hash1, hash3);
}