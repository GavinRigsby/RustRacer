use rustrace::executor::*;
use std::time::Duration;

/// Test the basic ExecutionResults structure
#[tokio::test]
async fn test_execution_results_creation() {
    let results = ExecutionResults {
        total_requests: 10,
        successful_requests: 8,
        failed_requests: 2,
        request_timings: Vec::new(),
        execution_duration: Duration::from_millis(100),
    };
    
    assert_eq!(results.total_requests, 10);
    assert_eq!(results.successful_requests, 8);
    assert_eq!(results.failed_requests, 2);
    assert_eq!(results.execution_duration, Duration::from_millis(100));
    assert!(results.request_timings.is_empty());
}

/// Test RequestTiming structure
#[test]
fn test_request_timing_creation() {
    let now = std::time::Instant::now();
    
    let timing = RequestTiming {
        request_id: 1,
        thread_id: 0,
        start_time: now,
        end_time: now + Duration::from_millis(50),
        duration_micros: 50_000,
        status_code: Some(200),
        transport_success: true,
        logical_success: true,
        error_message: None,
        response_body: Some("test response".to_string()),
        response_length: 13,
        response_hash: Some(12345),
        extracted_fields: std::collections::HashMap::new(),
        field_signature: None,
        response_headers: std::collections::HashMap::new(),
        matcher_failure_reason: None,
    };
    
    assert_eq!(timing.request_id, 1);
    assert_eq!(timing.duration_micros, 50_000);
    assert!(timing.transport_success);
    assert!(timing.logical_success);
    assert_eq!(timing.status_code, Some(200));
}

/// Test LaunchPattern enum variants
#[test] 
fn test_launch_pattern_variants() {
    let barrier = LaunchPattern::Barrier;
    let burst = LaunchPattern::Burst { 
        wave_size: 10, 
        wave_delay: Duration::from_millis(100) 
    };
    let staggered = LaunchPattern::Staggered { 
        offset_micros: 1000 
    };
    let ramp = LaunchPattern::Ramp { 
        initial_delay: Duration::from_secs(1), 
        increment: Duration::from_millis(100) 
    };
    let poisson = LaunchPattern::Poisson { 
        lambda: 5.0 
    };
    
    // Test that patterns can be created and match correctly
    match barrier {
        LaunchPattern::Barrier => assert!(true),
        _ => panic!("Expected Barrier pattern"),
    }
    
    match burst {
        LaunchPattern::Burst { wave_size, wave_delay } => {
            assert_eq!(wave_size, 10);
            assert_eq!(wave_delay, Duration::from_millis(100));
        }
        _ => panic!("Expected Burst pattern"),
    }
    
    match staggered {
        LaunchPattern::Staggered { offset_micros } => {
            assert_eq!(offset_micros, 1000);
        }
        _ => panic!("Expected Staggered pattern"),
    }
    
    match ramp {
        LaunchPattern::Ramp { initial_delay, increment } => {
            assert_eq!(initial_delay, Duration::from_secs(1));
            assert_eq!(increment, Duration::from_millis(100));
        }
        _ => panic!("Expected Ramp pattern"),
    }
    
    match poisson {
        LaunchPattern::Poisson { lambda } => {
            assert_eq!(lambda, 5.0);
        }
        _ => panic!("Expected Poisson pattern"),
    }
}