use crate::client::{ClientConfig, ConnectionMode};
use crate::parser::{ParsedRequest, RequestBody, MultipartPart};
use crate::response_matchers::ResponseMatcherConfig;
use anyhow::Result;
use futures::future::join_all;
use reqwest::Client;
use std::collections::{HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Barrier;
use tokio::time::sleep;
use tracing::{debug, info, warn};
use rand_distr::{Distribution, Exp};

/// Calculate a simple hash of a string for duplicate detection
fn calculate_response_hash(body: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    hasher.finish()
}

/// Helper function to create RequestTiming for successful responses
fn create_successful_request_timing(
    request_id: usize,
    thread_id: usize,
    start_time: Instant,
    end_time: Instant,
    duration_micros: u128,
    status_code: u16,
    response_body: Option<String>,
    response_hash: Option<u64>,
    response_headers: HashMap<String, String>,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Result<RequestTiming> {
    let transport_success = (200..300).contains(&status_code);
    let response_length = response_body.as_ref().map_or(0, |b| b.len());
    
    // Evaluate matchers if configured
    let (logical_success, extracted_fields, field_signature, matcher_failure_reason) = 
        if let Some(config) = matcher_config {
            evaluate_response_with_config(
                status_code,
                &response_headers,
                response_body.as_deref().unwrap_or(""),
                config,
            )?
        } else {
            // No matchers configured - use transport success as logical success
            (transport_success, HashMap::new(), None, None)
        };
    
    Ok(RequestTiming {
        request_id,
        thread_id,
        start_time,
        end_time,
        duration_micros,
        status_code: Some(status_code),
        transport_success,
        logical_success,
        error_message: None,
        response_body: response_body.clone(),
        response_length,
        response_hash,
        extracted_fields,
        field_signature,
        response_headers,
        matcher_failure_reason,
    })
}

/// Helper function to create RequestTiming for failed responses
fn create_failed_request_timing(
    request_id: usize,
    thread_id: usize,
    start_time: Instant,
    end_time: Instant,
    duration_micros: u128,
    error_message: String,
) -> RequestTiming {
    RequestTiming {
        request_id,
        thread_id,
        start_time,
        end_time,
        duration_micros,
        status_code: None,
        transport_success: false,
        logical_success: false,
        error_message: Some(error_message.clone()),
        response_body: None,
        response_length: 0,
        response_hash: None,
        extracted_fields: HashMap::new(),
        field_signature: None,
        response_headers: HashMap::new(),
        matcher_failure_reason: Some(error_message),
    }
}

/// Evaluate response using matcher configuration
fn evaluate_response_with_config(
    status_code: u16,
    headers: &HashMap<String, String>,
    body: &str,
    config: &ResponseMatcherConfig,
) -> Result<(bool, HashMap<String, String>, Option<String>, Option<String>)> {
    use crate::response_matchers::{parse_all_matchers, evaluate_response_matchers, extract_fields_for_duplicate_detection, calculate_field_signature};
    
    // Parse matchers
    let matchers = parse_all_matchers(&config.matchers)?;
    
    // Evaluate matchers
    let matcher_result = evaluate_response_matchers(
        &matchers,
        status_code,
        headers,
        body,
        &config.logic_mode,
    );
    
    // Extract fields for duplicate detection if enabled
    let extracted_fields = if config.duplicate_detection_enabled {
        extract_fields_for_duplicate_detection(body, headers, &config.duplicate_fields)
    } else {
        HashMap::new()
    };
    
    // Calculate field signature
    let field_signature = if !extracted_fields.is_empty() {
        calculate_field_signature(&extracted_fields)
    } else if config.fallback_to_body_hash {
        // Fallback to body hash if no fields extracted and fallback enabled
        Some(format!("body_hash:{}", calculate_response_hash(body)))
    } else {
        None
    };
    
    let matcher_failure_reason = if !matcher_result.matcher_failures.is_empty() {
        Some(matcher_result.matcher_failures.join("; "))
    } else {
        None
    };
    
    Ok((
        matcher_result.logical_success,
        extracted_fields,
        field_signature,
        matcher_failure_reason,
    ))
}

/// Build a reqwest multipart form from parsed multipart parts
async fn build_multipart_form(parts: &[MultipartPart]) -> Result<reqwest::multipart::Form> {
    let mut form = reqwest::multipart::Form::new();
    
    for part in parts {
        let part_data = if part.is_file_reference {
            // Load file from disk
            if let Some(ref path) = part.file_path {
                tokio::fs::read(path).await
                    .map_err(|e| anyhow::anyhow!("Failed to read file '{}': {}", path, e))?
            } else {
                part.data.clone()
            }
        } else {
            part.data.clone()
        };
        
        if let Some(ref filename) = part.filename {
            // This is a file upload
            let mut file_part = reqwest::multipart::Part::bytes(part_data)
                .file_name(filename.clone());
            
            if let Some(ref content_type) = part.content_type {
                file_part = file_part.mime_str(content_type)
                    .map_err(|e| anyhow::anyhow!("Invalid MIME type '{}': {}", content_type, e))?;
            }
            
            form = form.part(part.name.clone(), file_part);
        } else {
            // This is a text field
            let text = String::from_utf8_lossy(&part_data).to_string();
            form = form.text(part.name.clone(), text);
        }
    }
    
    Ok(form)
}

#[derive(Debug, Clone)]
pub enum LaunchPattern {
    /// All requests wait at barrier, then fire simultaneously (default)
    Barrier,
    /// Release requests in waves with configurable delay
    Burst { wave_size: usize, wave_delay: Duration },
    /// Gradually ramp up request rate
    Ramp { initial_delay: Duration, increment: Duration },
    /// Staggered releases with microsecond precision
    Staggered { offset_micros: u64 },
    /// Poisson distribution for realistic user behavior  
    Poisson { lambda: f64 },
}

#[derive(Debug)]
pub struct ExecutionResults {
    pub total_requests: usize,
    pub successful_requests: usize,
    pub failed_requests: usize,
    pub request_timings: Vec<RequestTiming>,
    pub execution_duration: Duration,
}

#[derive(Debug, Clone)]
pub struct RequestTiming {
    pub request_id: usize,
    pub thread_id: usize, 
    pub start_time: Instant,
    #[allow(dead_code)]
    pub end_time: Instant,
    pub duration_micros: u128,
    pub status_code: Option<u16>,
    /// Transport-level success (HTTP 2xx status)
    pub transport_success: bool,
    /// Logical success (matches user-defined criteria)
    #[allow(dead_code)]
    pub logical_success: bool,
    pub error_message: Option<String>,
    /// Captured response body for race condition analysis
    pub response_body: Option<String>,
    /// Response body length
    #[allow(dead_code)]
    pub response_length: usize,
    /// Hash of response body for quick duplicate detection (fallback)
    pub response_hash: Option<u64>,
    /// Extracted fields for field-based duplicate detection
    #[allow(dead_code)]
    pub extracted_fields: std::collections::HashMap<String, String>,
    /// Field signature for duplicate comparison
    #[allow(dead_code)]
    pub field_signature: Option<String>,
    /// Response headers for header-based matching
    #[allow(dead_code)]
    pub response_headers: std::collections::HashMap<String, String>,
    /// Reason for matcher failure (if logical_success is false)
    #[allow(dead_code)]
    pub matcher_failure_reason: Option<String>,
}

/// Execute concurrent HTTP requests with precise timing synchronization
pub async fn execute_concurrent_requests(
    client_config: ClientConfig,
    request_templates: Vec<ParsedRequest>,
    thread_count: usize,
    total_requests: usize,
    launch_pattern: &str,
    pattern_config: Option<&str>,
    log_responses: bool,
    matcher_config: Option<ResponseMatcherConfig>,
) -> Result<ExecutionResults> {
    let pattern = parse_launch_pattern(launch_pattern, pattern_config)?;
    
    // Prepare clients based on connection mode
    let clients = prepare_clients(&client_config, total_requests).await?;
    
    let execution_start = Instant::now();
    
    // Execute requests based on launch pattern
    let request_handles = match pattern {
        LaunchPattern::Barrier => {
            execute_barrier_pattern(
                clients, request_templates, total_requests, thread_count, log_responses, matcher_config.as_ref()
            ).await
        }
        LaunchPattern::Burst { wave_size, wave_delay } => {
            execute_burst_pattern(
                clients, request_templates, total_requests, thread_count, wave_size, wave_delay, log_responses, matcher_config.as_ref()
            ).await
        }
        LaunchPattern::Ramp { initial_delay, increment } => {
            execute_ramp_pattern(
                clients, request_templates, total_requests, thread_count, initial_delay, increment, log_responses, matcher_config.as_ref()
            ).await
        }
        LaunchPattern::Staggered { offset_micros } => {
            execute_staggered_pattern(
                clients, request_templates, total_requests, thread_count, offset_micros, log_responses, matcher_config.as_ref()
            ).await
        }
        LaunchPattern::Poisson { lambda } => {
            execute_poisson_pattern(
                clients, request_templates, total_requests, thread_count, lambda, log_responses, matcher_config.as_ref()
            ).await
        }
    };
    
    println!("  ⏳ Executing {} requests...", total_requests);
    
    // Wait for all requests to complete
    let results = join_all(request_handles).await;
    let execution_duration = execution_start.elapsed();
    
    // Count successes - results are Result<Result<RequestTiming, _>, JoinError>
    let success_count = results.iter()
        .filter(|r| {
            r.as_ref()
                .ok()
                .and_then(|inner| inner.as_ref().ok())
                .map(|t| t.transport_success)
                .unwrap_or(false)
        })
        .count();
    
    println!("  ✅ Complete: {}/{} successful in {:.2}ms", 
             success_count, total_requests, execution_duration.as_secs_f64() * 1000.0);
    println!();
    
    // Collect results
    collect_execution_results(results, total_requests, execution_duration)
}

/// Prepare HTTP clients based on connection strategy
async fn prepare_clients(config: &ClientConfig, total_requests: usize) -> Result<Vec<Client>> {
    match config.connection_mode {
        ConnectionMode::Shared => {
            // Single shared client for all requests  
            debug!("Using shared connection pool strategy");
            Ok(vec![config.build_client()?])
        }
        ConnectionMode::Fresh => {
            // Individual client per request to force fresh connections
            debug!("Using fresh connection strategy - creating {} clients", total_requests);
            let mut clients = Vec::new();
            for _ in 0..total_requests {
                clients.push(config.build_client()?);
            }
            Ok(clients)
        }
    }
}

/// Parse launch pattern configuration
fn parse_launch_pattern(pattern: &str, config: Option<&str>) -> Result<LaunchPattern> {
    match pattern.to_lowercase().as_str() {
        "barrier" => Ok(LaunchPattern::Barrier),
        "burst" => {
            let (wave_size, wave_delay) = parse_burst_config(config)?;
            Ok(LaunchPattern::Burst { wave_size, wave_delay })
        }
        "ramp" => {
            let (initial_delay, increment) = parse_ramp_config(config)?;
            Ok(LaunchPattern::Ramp { initial_delay, increment })
        }
        "staggered" => {
            let offset_micros = parse_staggered_config(config)?;
            Ok(LaunchPattern::Staggered { offset_micros })
        }
        "poisson" => {
            let lambda = parse_poisson_config(config)?;
            Ok(LaunchPattern::Poisson { lambda })
        }
        _ => anyhow::bail!("Unknown launch pattern: {}", pattern),
    }
}

/// Parse burst pattern configuration: "wave_size:10,wave_delay:100ms"
fn parse_burst_config(config: Option<&str>) -> Result<(usize, Duration)> {
    let config = config.unwrap_or("wave_size:10,wave_delay:100ms");
    let mut wave_size = 10;
    let mut wave_delay = Duration::from_millis(100);
    
    for part in config.split(',') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once(':') {
            match key.trim() {
                "wave_size" => wave_size = value.trim().parse()?,
                "wave_delay" => wave_delay = parse_duration(value.trim())?,
                _ => warn!("Unknown burst config key: {}", key),
            }
        }
    }
    
    Ok((wave_size, wave_delay))
}

/// Parse ramp pattern configuration: "initial_delay:1s,increment:100ms"
fn parse_ramp_config(config: Option<&str>) -> Result<(Duration, Duration)> {
    let config = config.unwrap_or("initial_delay:1s,increment:100ms");
    let mut initial_delay = Duration::from_secs(1);
    let mut increment = Duration::from_millis(100);
    
    for part in config.split(',') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once(':') {
            match key.trim() {
                "initial_delay" => initial_delay = parse_duration(value.trim())?,
                "increment" => increment = parse_duration(value.trim())?,
                _ => warn!("Unknown ramp config key: {}", key),
            }
        }
    }
    
    Ok((initial_delay, increment))
}

/// Parse staggered pattern configuration: "offset_micros:1000" or "offset_ms:10"
fn parse_staggered_config(config: Option<&str>) -> Result<u64> {
    let config = config.unwrap_or("offset_ms:10");
    
    if let Some((key, value)) = config.split_once(':') {
        let parsed_value: u64 = value.trim().parse()?;
        
        match key.trim() {
            "offset_micros" => return Ok(parsed_value),
            "offset_ms" => return Ok(parsed_value * 1000), // Convert ms to microseconds
            _ => warn!("Unknown staggered config key: {}. Using offset_ms.", key),
        }
    }
    
    // Default to 10ms (10000 microseconds) for easier race condition testing
    Ok(10_000)
}

/// Parse poisson pattern configuration: "lambda:5.0"
fn parse_poisson_config(config: Option<&str>) -> Result<f64> {
    let config = config.unwrap_or("lambda:5.0");
    
    if let Some((key, value)) = config.split_once(':') {
        if key.trim() == "lambda" {
            return Ok(value.trim().parse()?);
        }
    }
    
    // Default lambda value
    Ok(5.0)
}

/// Parse duration string (e.g., "100ms", "2s", "500us")
fn parse_duration(duration_str: &str) -> Result<Duration> {
    if duration_str.ends_with("ms") {
        let ms: u64 = duration_str.trim_end_matches("ms").parse()?;
        Ok(Duration::from_millis(ms))
    } else if duration_str.ends_with("us") {
        let us: u64 = duration_str.trim_end_matches("us").parse()?;
        Ok(Duration::from_micros(us))
    } else if duration_str.ends_with("s") {
        let s: u64 = duration_str.trim_end_matches("s").parse()?;
        Ok(Duration::from_secs(s))
    } else {
        // Default to milliseconds
        let ms: u64 = duration_str.parse()?;
        Ok(Duration::from_millis(ms))
    }
}

/// Execute barrier pattern - all requests wait then fire simultaneously
async fn execute_barrier_pattern(
    clients: Vec<Client>,
    request_templates: Vec<ParsedRequest>,
    total_requests: usize,
    thread_count: usize,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Vec<tokio::task::JoinHandle<Result<RequestTiming>>> {
    println!("  🚧 Barrier: All {} requests will fire simultaneously", total_requests);
    
    // Create barrier for synchronized starts
    let barrier = Arc::new(Barrier::new(total_requests));
    let mut request_handles = Vec::new();
    
    for request_id in 0..total_requests {
        let thread_id = request_id % thread_count;
        let client = clients[request_id % clients.len()].clone();
        let barrier = barrier.clone();
        let request_template = request_templates[request_id % request_templates.len()].clone();
        let matcher_config_clone = matcher_config.cloned();
        
        let handle = tokio::spawn(async move {
            execute_single_request_with_barrier(
                request_id,
                thread_id,
                client,
                request_template,
                barrier,
                log_responses,
                matcher_config_clone.as_ref(),
            ).await
        });
        
        request_handles.push(handle);
    }
    
    request_handles
}

/// Execute burst pattern - release requests in waves
async fn execute_burst_pattern(
    clients: Vec<Client>,
    request_templates: Vec<ParsedRequest>,
    total_requests: usize,
    thread_count: usize,
    wave_size: usize,
    wave_delay: Duration,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Vec<tokio::task::JoinHandle<Result<RequestTiming>>> {
    println!("  🌊 Burst: {} requests in waves of {}, {}ms between waves", 
          total_requests, wave_size, wave_delay.as_millis());
    
    let mut request_handles = Vec::new();
    
    for wave_start in (0..total_requests).step_by(wave_size) {
        let wave_end = (wave_start + wave_size).min(total_requests);
        let wave_requests = wave_end - wave_start;
        
        debug!("Launching wave {}-{} ({} requests)", wave_start, wave_end - 1, wave_requests);
        
        // Create barrier for this wave
        let wave_barrier = Arc::new(Barrier::new(wave_requests));
        
        for request_id in wave_start..wave_end {
            let thread_id = request_id % thread_count;
            let client = clients[request_id % clients.len()].clone();
            let barrier = wave_barrier.clone();
            let request_template = request_templates[request_id % request_templates.len()].clone();
            let matcher_config_clone = matcher_config.cloned();
            
            let handle = tokio::spawn(async move {
                execute_single_request_with_barrier(
                    request_id,
                    thread_id,
                    client,
                    request_template,
                    barrier,
                    log_responses,
                    matcher_config_clone.as_ref(),
                ).await
            });
            
            request_handles.push(handle);
        }
        
        // Wait before launching next wave (except for the last wave)
        if wave_end < total_requests {
            sleep(wave_delay).await;
        }
    }
    
    request_handles
}

/// Execute ramp pattern - gradually increase request rate
async fn execute_ramp_pattern(
    clients: Vec<Client>,
    request_templates: Vec<ParsedRequest>,
    total_requests: usize,
    thread_count: usize,
    initial_delay: Duration,
    increment: Duration,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Vec<tokio::task::JoinHandle<Result<RequestTiming>>> {
    println!("  📈 Ramp: Starting {}ms delay, decreasing by {}ms each request", 
          initial_delay.as_millis(), increment.as_millis());
    
    let mut request_handles = Vec::new();
    let mut current_delay = initial_delay;
    
    for request_id in 0..total_requests {
        let thread_id = request_id % thread_count;
        let client = clients[request_id % clients.len()].clone();
        let request_template = request_templates[request_id % request_templates.len()].clone();
        let matcher_config_clone = matcher_config.cloned();
        
        let handle = tokio::spawn(async move {
            execute_single_request_immediate(
                request_id,
                thread_id,
                client,
                request_template,
                log_responses,
                matcher_config_clone.as_ref(),
            ).await
        });
        
        request_handles.push(handle);
        
        // Wait before launching next request
        if request_id < total_requests - 1 {
            sleep(current_delay).await;
            
            // Decrease delay (increase rate)
            if current_delay > increment {
                current_delay -= increment;
            } else {
                current_delay = Duration::from_micros(100); // Minimum delay
            }
        }
    }
    
    request_handles
}

/// Execute staggered pattern - microsecond precision staggered releases
async fn execute_staggered_pattern(
    clients: Vec<Client>,
    request_templates: Vec<ParsedRequest>,
    total_requests: usize,
    thread_count: usize,
    offset_micros: u64,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Vec<tokio::task::JoinHandle<Result<RequestTiming>>> {
    println!("  ⚡ Staggered: {}μs ({:.2}ms) offset between requests", 
          offset_micros, offset_micros as f64 / 1000.0);
    
    let mut request_handles = Vec::new();
    let start_time = Instant::now();
    
    for request_id in 0..total_requests {
        let thread_id = request_id % thread_count;
        let client = clients[request_id % clients.len()].clone();
        let request_template = request_templates[request_id % request_templates.len()].clone();
        let launch_time = start_time + Duration::from_micros(offset_micros * request_id as u64);
        let matcher_config_clone = matcher_config.cloned();
        
        let handle = tokio::spawn(async move {
            // Wait until scheduled launch time
            let now = Instant::now();
            if launch_time > now {
                sleep(launch_time - now).await;
            }
            
            execute_single_request_immediate(
                request_id,
                thread_id,
                client,
                request_template,
                log_responses,
                matcher_config_clone.as_ref(),
            ).await
        });
        
        request_handles.push(handle);
    }
    
    request_handles
}

/// Execute Poisson pattern - realistic user behavior simulation  
async fn execute_poisson_pattern(
    clients: Vec<Client>,
    request_templates: Vec<ParsedRequest>,
    total_requests: usize,
    thread_count: usize,
    lambda: f64,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Vec<tokio::task::JoinHandle<Result<RequestTiming>>> {
    println!("  🎲 Poisson: λ={} (avg {} requests/second)", lambda, lambda);
    
    let mut request_handles = Vec::new();
    let exp_dist = match Exp::new(lambda) {
        Ok(dist) => dist,
        Err(_) => {
            eprintln!("Error: Invalid Poisson lambda value: {} (must be > 0)", lambda);
            return request_handles;
        }
    };
    
    for request_id in 0..total_requests {
        let thread_id = request_id % thread_count;
        let client = clients[request_id % clients.len()].clone();
        let request_template = request_templates[request_id % request_templates.len()].clone();
        let matcher_config_clone = matcher_config.cloned();
        
        // Sample from exponential distribution for inter-arrival time
        let inter_arrival = exp_dist.sample(&mut rand::thread_rng());
        let delay = Duration::from_millis((inter_arrival * 1000.0) as u64);
        
        let handle = tokio::spawn(async move {
            if request_id > 0 {
                sleep(delay).await;
            }
            
            execute_single_request_immediate(
                request_id,
                thread_id,
                client,
                request_template,
                log_responses,
                matcher_config_clone.as_ref(),
            ).await
        });
        
        request_handles.push(handle);
    }
    
    request_handles
}

/// Collect and process execution results
fn collect_execution_results(
    results: Vec<Result<Result<RequestTiming>, tokio::task::JoinError>>,
    total_requests: usize,
    execution_duration: Duration,
) -> Result<ExecutionResults> {
    let mut request_timings = Vec::new();
    let mut successful_requests = 0;
    let mut failed_requests = 0;
    
    for result in results {
        match result {
            Ok(Ok(timing)) => {
                if timing.transport_success {
                    successful_requests += 1;
                } else {
                    failed_requests += 1;
                }
                request_timings.push(timing);
            }
            Ok(Err(e)) => {
                warn!("Request failed: {}", e);
                failed_requests += 1;
            }
            Err(e) => {
                warn!("Task panicked: {}", e);
                failed_requests += 1;
            }
        }
    }
    
    info!("Execution complete: {}/{} successful, {} failed, took {:?}", 
          successful_requests, total_requests, failed_requests, execution_duration);
    
    Ok(ExecutionResults {
        total_requests,
        successful_requests,
        failed_requests,
        request_timings,
        execution_duration,
    })
}

/// Execute validation requests - typically run after main concurrent tests to validate state
pub async fn execute_validation_requests(
    client_config: ClientConfig,
    request_templates: Vec<ParsedRequest>,
    log_responses: bool,
    matcher_config: Option<ResponseMatcherConfig>,
) -> Result<ExecutionResults> {
    info!("🔍 Executing {} validation request(s)...", request_templates.len());
    
    let execution_start = Instant::now();
    
    // Prepare single client for validation requests
    let clients = prepare_clients(&client_config, 1).await?;
    let client = clients.into_iter().next().unwrap();
    
    let mut results = Vec::new();
    
    // Execute validation requests sequentially for clarity and consistency
    for (request_id, request_template) in request_templates.iter().enumerate() {
        info!("🔍 Running validation request {}: {} {}", 
              request_id + 1, request_template.method, request_template.url);
        
        let result = execute_single_request_immediate(
            request_id,
            0, // thread_id = 0 for validation requests
            client.clone(),
            request_template.clone(),
            log_responses,
            matcher_config.as_ref(),
        ).await?;
        
        results.push(result);
    }
    
    let execution_end = Instant::now();
    let execution_duration = execution_end - execution_start;
    
    // Calculate metrics - simplified for validation
    let total_requests = results.len();
    let successful_requests = results.iter().filter(|r| r.transport_success).count();
    let failed_requests = total_requests - successful_requests;
    
    info!("🔍 Validation completed: {}/{} successful in {:?}", 
          successful_requests, total_requests, execution_duration);
    
    Ok(ExecutionResults {
        total_requests,
        successful_requests,
        failed_requests,
        request_timings: results,
        execution_duration,
    })
}

/// Execute a single HTTP request immediately (no barrier synchronization)
async fn execute_single_request_immediate(
    request_id: usize,
    thread_id: usize,
    client: Client,
    request_template: ParsedRequest,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Result<RequestTiming> {
    // Record start time immediately
    let start_time = Instant::now();
    
    // Build the request
    let method_str = request_template.method.as_str();
    let mut request_builder = client.request(
        reqwest::Method::from_bytes(method_str.as_bytes())
            .map_err(|_| anyhow::anyhow!("Invalid HTTP method: {}", method_str))?,
        request_template.url.clone()
    );
    
    // Determine if this is a multipart request
    let is_multipart = matches!(&request_template.body_type, RequestBody::Multipart(_));
    
    // Add headers (skip Content-Length as we'll calculate it from actual body)
    for (name, value) in request_template.headers.iter() {
        let header_name = name.as_str();
        // Skip Content-Length - we'll set it correctly based on actual body size
        if header_name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        // Skip Content-Type for multipart - reqwest will set it with boundary
        if header_name.eq_ignore_ascii_case("content-type") && is_multipart {
            continue;
        }
        let header_value = value.to_str()
            .map_err(|_| anyhow::anyhow!("Invalid header value for {}", header_name))?;
        request_builder = request_builder.header(header_name, header_value);
    }
    
    // Add body based on body type
    match &request_template.body_type {
        RequestBody::Raw(bytes) if !bytes.is_empty() => {
            let body_len = bytes.len();
            request_builder = request_builder
                .header("Content-Length", body_len.to_string())
                .body(bytes.clone());
        }
        RequestBody::Multipart(multipart) if !multipart.parts.is_empty() => {
            let form = build_multipart_form(&multipart.parts).await?;
            request_builder = request_builder.multipart(form);
        }
        _ => {}
    }
    
    // Execute the request
    let result = request_builder.send().await;
    let end_time = Instant::now();
    let duration_micros = (end_time - start_time).as_micros();
    
    debug!("Request {} completed in {}μs", request_id, duration_micros);
    
    // Process result - always capture response body for race condition analysis
    match result {
        Ok(response) => {
            let status_code = response.status().as_u16();
            
            // Extract headers using new helper function
            let response_headers = crate::response_matchers::extract_response_headers(&response);
            
            // Always capture response body for race condition analysis
            match response.text().await {
                Ok(body) => {
                    if log_responses {
                        debug!("Request {} response [{}]: {}", request_id, status_code, body);
                    }
                    let hash = calculate_response_hash(&body);
                    
                    create_successful_request_timing(
                        request_id,
                        thread_id,
                        start_time,
                        end_time,
                        duration_micros,
                        status_code,
                        Some(body),
                        Some(hash),
                        response_headers,
                        matcher_config,
                    )
                }
                Err(e) => {
                    debug!("Request {} response [{}]: Failed to read body: {}", request_id, status_code, e);
                    Ok(create_failed_request_timing(
                        request_id,
                        thread_id,
                        start_time,
                        end_time,
                        duration_micros,
                        format!("Failed to read response body: {}", e),
                    ))
                }
            }
        }
        Err(e) => {
            debug!("Request {} failed: {}", request_id, e);
            
            Ok(create_failed_request_timing(
                request_id,
                thread_id,
                start_time,
                end_time,
                duration_micros,
                e.to_string(),
            ))
        }
    }
}

/// Execute a single HTTP request with barrier synchronization for race condition testing
async fn execute_single_request_with_barrier(
    request_id: usize,
    thread_id: usize,
    client: Client,
    request_template: ParsedRequest,
    barrier: Arc<Barrier>,
    log_responses: bool,
    matcher_config: Option<&ResponseMatcherConfig>,
) -> Result<RequestTiming> {
    // Wait at barrier for synchronized start - critical for race condition detection
    debug!("Request {} waiting at barrier", request_id);
    barrier.wait().await;
    
    // Record precise start time immediately after barrier
    let start_time = Instant::now();
    
    // Build the request
    let method_str = request_template.method.as_str();
    let mut request_builder = client.request(
        reqwest::Method::from_bytes(method_str.as_bytes())
            .map_err(|_| anyhow::anyhow!("Invalid HTTP method: {}", method_str))?,
        request_template.url.clone()
    );
    
    // Determine if this is a multipart request
    let is_multipart = matches!(&request_template.body_type, RequestBody::Multipart(_));
    
    // Add headers (skip Content-Length as we'll calculate it from actual body)
    for (name, value) in request_template.headers.iter() {
        let header_name = name.as_str();
        // Skip Content-Length - we'll set it correctly based on actual body size
        if header_name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        // Skip Content-Type for multipart - reqwest will set it with boundary
        if header_name.eq_ignore_ascii_case("content-type") && is_multipart {
            continue;
        }
        let header_value = value.to_str()
            .map_err(|_| anyhow::anyhow!("Invalid header value for {}", header_name))?;
        request_builder = request_builder.header(header_name, header_value);
    }
    
    // Add body based on body type
    match &request_template.body_type {
        RequestBody::Raw(bytes) if !bytes.is_empty() => {
            let body_len = bytes.len();
            request_builder = request_builder
                .header("Content-Length", body_len.to_string())
                .body(bytes.clone());
        }
        RequestBody::Multipart(multipart) if !multipart.parts.is_empty() => {
            let form = build_multipart_form(&multipart.parts).await?;
            request_builder = request_builder.multipart(form);
        }
        _ => {}
    }
    
    // Execute the request
    let result = request_builder.send().await;
    let end_time = Instant::now();
    let duration_micros = (end_time - start_time).as_micros();
    
    debug!("Request {} completed in {}μs", request_id, duration_micros);
    
    // Process result - always capture response body for race condition analysis
    match result {
        Ok(response) => {
            let status_code = response.status().as_u16();
            
            // Extract headers using new helper function
            let response_headers = crate::response_matchers::extract_response_headers(&response);
            
            // Always capture response body for race condition analysis
            match response.text().await {
                Ok(body) => {
                    if log_responses {
                        debug!("Request {} response [{}]: {}", request_id, status_code, body);
                    }
                    let hash = calculate_response_hash(&body);
                    
                    create_successful_request_timing(
                        request_id,
                        thread_id,
                        start_time,
                        end_time,
                        duration_micros,
                        status_code,
                        Some(body),
                        Some(hash),
                        response_headers,
                        matcher_config,
                    )
                }
                Err(e) => {
                    debug!("Request {} response [{}]: Failed to read body: {}", request_id, status_code, e);
                    Ok(create_failed_request_timing(
                        request_id,
                        thread_id,
                        start_time,
                        end_time,
                        duration_micros,
                        format!("Failed to read response body: {}", e),
                    ))
                }
            }
        }
        Err(e) => {
            debug!("Request {} failed: {}", request_id, e);
            
            Ok(create_failed_request_timing(
                request_id,
                thread_id,
                start_time,
                end_time,
                duration_micros,
                status_code: None,
                success: false,
                error_message: Some(e.to_string()),
                response_body: None,
                response_hash: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    // ============================================
    // Duration Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_duration_milliseconds() {
        let result = parse_duration("100ms").unwrap();
        assert_eq!(result, Duration::from_millis(100));
    }
    
    #[test]
    fn test_parse_duration_seconds() {
        let result = parse_duration("5s").unwrap();
        assert_eq!(result, Duration::from_secs(5));
    }
    
    #[test]
    fn test_parse_duration_microseconds() {
        let result = parse_duration("500us").unwrap();
        assert_eq!(result, Duration::from_micros(500));
    }
    
    #[test]
    fn test_parse_duration_default_ms() {
        // No suffix defaults to milliseconds
        let result = parse_duration("250").unwrap();
        assert_eq!(result, Duration::from_millis(250));
    }
    
    #[test]
    fn test_parse_duration_invalid() {
        let result = parse_duration("notanumber");
        assert!(result.is_err());
    }
    
    #[test]
    fn test_parse_duration_zero() {
        let result = parse_duration("0ms").unwrap();
        assert_eq!(result, Duration::from_millis(0));
    }
    
    // ============================================
    // Launch Pattern Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_launch_pattern_barrier() {
        let result = parse_launch_pattern("barrier", None).unwrap();
        assert!(matches!(result, LaunchPattern::Barrier));
    }
    
    #[test]
    fn test_parse_launch_pattern_case_insensitive() {
        let result = parse_launch_pattern("BARRIER", None).unwrap();
        assert!(matches!(result, LaunchPattern::Barrier));
        
        let result = parse_launch_pattern("Burst", Some("wave_size:5")).unwrap();
        assert!(matches!(result, LaunchPattern::Burst { .. }));
    }
    
    #[test]
    fn test_parse_launch_pattern_unknown() {
        let result = parse_launch_pattern("unknown_pattern", None);
        assert!(result.is_err());
    }
    
    // ============================================
    // Burst Config Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_burst_config_default() {
        let (wave_size, wave_delay) = parse_burst_config(None).unwrap();
        assert_eq!(wave_size, 10);
        assert_eq!(wave_delay, Duration::from_millis(100));
    }
    
    #[test]
    fn test_parse_burst_config_custom() {
        let config = Some("wave_size:5,wave_delay:50ms");
        let (wave_size, wave_delay) = parse_burst_config(config).unwrap();
        assert_eq!(wave_size, 5);
        assert_eq!(wave_delay, Duration::from_millis(50));
    }
    
    #[test]
    fn test_parse_burst_config_partial() {
        // Only wave_size, wave_delay should use default
        let config = Some("wave_size:20");
        let (wave_size, wave_delay) = parse_burst_config(config).unwrap();
        assert_eq!(wave_size, 20);
        assert_eq!(wave_delay, Duration::from_millis(100));
    }
    
    #[test]
    fn test_parse_burst_config_unknown_key() {
        // Unknown keys should be ignored
        let config = Some("wave_size:5,unknown_key:value");
        let result = parse_burst_config(config);
        assert!(result.is_ok());
    }
    
    // ============================================
    // Ramp Config Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_ramp_config_default() {
        let (initial_delay, increment) = parse_ramp_config(None).unwrap();
        assert_eq!(initial_delay, Duration::from_secs(1));
        assert_eq!(increment, Duration::from_millis(100));
    }
    
    #[test]
    fn test_parse_ramp_config_custom() {
        let config = Some("initial_delay:2s,increment:50ms");
        let (initial_delay, increment) = parse_ramp_config(config).unwrap();
        assert_eq!(initial_delay, Duration::from_secs(2));
        assert_eq!(increment, Duration::from_millis(50));
    }
    
    #[test]
    fn test_parse_ramp_config_microseconds() {
        let config = Some("initial_delay:500ms,increment:100us");
        let (initial_delay, increment) = parse_ramp_config(config).unwrap();
        assert_eq!(initial_delay, Duration::from_millis(500));
        assert_eq!(increment, Duration::from_micros(100));
    }
    
    // ============================================
    // Staggered Config Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_staggered_config_default() {
        let offset = parse_staggered_config(None).unwrap();
        assert_eq!(offset, 10_000); // 10ms in microseconds
    }
    
    #[test]
    fn test_parse_staggered_config_micros() {
        let config = Some("offset_micros:500");
        let offset = parse_staggered_config(config).unwrap();
        assert_eq!(offset, 500);
    }
    
    #[test]
    fn test_parse_staggered_config_ms() {
        let config = Some("offset_ms:15");
        let offset = parse_staggered_config(config).unwrap();
        assert_eq!(offset, 15_000); // 15ms = 15000us
    }
    
    #[test]
    fn test_parse_staggered_config_zero() {
        let config = Some("offset_micros:0");
        let offset = parse_staggered_config(config).unwrap();
        assert_eq!(offset, 0);
    }
    
    // ============================================
    // Poisson Config Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_poisson_config_default() {
        let lambda = parse_poisson_config(None).unwrap();
        assert_eq!(lambda, 5.0);
    }
    
    #[test]
    fn test_parse_poisson_config_custom() {
        let config = Some("lambda:8.5");
        let lambda = parse_poisson_config(config).unwrap();
        assert_eq!(lambda, 8.5);
    }
    
    #[test]
    fn test_parse_poisson_config_zero() {
        let config = Some("lambda:0.0");
        let lambda = parse_poisson_config(config).unwrap();
        assert_eq!(lambda, 0.0);
    }
    
    #[test]
    fn test_parse_poisson_config_invalid() {
        let config = Some("lambda:not_a_number");
        let result = parse_poisson_config(config);
        assert!(result.is_err());
    }
    
    // ============================================
    // Response Hash Tests
    // ============================================
    
    #[test]
    fn test_calculate_response_hash_consistency() {
        let body = "same content";
        let hash1 = calculate_response_hash(body);
        let hash2 = calculate_response_hash(body);
        assert_eq!(hash1, hash2);
    }
    
    #[test]
    fn test_calculate_response_hash_different() {
        let hash1 = calculate_response_hash("content a");
        let hash2 = calculate_response_hash("content b");
        assert_ne!(hash1, hash2);
    }
    
    #[test]
    fn test_calculate_response_hash_empty() {
        let hash = calculate_response_hash("");
        // Should still produce a valid hash
        assert!(hash > 0 || hash == 0);
    }
    
    #[test]
    fn test_calculate_response_hash_json() {
        let json1 = r#"{"balance": 100.00}"#;
        let json2 = r#"{"balance": 100.00}"#;
        let json3 = r#"{"balance": 99.00}"#;
        
        assert_eq!(calculate_response_hash(json1), calculate_response_hash(json2));
        assert_ne!(calculate_response_hash(json1), calculate_response_hash(json3));
    }
    
    // ============================================
    // Launch Pattern with Full Config Tests
    // ============================================
    
    #[test]
    fn test_launch_pattern_burst_full() {
        let result = parse_launch_pattern("burst", Some("wave_size:20,wave_delay:200ms")).unwrap();
        match result {
            LaunchPattern::Burst { wave_size, wave_delay } => {
                assert_eq!(wave_size, 20);
                assert_eq!(wave_delay, Duration::from_millis(200));
            }
            _ => panic!("Expected Burst pattern"),
        }
    }
    
    #[test]
    fn test_launch_pattern_staggered_full() {
        let result = parse_launch_pattern("staggered", Some("offset_micros:1500")).unwrap();
        match result {
            LaunchPattern::Staggered { offset_micros } => {
                assert_eq!(offset_micros, 1500);
            }
            _ => panic!("Expected Staggered pattern"),
        }
    }
    
    #[test]
    fn test_launch_pattern_ramp_full() {
        let result = parse_launch_pattern("ramp", Some("initial_delay:500ms,increment:25ms")).unwrap();
        match result {
            LaunchPattern::Ramp { initial_delay, increment } => {
                assert_eq!(initial_delay, Duration::from_millis(500));
                assert_eq!(increment, Duration::from_millis(25));
            }
            _ => panic!("Expected Ramp pattern"),
        }
    }
    
    #[test]
    fn test_launch_pattern_poisson_full() {
        let result = parse_launch_pattern("poisson", Some("lambda:12.5")).unwrap();
        match result {
            LaunchPattern::Poisson { lambda } => {
                assert_eq!(lambda, 12.5);
            }
            _ => panic!("Expected Poisson pattern"),
        }
    }
}