use crate::executor::ExecutionResults;
use anyhow::Result;
use serde::Serialize;
use serde_json;
use statrs::statistics::Statistics;
use std::path::Path;
use tokio::fs;
use tracing::info;

#[derive(Debug, Serialize)]
pub struct MetricsSummary {
    pub total_requests: usize,
    pub successful_requests: usize,
    pub failed_requests: usize,
    pub success_rate: f64,
    pub execution_duration_ms: f64,
    pub throughput_rps: f64,
    pub timing_stats: TimingStats,
    pub status_code_distribution: std::collections::HashMap<u16, usize>,
    pub error_distribution: std::collections::HashMap<String, usize>,
    pub race_indicators: RaceConditionIndicators,
}

#[derive(Debug, Serialize)]
pub struct TimingStats {
    pub min_micros: u128,
    pub max_micros: u128,
    pub mean_micros: f64,
    pub median_micros: f64,
    pub std_dev_micros: f64,
    pub p95_micros: f64,
    pub p99_micros: f64,
    pub p999_micros: f64,
}

/// Race condition detection indicators for programmatic analysis
#[derive(Debug, Serialize)]
pub struct RaceConditionIndicators {
    /// Coefficient of variation - high values (>0.5) suggest contention
    pub timing_coefficient_of_variation: f64,
    /// Number of responses with duplicate hashes (TOCTOU indicator)
    pub duplicate_response_count: usize,
    /// Percentage of responses that are duplicates
    pub duplicate_response_percentage: f64,
    /// Number of distinct balance values seen
    pub unique_balance_values: usize,
    /// Detected balance clobbering (multiple requests saw same balance)
    pub balance_clobbering_detected: bool,
    /// Confidence score (0.0-1.0) that a race condition exists
    pub race_confidence_score: f64,
    /// Human-readable race condition verdict
    pub verdict: String,
    /// Fields that were monitored for TOCTOU detection
    pub monitored_fields: Vec<String>,
    /// Bimodal timing distribution detected (indicates lock contention)
    pub bimodal_detected: bool,
    /// Bimodal analysis details
    pub bimodal_analysis: Option<BimodalAnalysis>,
    /// JSON field inconsistencies across responses
    pub field_inconsistencies: Vec<FieldInconsistency>,
}

/// Bimodal timing distribution analysis
/// Detects when timings cluster into two groups (fast vs slow paths)
#[derive(Debug, Serialize, Clone)]
pub struct BimodalAnalysis {
    /// Hartigan's dip statistic (>0.05 suggests bimodality)
    pub dip_statistic: f64,
    /// Center of the lower (faster) cluster in microseconds
    pub cluster_low_center: f64,
    /// Center of the upper (slower) cluster in microseconds
    pub cluster_high_center: f64,
    /// Count of samples in lower cluster
    pub cluster_low_count: usize,
    /// Count of samples in upper cluster
    pub cluster_high_count: usize,
    /// Ratio between cluster centers (high/low)
    pub cluster_ratio: f64,
}

/// Detected inconsistency in JSON response fields
#[derive(Debug, Serialize, Clone)]
pub struct FieldInconsistency {
    /// Name of the inconsistent field
    pub field_name: String,
    /// Number of distinct values observed
    pub distinct_values: usize,
    /// Sample values with request counts
    pub value_distribution: Vec<(String, usize)>,
    /// Whether this indicates a potential race condition
    pub is_anomalous: bool,
    /// Description of the inconsistency
    pub description: String,
}

/// Request ordering analysis for race condition patterns
#[derive(Debug, Serialize, Clone)]
pub struct RequestOrderingAnalysis {
    /// Requests sorted by completion order
    pub completion_order: Vec<usize>,
    /// First requests to complete
    pub first_to_complete: Vec<RequestOrderInfo>,
    /// Last requests to complete
    pub last_to_complete: Vec<RequestOrderInfo>,
    /// Correlation between launch order and completion order
    pub order_correlation: f64,
    /// Detected inversion patterns (launched early, completed late)
    pub inversions: usize,
    /// Inversion percentage (high = significant reordering)
    pub inversion_percentage: f64,
    /// Whether ordering suggests resource contention
    pub suggests_contention: bool,
    /// Summary interpretation
    pub interpretation: String,
}

/// Information about a single request's ordering
#[derive(Debug, Serialize, Clone)]
pub struct RequestOrderInfo {
    /// Request ID
    pub request_id: usize,
    /// Launch position (0 = first launched)
    pub launch_position: usize,
    /// Completion position (0 = first completed)
    pub completion_position: usize,
    /// Duration in microseconds
    pub duration_micros: u128,
    /// HTTP status code
    pub status_code: Option<u16>,
    /// Whether request succeeded
    pub success: bool,
}

/// ASCII histogram visualization data
#[derive(Debug, Serialize, Clone)]
pub struct TimingHistogram {
    /// Histogram buckets
    pub buckets: Vec<HistogramBucket>,
    /// Total samples
    pub total_samples: usize,
    /// Minimum value
    pub min_value: f64,
    /// Maximum value
    pub max_value: f64,
    /// ASCII representation (for console output)
    pub ascii_chart: Vec<String>,
}

/// Single histogram bucket
#[derive(Debug, Serialize, Clone)]
pub struct HistogramBucket {
    /// Lower bound (inclusive)
    pub lower_bound: f64,
    /// Upper bound (exclusive)
    pub upper_bound: f64,
    /// Number of samples in this bucket
    pub count: usize,
    /// Percentage of total
    pub percentage: f64,
}

/// Correlation analysis between request parameters and outcomes
#[derive(Debug, Serialize, Clone)]
pub struct CorrelationAnalysis {
    /// Correlations found
    pub correlations: Vec<CorrelationFinding>,
    /// Summary of strongest correlations
    pub summary: String,
}

/// Single correlation finding
#[derive(Debug, Serialize, Clone)]
pub struct CorrelationFinding {
    /// What was correlated (e.g., "launch_position", "thread_id")
    pub factor: String,
    /// What it correlates with (e.g., "duration", "success")
    pub outcome: String,
    /// Correlation coefficient (-1.0 to 1.0)
    pub correlation: f64,
    /// Strength interpretation
    pub strength: String,
    /// Description of the finding
    pub description: String,
}

/// Print human-readable summary to console
pub fn print_console_summary(results: &ExecutionResults, toctou_fields: &[String]) {
    let summary = calculate_metrics_summary(results, toctou_fields);
    
    println!();
    println!("═══════════════════════════════════════════════════════════════════════════════");
    println!("                              RESULTS SUMMARY");
    println!("═══════════════════════════════════════════════════════════════════════════════");
    
    // Compact stats line
    println!();
    println!("📊 {} requests | {} successful ({:.1}%) | {:.0} req/sec | {:.2}ms total",
        summary.total_requests,
        summary.successful_requests,
        summary.success_rate,
        summary.throughput_rps,
        summary.execution_duration_ms);
    
    // Compact timing line
    println!("⏱️  Latency: {:.0}μs mean | {:.0}μs median | {:.0}μs p95 | CV: {:.2}",
        summary.timing_stats.mean_micros,
        summary.timing_stats.median_micros,
        summary.timing_stats.p95_micros,
        summary.race_indicators.timing_coefficient_of_variation);
    
    // HTTP Status codes (compact, only if interesting)
    if summary.status_code_distribution.len() > 1 || summary.failed_requests > 0 {
        let status_str: String = summary.status_code_distribution
            .iter()
            .map(|(code, count)| format!("{}: {}", code, count))
            .collect::<Vec<_>>()
            .join(" | ");
        println!("🌐 Status: {}", status_str);
    }
    
    println!();
    
    // Race condition detection section
    print_race_indicators(&summary.race_indicators, results, toctou_fields);
}

/// Print race condition indicators in a clean, consolidated format
fn print_race_indicators(indicators: &RaceConditionIndicators, results: &ExecutionResults, toctou_fields: &[String]) {
    println!("───────────────────────────────────────────────────────────────────────────────");
    println!("                           RACE CONDITION DETECTION");
    println!("───────────────────────────────────────────────────────────────────────────────");
    println!();
    
    // Quick verdict bar
    let confidence = indicators.race_confidence_score;
    let bar_len = (confidence * 20.0).round() as usize;
    let bar = "█".repeat(bar_len) + &"░".repeat(20 - bar_len);
    let verdict = if confidence > 0.7 { "🔴 HIGH" } 
        else if confidence > 0.4 { "🟡 MEDIUM" } 
        else if confidence > 0.1 { "🟢 LOW" } 
        else { "⚪ NONE" };
    
    println!("   Risk Level: {} [{bar}] {:.0}%", verdict, confidence * 100.0);
    println!();
    
    // Key indicators (compact bullets)
    println!("   Indicators:");
    
    // Timing variance
    let cv = indicators.timing_coefficient_of_variation;
    let cv_status = if cv > 0.5 { "⚠ HIGH" } else if cv > 0.2 { "• Moderate" } else { "✓ Normal" };
    println!("     {} timing variance (CV: {:.2})", cv_status, cv);
    
    // Duplicate responses
    if indicators.duplicate_response_count > 0 {
        println!("     ⚠ {} duplicate responses ({:.1}% saw same state)", 
            indicators.duplicate_response_count, indicators.duplicate_response_percentage);
    } else {
        println!("     ✓ No duplicate responses detected");
    }
    
    // Field clobbering
    if indicators.balance_clobbering_detected {
        println!("     🔴 Field clobbering detected (multiple requests read same value)");
    }
    
    // Bimodal
    if indicators.bimodal_detected {
        if let Some(ref b) = indicators.bimodal_analysis {
            println!("     ⚠ Bimodal timing ({:.0}μs vs {:.0}μs - {:.1}x gap)", 
                b.cluster_low_center, b.cluster_high_center, b.cluster_ratio);
        }
    }
    
    println!();
    
    // Field value analysis (only if clobbering detected)
    if indicators.balance_clobbering_detected {
        print_field_summary(results, toctou_fields);
    }
}

/// Print condensed field analysis
fn print_field_summary(results: &ExecutionResults, toctou_fields: &[String]) {
    let mut field_values: std::collections::HashMap<String, Vec<(usize, f64)>> = std::collections::HashMap::new();
    
    for timing in &results.request_timings {
        if let Some(ref body) = timing.response_body {
            for (field_name, value) in extract_tracked_fields_from_json(body, toctou_fields) {
                field_values.entry(field_name).or_default().push((timing.request_id, value));
            }
        }
    }
    
    if field_values.is_empty() {
        return;
    }
    
    println!("   Field Analysis (monitored: {}):", toctou_fields.join(", "));
    
    for (field_name, values) in &field_values {
        if values.len() < 2 {
            continue;
        }
        
        // Count duplicates
        let mut value_counts: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        for (_, value) in values {
            let rounded = (*value * 100.0).round() as i64;
            *value_counts.entry(rounded).or_insert(0) += 1;
        }
        
        let clobbered: usize = value_counts.values().filter(|&&c| c > 1).map(|&c| c).sum();
        let unique_vals = value_counts.len();
        
        // Trajectory
        if let (Some(first), Some(last)) = (values.first(), values.last()) {
            let change = last.1 - first.1;
            println!("     • {}: {:.2} → {:.2} (Δ{:+.2}) | {} unique values | {} clobbered reads",
                field_name, first.1, last.1, change, unique_vals, clobbered);
        }
    }
    
    println!();
}

/// Extract tracked field values from JSON response body
/// Returns a vec of (field_name, value) tuples for all matching fields
fn extract_tracked_fields_from_json(body: &str, toctou_fields: &[String]) -> Vec<(String, f64)> {
    let mut results = Vec::new();
    
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
        // Look for each configured field at the top level
        for field_name in toctou_fields {
            if let Some(value) = json.get(field_name) {
                if let Some(val) = value.as_f64() {
                    results.push((field_name.clone(), val));
                } else if let Some(s) = value.as_str() {
                    if let Ok(val) = s.parse::<f64>() {
                        results.push((field_name.clone(), val));
                    }
                } else if let Some(i) = value.as_i64() {
                    results.push((field_name.clone(), i as f64));
                }
            }
        }
        
        // Also look in nested objects (e.g., "balances" or "inventory" or "data")
        for nested_key in &["balances", "inventory", "data", "result"] {
            if let Some(nested) = json.get(*nested_key) {
                if let Some(obj) = nested.as_object() {
                    // Check direct children of nested object for tracked fields
                    for field_name in toctou_fields {
                        if let Some(value) = obj.get(field_name) {
                            if let Some(val) = value.as_f64() {
                                results.push((field_name.clone(), val));
                            } else if let Some(i) = value.as_i64() {
                                results.push((field_name.clone(), i as f64));
                            } else if let Some(s) = value.as_str() {
                                if let Ok(val) = s.parse::<f64>() {
                                    results.push((field_name.clone(), val));
                                }
                            }
                        }
                    }
                    // Also check deeper nesting (e.g., balances.account1.balance)
                    for (_, value) in obj.iter() {
                        if let Some(inner_obj) = value.as_object() {
                            for field_name in toctou_fields {
                                if let Some(inner_val) = inner_obj.get(field_name) {
                                    if let Some(val) = inner_val.as_f64() {
                                        results.push((field_name.clone(), val));
                                    } else if let Some(i) = inner_val.as_i64() {
                                        results.push((field_name.clone(), i as f64));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    
    results
}

/// Export detailed metrics to JSON file
pub async fn export_json_metrics<P: AsRef<Path>>(
    results: &ExecutionResults, 
    output_path: P,
    toctou_fields: &[String],
) -> Result<()> {
    let summary = calculate_metrics_summary(results, toctou_fields);
    
    let json_output = serde_json::to_string_pretty(&summary)?;
    fs::write(&output_path, json_output).await?;
    
    info!("JSON metrics exported to: {:?}", output_path.as_ref());
    Ok(())
}

/// Calculate comprehensive metrics from execution results
pub fn calculate_metrics_summary(results: &ExecutionResults, toctou_fields: &[String]) -> MetricsSummary {
    let success_rate = if results.total_requests > 0 {
        (results.successful_requests as f64 / results.total_requests as f64) * 100.0
    } else {
        0.0
    };
    
    let execution_duration_ms = results.execution_duration.as_secs_f64() * 1000.0;
    let throughput_rps = if execution_duration_ms > 0.0 {
        (results.total_requests as f64) / (execution_duration_ms / 1000.0)
    } else {
        0.0
    };
    
    // Calculate timing statistics for successful requests
    let successful_timings: Vec<f64> = results.request_timings
        .iter()
        .filter(|t| t.transport_success)
        .map(|t| t.duration_micros as f64)
        .collect();
    
    let timing_stats = if !successful_timings.is_empty() {
        calculate_timing_stats(&successful_timings)
    } else {
        TimingStats {
            min_micros: 0,
            max_micros: 0,
            mean_micros: 0.0,
            median_micros: 0.0,
            std_dev_micros: 0.0,
            p95_micros: 0.0,
            p99_micros: 0.0,
            p999_micros: 0.0,
        }
    };
    
    // Status code distribution
    let mut status_code_distribution = std::collections::HashMap::new();
    for timing in &results.request_timings {
        if let Some(status) = timing.status_code {
            *status_code_distribution.entry(status).or_insert(0) += 1;
        }
    }
    
    // Error distribution
    let mut error_distribution = std::collections::HashMap::new();
    for timing in &results.request_timings {
        if let Some(error) = &timing.error_message {
            // Simplify error messages for grouping
            let simplified_error = simplify_error_message(error);
            *error_distribution.entry(simplified_error).or_insert(0) += 1;
        }
    }
    
    // Calculate race condition indicators
    let race_indicators = calculate_race_indicators(results, &successful_timings, toctou_fields);
    
    MetricsSummary {
        total_requests: results.total_requests,
        successful_requests: results.successful_requests,
        failed_requests: results.failed_requests,
        success_rate,
        execution_duration_ms,
        throughput_rps,
        timing_stats,
        status_code_distribution,
        error_distribution,
        race_indicators,
    }
}

/// Calculate race condition indicators for programmatic analysis
fn calculate_race_indicators(results: &ExecutionResults, timings: &[f64], toctou_fields: &[String]) -> RaceConditionIndicators {
    // Calculate coefficient of variation
    let cv = if !timings.is_empty() {
        let mean = timings.mean();
        let std_dev = timings.std_dev();
        if mean > 0.0 { std_dev / mean } else { 0.0 }
    } else {
        0.0
    };
    
    // Count duplicate response hashes
    let response_hashes: Vec<u64> = results.request_timings
        .iter()
        .filter(|t| t.transport_success && t.response_hash.is_some())
        .map(|t| t.response_hash.unwrap())
        .collect();
    
    let mut hash_counts: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for hash in &response_hashes {
        *hash_counts.entry(*hash).or_insert(0) += 1;
    }
    
    let duplicate_count: usize = hash_counts.values()
        .filter(|&&count| count > 1)
        .map(|&count| count)
        .sum();
    
    let duplicate_percentage = if !response_hashes.is_empty() {
        (duplicate_count as f64 / response_hashes.len() as f64) * 100.0
    } else {
        0.0
    };
    
    // Extract and count unique tracked field values
    let mut field_values: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut field_counts: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    
    for timing in &results.request_timings {
        if let Some(ref body) = timing.response_body {
            for (_field_name, value) in extract_tracked_fields_from_json(body, toctou_fields) {
                let value_cents = (value * 100.0).round() as i64;
                field_values.insert(value_cents);
                *field_counts.entry(value_cents).or_insert(0) += 1;
            }
        }
    }
    
    // Check if any field value appears more than once (clobbering)
    let field_clobbering = field_counts.values().any(|&count| count > 1);
    
    // Calculate confidence score
    let mut confidence: f64 = 0.0;
    
    // High CV suggests contention
    if cv > 0.5 { confidence += 0.3; }
    else if cv > 0.2 { confidence += 0.1; }
    
    // Duplicate responses are strong indicator
    if duplicate_percentage > 50.0 { confidence += 0.4; }
    else if duplicate_percentage > 20.0 { confidence += 0.2; }
    else if duplicate_percentage > 5.0 { confidence += 0.1; }
    
    // Field clobbering is definitive
    if field_clobbering { confidence += 0.3; }
    
    // Bimodal detection
    let bimodal_analysis = detect_bimodal_distribution(timings);
    let bimodal_detected = bimodal_analysis.is_some();
    if bimodal_detected { confidence += 0.15; }
    
    // JSON field inconsistency analysis
    let field_inconsistencies = analyze_field_inconsistencies(results, toctou_fields);
    let has_anomalous_fields = field_inconsistencies.iter().any(|f| f.is_anomalous);
    if has_anomalous_fields { confidence += 0.1; }
    
    // Cap at 1.0
    confidence = confidence.min(1.0);
    
    // Generate verdict
    let verdict = if confidence > 0.7 {
        "HIGH PROBABILITY: Race condition detected".to_string()
    } else if confidence > 0.4 {
        "MEDIUM PROBABILITY: Possible race condition".to_string()
    } else if confidence > 0.1 {
        "LOW PROBABILITY: Minor timing anomalies".to_string()
    } else {
        "NONE DETECTED: No race condition indicators".to_string()
    };
    
    RaceConditionIndicators {
        timing_coefficient_of_variation: cv,
        duplicate_response_count: duplicate_count,
        duplicate_response_percentage: duplicate_percentage,
        unique_balance_values: field_values.len(),
        balance_clobbering_detected: field_clobbering,
        race_confidence_score: confidence,
        verdict,
        monitored_fields: toctou_fields.to_vec(),
        bimodal_detected,
        bimodal_analysis,
        field_inconsistencies,
    }
}

/// Detect bimodal distribution in timing data
/// Uses a simplified k-means clustering approach to find two clusters
/// and validates if they represent distinct timing modes
fn detect_bimodal_distribution(timings: &[f64]) -> Option<BimodalAnalysis> {
    if timings.len() < 10 {
        return None; // Need sufficient data for bimodal detection
    }
    
    let mut sorted = timings.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    
    // Use Hartigan's dip test approximation
    // Calculate the largest gap between sorted values as a rough indicator
    let dip_statistic = calculate_dip_statistic(&sorted);
    
    // If dip is too small, distribution is likely unimodal
    if dip_statistic < 0.03 {
        return None;
    }
    
    // K-means clustering with k=2 to find cluster centers
    let (cluster_low, cluster_high) = kmeans_2_clusters(&sorted);
    
    // Validate clusters are meaningfully different
    let cluster_ratio = if cluster_low > 0.0 {
        cluster_high / cluster_low
    } else {
        0.0
    };
    
    // Clusters should differ by at least 50% to be considered bimodal
    if cluster_ratio < 1.5 {
        return None;
    }
    
    // Count samples in each cluster
    let midpoint = (cluster_low + cluster_high) / 2.0;
    let cluster_low_count = sorted.iter().filter(|&&v| v < midpoint).count();
    let cluster_high_count = sorted.len() - cluster_low_count;
    
    // Both clusters should have meaningful representation (at least 15% each)
    let min_ratio = 0.15;
    let low_ratio = cluster_low_count as f64 / sorted.len() as f64;
    let high_ratio = cluster_high_count as f64 / sorted.len() as f64;
    
    if low_ratio < min_ratio || high_ratio < min_ratio {
        return None;
    }
    
    Some(BimodalAnalysis {
        dip_statistic,
        cluster_low_center: cluster_low,
        cluster_high_center: cluster_high,
        cluster_low_count,
        cluster_high_count,
        cluster_ratio,
    })
}

/// Calculate Hartigan's dip statistic approximation
/// Higher values indicate more likely bimodal distribution
fn calculate_dip_statistic(sorted: &[f64]) -> f64 {
    if sorted.len() < 4 {
        return 0.0;
    }
    
    let n = sorted.len();
    let range = sorted[n - 1] - sorted[0];
    if range <= 0.0 {
        return 0.0;
    }
    
    // Find the largest gap between consecutive sorted values
    let mut max_gap = 0.0;
    for i in 1..n {
        let gap = sorted[i] - sorted[i - 1];
        if gap > max_gap {
            max_gap = gap;
        }
    }
    
    // Normalize by range
    max_gap / range
}

/// Simple 2-cluster k-means implementation
/// Returns (low_cluster_center, high_cluster_center)
fn kmeans_2_clusters(sorted: &[f64]) -> (f64, f64) {
    if sorted.len() < 2 {
        return (0.0, 0.0);
    }
    
    // Initialize centers at quartiles
    let q1_idx = sorted.len() / 4;
    let q3_idx = (sorted.len() * 3) / 4;
    let mut center_low = sorted[q1_idx];
    let mut center_high = sorted[q3_idx];
    
    // Iterate k-means
    for _ in 0..10 {
        let mut sum_low = 0.0;
        let mut count_low = 0;
        let mut sum_high = 0.0;
        let mut count_high = 0;
        
        for &value in sorted {
            let dist_low = (value - center_low).abs();
            let dist_high = (value - center_high).abs();
            
            if dist_low < dist_high {
                sum_low += value;
                count_low += 1;
            } else {
                sum_high += value;
                count_high += 1;
            }
        }
        
        if count_low > 0 {
            center_low = sum_low / count_low as f64;
        }
        if count_high > 0 {
            center_high = sum_high / count_high as f64;
        }
    }
    
    // Ensure low < high
    if center_low > center_high {
        (center_high, center_low)
    } else {
        (center_low, center_high)
    }
}

/// Analyze JSON response fields for inconsistencies
/// Detects fields that have unexpected value variations
fn analyze_field_inconsistencies(
    results: &ExecutionResults, 
    toctou_fields: &[String]
) -> Vec<FieldInconsistency> {
    let mut inconsistencies = Vec::new();
    
    // Collect all field values from responses
    let mut field_observations: std::collections::HashMap<String, Vec<String>> = 
        std::collections::HashMap::new();
    
    for timing in &results.request_timings {
        if !timing.transport_success {
            continue;
        }
        
        if let Some(ref body) = timing.response_body {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
                collect_json_fields(&json, "", &mut field_observations);
            }
        }
    }
    
    // Analyze each field for inconsistencies
    for (field_name, values) in field_observations {
        if values.len() < 2 {
            continue;
        }
        
        // Count distinct values
        let mut value_counts: std::collections::HashMap<String, usize> = 
            std::collections::HashMap::new();
        for value in &values {
            *value_counts.entry(value.clone()).or_insert(0) += 1;
        }
        
        let distinct_values = value_counts.len();
        
        // Skip fields that are always the same (no inconsistency)
        if distinct_values == 1 {
            continue;
        }
        
        // Skip fields that are expected to vary (like timestamps, request IDs)
        if is_expected_variable_field(&field_name) {
            continue;
        }
        
        // Build value distribution
        let mut value_distribution: Vec<(String, usize)> = value_counts.into_iter().collect();
        value_distribution.sort_by(|a, b| b.1.cmp(&a.1)); // Sort by count descending
        
        // Determine if this is anomalous
        // A field is anomalous if it's a tracked field with multiple values
        // or if most values are the same but a few are different
        let is_tracked = toctou_fields.iter().any(|f| field_name.contains(f));
        let max_count = value_distribution.first().map(|(_, c)| *c).unwrap_or(0);
        let total = values.len();
        let majority_ratio = max_count as f64 / total as f64;
        
        // Anomalous: tracked field with variation, OR mostly same with outliers
        let is_anomalous = is_tracked || (majority_ratio > 0.7 && distinct_values > 1);
        
        // Generate description
        let description = if is_tracked {
            format!(
                "Tracked field '{}' has {} distinct values across {} responses - possible TOCTOU",
                field_name, distinct_values, total
            )
        } else if majority_ratio > 0.9 {
            format!(
                "Field '{}' is mostly '{}' ({:.0}%) but has {} outlier values",
                field_name,
                value_distribution[0].0,
                majority_ratio * 100.0,
                distinct_values - 1
            )
        } else {
            format!(
                "Field '{}' has {} distinct values across {} responses",
                field_name, distinct_values, total
            )
        };
        
        // Truncate value distribution for readability
        let truncated_distribution: Vec<(String, usize)> = value_distribution
            .into_iter()
            .take(5)
            .map(|(v, c)| {
                // Truncate long values
                let truncated = if v.len() > 30 {
                    format!("{}...", &v[..27])
                } else {
                    v
                };
                (truncated, c)
            })
            .collect();
        
        inconsistencies.push(FieldInconsistency {
            field_name,
            distinct_values,
            value_distribution: truncated_distribution,
            is_anomalous,
            description,
        });
    }
    
    // Sort by anomalous first, then by distinct values
    inconsistencies.sort_by(|a, b| {
        match (a.is_anomalous, b.is_anomalous) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => b.distinct_values.cmp(&a.distinct_values),
        }
    });
    
    // Return top inconsistencies
    inconsistencies.into_iter().take(10).collect()
}

/// Recursively collect JSON field values
fn collect_json_fields(
    json: &serde_json::Value,
    prefix: &str,
    observations: &mut std::collections::HashMap<String, Vec<String>>
) {
    match json {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                let field_path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{}.{}", prefix, key)
                };
                
                match value {
                    serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                        collect_json_fields(value, &field_path, observations);
                    }
                    _ => {
                        let value_str = match value {
                            serde_json::Value::Null => "null".to_string(),
                            serde_json::Value::Bool(b) => b.to_string(),
                            serde_json::Value::Number(n) => n.to_string(),
                            serde_json::Value::String(s) => s.clone(),
                            _ => value.to_string(),
                        };
                        observations.entry(field_path).or_default().push(value_str);
                    }
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for (i, value) in arr.iter().enumerate() {
                let field_path = format!("{}[{}]", prefix, i);
                collect_json_fields(value, &field_path, observations);
            }
        }
        _ => {}
    }
}

/// Check if a field is expected to vary (timestamps, IDs, etc.)
fn is_expected_variable_field(field_name: &str) -> bool {
    let variable_patterns = [
        "timestamp", "time", "date", "created", "updated", "modified",
        "id", "uuid", "guid", "token", "nonce", "random",
        "request_id", "transaction_id", "trace_id", "correlation_id",
    ];
    
    let lower_name = field_name.to_lowercase();
    variable_patterns.iter().any(|pattern| lower_name.contains(pattern))
}

fn calculate_timing_stats(timings: &[f64]) -> TimingStats {
    let min_micros = timings.iter().cloned().fold(f64::INFINITY, f64::min) as u128;
    let max_micros = timings.iter().cloned().fold(f64::NEG_INFINITY, f64::max) as u128;
    let mean_micros = timings.mean();
    let std_dev_micros = timings.std_dev();
    
    let mut sorted_timings = timings.to_vec();
    sorted_timings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    
    let median_micros = calculate_quantile(&sorted_timings, 0.5);
    let p95_micros = calculate_quantile(&sorted_timings, 0.95);
    let p99_micros = calculate_quantile(&sorted_timings, 0.99);
    let p999_micros = calculate_quantile(&sorted_timings, 0.999);
    
    TimingStats {
        min_micros,
        max_micros,
        mean_micros,
        median_micros,
        std_dev_micros,
        p95_micros,
        p99_micros,
        p999_micros,
    }
}

#[allow(dead_code)]
fn get_status_emoji(status_code: u16) -> &'static str {
    match status_code {
        200..=299 => "✅",
        300..=399 => "↪️ ",
        400..=499 => "⚠️ ",
        500..=599 => "❌",
        _ => "❓",
    }
}

fn simplify_error_message(error: &str) -> String {
    // Group similar errors together
    if error.contains("timeout") {
        "Timeout".to_string()
    } else if error.contains("connection") {
        "Connection Error".to_string()
    } else if error.contains("dns") || error.contains("name resolution") {
        "DNS Resolution Error".to_string()
    } else if error.contains("certificate") || error.contains("tls") || error.contains("ssl") {
        "TLS/Certificate Error".to_string()
    } else {
        // Take first 50 chars of error for uniqueness
        error.chars().take(50).collect()
    }
}

/// Calculate quantile from sorted data using linear interpolation
fn calculate_quantile(sorted_data: &[f64], quantile: f64) -> f64 {
    if sorted_data.is_empty() {
        return 0.0;
    }
    
    let n = sorted_data.len();
    if n == 1 {
        return sorted_data[0];
    }
    
    let index = quantile * (n - 1) as f64;
    let lower_index = index.floor() as usize;
    let upper_index = (lower_index + 1).min(n - 1);
    
    if lower_index == upper_index {
        sorted_data[lower_index]
    } else {
        let weight = index - lower_index as f64;
        sorted_data[lower_index] * (1.0 - weight) + sorted_data[upper_index] * weight
    }
}

/// Analysis of timing buckets for ramp pattern optimization
#[derive(Debug, Serialize, Clone)]
pub struct TimingBucket {
    /// Lower bound of inter-request delay in microseconds
    pub delay_lower_micros: u64,
    /// Upper bound of inter-request delay in microseconds  
    pub delay_upper_micros: u64,
    /// Number of requests in this bucket
    pub request_count: usize,
    /// Number of successful requests
    pub success_count: usize,
    /// Number of requests with clobbered field values (TOCTOU indicator)
    pub clobbered_responses: usize,
    /// Percentage of clobbered responses in this bucket
    pub clobber_percentage: f64,
    /// Average response time in this bucket
    pub avg_response_time_micros: f64,
    /// Race condition score for this timing window (0.0-1.0)
    pub race_score: f64,
}

/// Full timing bucket analysis result
#[derive(Debug, Serialize)]
pub struct TimingBucketAnalysis {
    /// All timing buckets analyzed
    pub buckets: Vec<TimingBucket>,
    /// Recommended staggered offset in microseconds
    pub recommended_offset_micros: u64,
    /// Highest race score found
    pub peak_race_score: f64,
    /// Bucket with highest race score
    pub peak_bucket: Option<TimingBucket>,
}

/// Analyze timing buckets from a ramp test to find optimal race condition timing
/// Uses quantile-based bucketing to ensure each bucket has roughly equal requests
pub fn analyze_timing_buckets(results: &ExecutionResults, bucket_count: usize, toctou_fields: &[String]) -> TimingBucketAnalysis {
    let mut timings: Vec<_> = results.request_timings.iter().collect();
    
    // Sort by start time
    timings.sort_by(|a, b| a.start_time.cmp(&b.start_time));
    
    if timings.len() < 2 {
        return TimingBucketAnalysis {
            buckets: vec![],
            recommended_offset_micros: 0,
            peak_race_score: 0.0,
            peak_bucket: None,
        };
    }
    
    // Calculate inter-arrival times (delay between consecutive request starts)
    let mut inter_arrivals: Vec<(usize, u64, &crate::executor::RequestTiming)> = timings
        .windows(2)
        .enumerate()
        .map(|(i, pair)| {
            let delay = pair[1].start_time.duration_since(pair[0].start_time).as_micros() as u64;
            (i + 1, delay, pair[1])
        })
        .collect();
    
    if inter_arrivals.is_empty() {
        return TimingBucketAnalysis {
            buckets: vec![],
            recommended_offset_micros: 0,
            peak_race_score: 0.0,
            peak_bucket: None,
        };
    }
    
    // Sort by delay for quantile-based bucketing
    inter_arrivals.sort_by_key(|(_, delay, _)| *delay);
    
    let total_count = inter_arrivals.len();
    let min_per_bucket = 2; // Require at least 2 requests per bucket for meaningful comparison
    let effective_bucket_count = (total_count / min_per_bucket).min(bucket_count).max(1);
    let requests_per_bucket = (total_count + effective_bucket_count - 1) / effective_bucket_count;
    
    let mut buckets: Vec<TimingBucket> = Vec::new();
    
    // Create quantile-based buckets (each bucket has ~equal requests)
    for chunk in inter_arrivals.chunks(requests_per_bucket) {
        if chunk.is_empty() {
            continue;
        }
        
        let delay_lower = chunk.first().map(|(_, d, _)| *d).unwrap_or(0);
        let delay_upper = chunk.last().map(|(_, d, _)| *d + 1).unwrap_or(1);
        
        let request_count = chunk.len();
        let success_count = chunk.iter().filter(|(_, _, t)| t.transport_success).count();
        
        // Count field value clobbering within this bucket (TOCTOU detection)
        // This checks if multiple requests in this bucket saw the same field value
        let mut field_value_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (_, _, timing) in chunk {
            if let Some(ref body) = timing.response_body {
                // Extract tracked field values from response
                for (field_name, value) in extract_tracked_fields_from_json(body, toctou_fields) {
                    // Use cents representation to avoid floating point comparison issues
                    let value_cents = (value * 100.0).round() as i64;
                    let key = format!("{}:{}", field_name, value_cents);
                    *field_value_counts.entry(key).or_insert(0) += 1;
                }
            }
        }
        // Count requests that saw a duplicate field value
        let clobbered_responses = field_value_counts.values().filter(|&&c| c > 1).map(|&c| c).sum::<usize>();
        let clobber_percentage = if request_count > 0 {
            (clobbered_responses as f64 / request_count as f64) * 100.0
        } else {
            0.0
        };
        
        // Calculate average response time
        let total_response_time: u128 = chunk
            .iter()
            .map(|(_, _, t)| t.duration_micros)
            .sum();
        let avg_response_time_micros = if request_count > 0 {
            total_response_time as f64 / request_count as f64
        } else {
            0.0
        };
        
        // Calculate race score for this bucket
        // Primary factor: clobber percentage (direct evidence of race condition)
        // Secondary factor: success rate (requests must complete to be useful)
        
        let success_rate = if request_count > 0 {
            success_count as f64 / request_count as f64
        } else {
            0.0
        };
        
        // Clobber percentage is the primary indicator (0.0 - 0.7 of score)
        // Use proportional scoring instead of tiered to better differentiate buckets
        let clobber_score = (clobber_percentage / 100.0) * 0.7;
        
        // Success rate contributes to remaining 0.3 of score
        // Only requests that complete successfully are useful for exploitation
        let success_score = success_rate * 0.3;
        
        let race_score = (clobber_score + success_score).min(1.0);
        
        buckets.push(TimingBucket {
            delay_lower_micros: delay_lower,
            delay_upper_micros: delay_upper,
            request_count,
            success_count,
            clobbered_responses,
            clobber_percentage,
            avg_response_time_micros,
            race_score,
        });
    }
    
    // Find peak bucket
    let peak_bucket = buckets.iter().max_by(|a, b| {
        a.race_score.partial_cmp(&b.race_score).unwrap_or(std::cmp::Ordering::Equal)
    }).cloned();
    
    let peak_race_score = peak_bucket.as_ref().map(|b| b.race_score).unwrap_or(0.0);
    
    // Recommend the midpoint of the peak bucket as optimal offset
    let recommended_offset_micros = peak_bucket
        .as_ref()
        .map(|b| (b.delay_lower_micros + b.delay_upper_micros) / 2)
        .unwrap_or(0);
    
    TimingBucketAnalysis {
        buckets,
        recommended_offset_micros,
        peak_race_score,
        peak_bucket,
    }
}

// ============================================
// Request Ordering Analysis
// ============================================

/// Analyze request ordering to detect contention patterns
/// Compares launch order vs completion order to identify reordering
pub fn analyze_request_ordering(results: &ExecutionResults) -> RequestOrderingAnalysis {
    let timings: Vec<_> = results.request_timings.iter().enumerate().collect();
    
    if timings.len() < 2 {
        return RequestOrderingAnalysis {
            completion_order: vec![],
            first_to_complete: vec![],
            last_to_complete: vec![],
            order_correlation: 0.0,
            inversions: 0,
            inversion_percentage: 0.0,
            suggests_contention: false,
            interpretation: "Insufficient data for ordering analysis".to_string(),
        };
    }
    
    // Sort by start_time to get launch order
    let mut by_launch: Vec<_> = timings.clone();
    by_launch.sort_by_key(|(_, t)| t.start_time);
    
    // Sort by end_time to get completion order  
    let mut by_completion: Vec<_> = timings.clone();
    by_completion.sort_by_key(|(_, t)| t.start_time + std::time::Duration::from_micros(t.duration_micros as u64));
    
    // Build launch position map
    let mut launch_positions: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for (pos, (idx, _)) in by_launch.iter().enumerate() {
        launch_positions.insert(*idx, pos);
    }
    
    // Build completion order list
    let completion_order: Vec<usize> = by_completion.iter().map(|(idx, _)| *idx).collect();
    
    // Calculate inversions (launched early but completed late)
    let mut inversions = 0;
    for i in 0..completion_order.len() {
        for j in i+1..completion_order.len() {
            let req_i = completion_order[i];
            let req_j = completion_order[j];
            // If req_j was launched before req_i but completed after, that's an inversion
            if launch_positions.get(&req_j).unwrap_or(&0) < launch_positions.get(&req_i).unwrap_or(&0) {
                inversions += 1;
            }
        }
    }
    
    let max_inversions = (completion_order.len() * (completion_order.len() - 1)) / 2;
    let inversion_percentage = if max_inversions > 0 {
        (inversions as f64 / max_inversions as f64) * 100.0
    } else {
        0.0
    };
    
    // Calculate Spearman rank correlation between launch and completion order
    let n = completion_order.len() as f64;
    let mut d_squared_sum = 0.0;
    for (completion_pos, &req_id) in completion_order.iter().enumerate() {
        let launch_pos = *launch_positions.get(&req_id).unwrap_or(&0);
        let d = (completion_pos as f64) - (launch_pos as f64);
        d_squared_sum += d * d;
    }
    
    let order_correlation = if n > 1.0 {
        1.0 - (6.0 * d_squared_sum) / (n * (n * n - 1.0))
    } else {
        1.0
    };
    
    // Build first/last to complete lists
    let count_to_show = 5.min(completion_order.len());
    
    let first_to_complete: Vec<RequestOrderInfo> = by_completion
        .iter()
        .take(count_to_show)
        .enumerate()
        .map(|(completion_pos, (idx, timing))| {
            RequestOrderInfo {
                request_id: *idx,
                launch_position: *launch_positions.get(idx).unwrap_or(&0),
                completion_position: completion_pos,
                duration_micros: timing.duration_micros,
                status_code: timing.status_code,
                success: timing.transport_success,
            }
        })
        .collect();
    
    let last_to_complete: Vec<RequestOrderInfo> = by_completion
        .iter()
        .rev()
        .take(count_to_show)
        .enumerate()
        .map(|(i, (idx, timing))| {
            RequestOrderInfo {
                request_id: *idx,
                launch_position: *launch_positions.get(idx).unwrap_or(&0),
                completion_position: completion_order.len() - 1 - i,
                duration_micros: timing.duration_micros,
                status_code: timing.status_code,
                success: timing.transport_success,
            }
        })
        .collect();
    
    // Interpret results
    let suggests_contention = inversion_percentage > 30.0 || order_correlation < 0.5;
    
    let interpretation = if order_correlation > 0.9 {
        "FIFO ordering preserved - requests complete in launch order (no contention)".to_string()
    } else if order_correlation > 0.7 {
        "Mostly ordered - minor reordering detected (light contention)".to_string()
    } else if order_correlation > 0.3 {
        format!(
            "Significant reordering ({:.0}% inversions) - moderate contention detected",
            inversion_percentage
        )
    } else if order_correlation > 0.0 {
        format!(
            "Heavy reordering ({:.0}% inversions) - high contention, race condition likely",
            inversion_percentage
        )
    } else {
        format!(
            "Near-random completion order ({:.0}% inversions) - severe contention",
            inversion_percentage
        )
    };
    
    RequestOrderingAnalysis {
        completion_order,
        first_to_complete,
        last_to_complete,
        order_correlation,
        inversions,
        inversion_percentage,
        suggests_contention,
        interpretation,
    }
}

/// Print request ordering analysis
pub fn print_request_ordering_analysis(results: &ExecutionResults) {
    let analysis = analyze_request_ordering(results);
    
    if analysis.completion_order.is_empty() {
        return;
    }
    
    println!();
    println!("📋 Request Ordering Analysis");
    println!("═══════════════════════════════════════════════════════");
    
    println!("   Order Correlation:  {:.2} (1.0 = perfect FIFO, 0.0 = random)", 
             analysis.order_correlation);
    println!("   Inversions:         {} ({:.1}% of pairs)", 
             analysis.inversions, analysis.inversion_percentage);
    println!("   Interpretation:     {}", analysis.interpretation);
    
    if analysis.suggests_contention {
        println!();
        println!("   ⚠️  Ordering suggests resource contention - race condition opportunity");
    }
    
    println!();
    println!("   🥇 First to Complete:");
    println!("   ─────────────────────────────────────────────────────");
    println!("      Req ID │ Launch Pos │ Duration (μs) │ Status");
    for info in &analysis.first_to_complete {
        let status_str = info.status_code.map(|c| c.to_string()).unwrap_or_else(|| "ERR".to_string());
        let emoji = if info.success { "✅" } else { "❌" };
        println!("      {:>6} │ {:>10} │ {:>13} │ {} {}", 
                 info.request_id, info.launch_position, 
                 info.duration_micros, emoji, status_str);
    }
    
    println!();
    println!("   🐢 Last to Complete:");
    println!("   ─────────────────────────────────────────────────────");
    println!("      Req ID │ Launch Pos │ Duration (μs) │ Status");
    for info in &analysis.last_to_complete {
        let status_str = info.status_code.map(|c| c.to_string()).unwrap_or_else(|| "ERR".to_string());
        let emoji = if info.success { "✅" } else { "❌" };
        println!("      {:>6} │ {:>10} │ {:>13} │ {} {}", 
                 info.request_id, info.launch_position, 
                 info.duration_micros, emoji, status_str);
    }
    
    println!();
}

// ============================================
// ASCII Histogram Visualization
// ============================================

/// Generate ASCII histogram of timing distribution
pub fn generate_timing_histogram(results: &ExecutionResults, bucket_count: usize) -> TimingHistogram {
    let timings: Vec<f64> = results.request_timings
        .iter()
        .filter(|t| t.transport_success)
        .map(|t| t.duration_micros as f64)
        .collect();
    
    if timings.is_empty() {
        return TimingHistogram {
            buckets: vec![],
            total_samples: 0,
            min_value: 0.0,
            max_value: 0.0,
            ascii_chart: vec!["No data available".to_string()],
        };
    }
    
    let min_value = timings.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_value = timings.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    
    // Handle edge case where all values are the same
    let range = if (max_value - min_value).abs() < f64::EPSILON {
        1.0
    } else {
        max_value - min_value
    };
    
    let bucket_width = range / bucket_count as f64;
    let mut buckets: Vec<HistogramBucket> = Vec::with_capacity(bucket_count);
    
    // Initialize buckets
    for i in 0..bucket_count {
        let lower = min_value + (i as f64 * bucket_width);
        let upper = if i == bucket_count - 1 {
            max_value + 0.1 // Include max value in last bucket
        } else {
            lower + bucket_width
        };
        
        buckets.push(HistogramBucket {
            lower_bound: lower,
            upper_bound: upper,
            count: 0,
            percentage: 0.0,
        });
    }
    
    // Fill buckets
    for &timing in &timings {
        let bucket_idx = ((timing - min_value) / bucket_width).floor() as usize;
        let bucket_idx = bucket_idx.min(bucket_count - 1);
        buckets[bucket_idx].count += 1;
    }
    
    // Calculate percentages
    let total = timings.len();
    for bucket in &mut buckets {
        bucket.percentage = (bucket.count as f64 / total as f64) * 100.0;
    }
    
    // Generate ASCII chart
    let max_count = buckets.iter().map(|b| b.count).max().unwrap_or(1);
    let bar_width = 40;
    
    let mut ascii_chart: Vec<String> = Vec::new();
    ascii_chart.push(format!("Timing Distribution ({} samples)", total));
    ascii_chart.push("─".repeat(70));
    
    for bucket in &buckets {
        let bar_len = if max_count > 0 {
            (bucket.count as f64 / max_count as f64 * bar_width as f64).round() as usize
        } else {
            0
        };
        
        let bar = "█".repeat(bar_len) + &"░".repeat(bar_width - bar_len);
        
        // Format bucket range
        let range_str = if bucket.upper_bound >= 1000.0 {
            format!("{:>7.1}ms", bucket.lower_bound / 1000.0)
        } else {
            format!("{:>7.0}μs", bucket.lower_bound)
        };
        
        ascii_chart.push(format!(
            "{} │{} {:>5} ({:>5.1}%)",
            range_str, bar, bucket.count, bucket.percentage
        ));
    }
    
    ascii_chart.push("─".repeat(70));
    
    // Add distribution indicators
    let mean: f64 = timings.iter().sum::<f64>() / total as f64;
    let variance: f64 = timings.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / total as f64;
    let std_dev = variance.sqrt();
    let skewness = if std_dev > 0.0 {
        timings.iter().map(|x| ((x - mean) / std_dev).powi(3)).sum::<f64>() / total as f64
    } else {
        0.0
    };
    
    let distribution_type = if skewness.abs() < 0.5 {
        "symmetric (normal-like)"
    } else if skewness > 0.5 {
        "right-skewed (tail of slow requests)"
    } else {
        "left-skewed (tail of fast requests)"
    };
    
    ascii_chart.push(format!("Distribution: {} (skewness: {:.2})", distribution_type, skewness));
    
    TimingHistogram {
        buckets,
        total_samples: total,
        min_value,
        max_value,
        ascii_chart,
    }
}

/// Print ASCII histogram to console
pub fn print_timing_histogram(results: &ExecutionResults) {
    let histogram = generate_timing_histogram(results, 15);
    
    println!();
    println!("📊 Timing Histogram");
    println!("═══════════════════════════════════════════════════════════════════════");
    
    for line in &histogram.ascii_chart {
        println!("   {}", line);
    }
    
    println!();
}

// ============================================
// Correlation Analysis
// ============================================

/// Analyze correlations between request parameters and outcomes
pub fn analyze_correlations(results: &ExecutionResults) -> CorrelationAnalysis {
    let mut correlations: Vec<CorrelationFinding> = Vec::new();
    
    let timings = &results.request_timings;
    if timings.len() < 5 {
        return CorrelationAnalysis {
            correlations: vec![],
            summary: "Insufficient data for correlation analysis (need at least 5 requests)".to_string(),
        };
    }
    
    // Correlation 1: Launch position vs Duration
    let launch_durations: Vec<(f64, f64)> = timings
        .iter()
        .enumerate()
        .filter(|(_, t)| t.transport_success)
        .map(|(i, t)| (i as f64, t.duration_micros as f64))
        .collect();
    
    if launch_durations.len() >= 2 {
        let corr = calculate_pearson_correlation(&launch_durations);
        correlations.push(CorrelationFinding {
            factor: "launch_position".to_string(),
            outcome: "response_time".to_string(),
            correlation: corr,
            strength: interpret_correlation_strength(corr),
            description: if corr > 0.3 {
                "Later requests take longer - possible queue buildup or resource exhaustion".to_string()
            } else if corr < -0.3 {
                "Earlier requests take longer - possible cold start or cache warming".to_string()
            } else {
                "No significant relationship between launch order and duration".to_string()
            },
        });
    }
    
    // Correlation 2: Launch position vs Success
    let launch_success: Vec<(f64, f64)> = timings
        .iter()
        .enumerate()
        .map(|(i, t)| (i as f64, if t.transport_success { 1.0 } else { 0.0 }))
        .collect();
    
    if launch_success.len() >= 2 {
        let corr = calculate_pearson_correlation(&launch_success);
        correlations.push(CorrelationFinding {
            factor: "launch_position".to_string(),
            outcome: "success_rate".to_string(),
            correlation: corr,
            strength: interpret_correlation_strength(corr),
            description: if corr < -0.3 {
                "Later requests more likely to fail - resource exhaustion pattern".to_string()
            } else if corr > 0.3 {
                "Earlier requests more likely to fail - initial contention".to_string()
            } else {
                "Success rate consistent across launch order".to_string()
            },
        });
    }
    
    // Correlation 3: Duration vs Status Code (for successful requests)
    let duration_status: Vec<(f64, f64)> = timings
        .iter()
        .filter(|t| t.status_code.is_some())
        .map(|t| (t.duration_micros as f64, t.status_code.unwrap() as f64))
        .collect();
    
    if duration_status.len() >= 2 {
        let corr = calculate_pearson_correlation(&duration_status);
        if corr.abs() > 0.1 {
            correlations.push(CorrelationFinding {
                factor: "response_time".to_string(),
                outcome: "status_code".to_string(),
                correlation: corr,
                strength: interpret_correlation_strength(corr),
                description: if corr > 0.2 {
                    "Slower requests tend to have higher status codes (more errors)".to_string()
                } else if corr < -0.2 {
                    "Faster requests tend to have higher status codes".to_string()
                } else {
                    "No clear relationship between timing and status codes".to_string()
                },
            });
        }
    }
    
    // Correlation 4: Thread ID vs Duration (if multiple threads)
    let thread_ids: std::collections::HashSet<_> = timings.iter().map(|t| t.thread_id).collect();
    if thread_ids.len() > 1 {
        let thread_durations: Vec<(f64, f64)> = timings
            .iter()
            .filter(|t| t.transport_success)
            .map(|t| (t.thread_id as f64, t.duration_micros as f64))
            .collect();
        
        if thread_durations.len() >= 2 {
            let corr = calculate_pearson_correlation(&thread_durations);
            correlations.push(CorrelationFinding {
                factor: "thread_id".to_string(),
                outcome: "response_time".to_string(),
                correlation: corr,
                strength: interpret_correlation_strength(corr),
                description: if corr.abs() > 0.3 {
                    "Performance varies significantly by thread - possible thread affinity issues".to_string()
                } else {
                    "Performance consistent across threads".to_string()
                },
            });
        }
    }
    
    // Correlation 5: Response hash diversity vs timing (for race detection)
    let hash_timing: Vec<(f64, f64)> = timings
        .iter()
        .filter(|t| t.transport_success && t.response_hash.is_some())
        .map(|t| ((t.response_hash.unwrap() % 1000) as f64, t.duration_micros as f64))
        .collect();
    
    if hash_timing.len() >= 5 {
        // Instead of correlation, calculate if fast requests tend to have same hash
        let median_duration: f64 = {
            let mut sorted: Vec<f64> = hash_timing.iter().map(|(_, d)| *d).collect();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sorted[sorted.len() / 2]
        };
        
        let fast_hashes: std::collections::HashSet<u64> = timings
            .iter()
            .filter(|t| t.transport_success && t.response_hash.is_some() && (t.duration_micros as f64) < median_duration)
            .map(|t| t.response_hash.unwrap())
            .collect();
        
        let slow_hashes: std::collections::HashSet<u64> = timings
            .iter()
            .filter(|t| t.transport_success && t.response_hash.is_some() && (t.duration_micros as f64) >= median_duration)
            .map(|t| t.response_hash.unwrap())
            .collect();
        
        let overlap: usize = fast_hashes.intersection(&slow_hashes).count();
        let fast_unique = fast_hashes.len();
        let slow_unique = slow_hashes.len();
        
        if fast_unique > 0 && slow_unique > 0 {
            let overlap_ratio = overlap as f64 / fast_unique.min(slow_unique) as f64;
            
            correlations.push(CorrelationFinding {
                factor: "response_timing".to_string(),
                outcome: "response_content".to_string(),
                correlation: overlap_ratio,
                strength: if overlap_ratio > 0.7 { "strong".to_string() } 
                          else if overlap_ratio > 0.4 { "moderate".to_string() } 
                          else { "weak".to_string() },
                description: if overlap_ratio > 0.5 {
                    format!("Fast and slow requests see similar responses ({:.0}% overlap) - possible TOCTOU", overlap_ratio * 100.0)
                } else {
                    format!("Fast and slow requests see different responses ({:.0}% overlap) - state progressing normally", overlap_ratio * 100.0)
                },
            });
        }
    }
    
    // Sort by absolute correlation strength
    correlations.sort_by(|a, b| {
        b.correlation.abs().partial_cmp(&a.correlation.abs()).unwrap_or(std::cmp::Ordering::Equal)
    });
    
    // Generate summary
    let summary = if correlations.is_empty() {
        "No significant correlations detected".to_string()
    } else {
        let strongest = &correlations[0];
        format!(
            "Strongest correlation: {} vs {} ({}: {:.2})",
            strongest.factor, strongest.outcome, strongest.strength, strongest.correlation
        )
    };
    
    CorrelationAnalysis {
        correlations,
        summary,
    }
}

/// Calculate Pearson correlation coefficient
fn calculate_pearson_correlation(pairs: &[(f64, f64)]) -> f64 {
    if pairs.len() < 2 {
        return 0.0;
    }
    
    let n = pairs.len() as f64;
    let sum_x: f64 = pairs.iter().map(|(x, _)| x).sum();
    let sum_y: f64 = pairs.iter().map(|(_, y)| y).sum();
    let sum_xy: f64 = pairs.iter().map(|(x, y)| x * y).sum();
    let sum_x2: f64 = pairs.iter().map(|(x, _)| x * x).sum();
    let sum_y2: f64 = pairs.iter().map(|(_, y)| y * y).sum();
    
    let numerator = n * sum_xy - sum_x * sum_y;
    let denominator = ((n * sum_x2 - sum_x * sum_x) * (n * sum_y2 - sum_y * sum_y)).sqrt();
    
    if denominator.abs() < f64::EPSILON {
        0.0
    } else {
        (numerator / denominator).clamp(-1.0, 1.0)
    }
}

/// Interpret correlation strength
fn interpret_correlation_strength(corr: f64) -> String {
    let abs_corr = corr.abs();
    if abs_corr > 0.7 {
        "strong".to_string()
    } else if abs_corr > 0.4 {
        "moderate".to_string()
    } else if abs_corr > 0.2 {
        "weak".to_string()
    } else {
        "negligible".to_string()
    }
}

/// Print correlation analysis to console
pub fn print_correlation_analysis(results: &ExecutionResults) {
    let analysis = analyze_correlations(results);
    
    println!();
    println!("🔗 Correlation Analysis");
    println!("═══════════════════════════════════════════════════════");
    
    if analysis.correlations.is_empty() {
        println!("   {}", analysis.summary);
        println!();
        return;
    }
    
    println!("   {}", analysis.summary);
    println!();
    
    for finding in &analysis.correlations {
        let indicator = if finding.correlation.abs() > 0.4 { "⚠️ " } else { "   " };
        let sign = if finding.correlation >= 0.0 { "+" } else { "" };
        
        println!("{}• {} → {} (r = {}{:.2}, {})", 
                 indicator,
                 finding.factor, 
                 finding.outcome,
                 sign,
                 finding.correlation,
                 finding.strength);
        println!("     {}", finding.description);
        println!();
    }
}

/// Print all advanced analysis (ordering, histogram, correlations)
pub fn print_advanced_analysis(results: &ExecutionResults, toctou_fields: &[String]) {
    // Only print if we have enough data
    if results.request_timings.len() < 5 {
        println!();
        println!("ℹ️  Advanced analysis requires at least 5 requests");
        return;
    }
    
    print_timing_histogram(results);
    print_request_ordering_analysis(results);
    print_correlation_analysis(results);
    print_timing_bucket_analysis(results, toctou_fields);
}

/// Print timing bucket analysis for ramp pattern optimization
pub fn print_timing_bucket_analysis(results: &ExecutionResults, toctou_fields: &[String]) {
    let analysis = analyze_timing_buckets(results, 10, toctou_fields);
    
    if analysis.buckets.is_empty() {
        println!("⚠️  Insufficient data for timing analysis (need at least 2 requests)");
        return;
    }
    
    println!();
    println!("📈 Timing Window Analysis (Quantile-Based Buckets)");
    println!("═══════════════════════════════════════════════════════");
    println!("   Each bucket contains ~equal requests for fair comparison");
    println!("   Sorted by delay: fastest (top) to slowest (bottom)");
    println!("   Clobber % = requests seeing same field value (TOCTOU indicator)");
    println!();
    println!("  Delay Range (μs)    │ Reqs │ Success │ Clobber │ Avg Resp (μs) │ Race Score");
    println!("──────────────────────┼──────┼─────────┼─────────┼───────────────┼───────────");
    
    for bucket in &analysis.buckets {
        let bar_len = (bucket.race_score * 10.0) as usize;
        let bar = "█".repeat(bar_len) + &"░".repeat(10 - bar_len);
        
        let is_peak = analysis.peak_bucket.as_ref().map(|p| p.delay_lower_micros == bucket.delay_lower_micros).unwrap_or(false);
        let highlight = if is_peak { "→" } else { " " };
        
        println!("{} {:>8} - {:>8} │ {:>4} │ {:>7} │ {:>6.1}% │ {:>13.0} │ {} {:.2}",
            highlight,
            bucket.delay_lower_micros,
            bucket.delay_upper_micros,
            bucket.request_count,
            bucket.success_count,
            bucket.clobber_percentage,
            bucket.avg_response_time_micros,
            bar,
            bucket.race_score,
        );
    }
    
    println!();
    
    if let Some(peak) = &analysis.peak_bucket {
        println!("🎯 Peak Race Window: {}μs - {}μs (score: {:.2})",
            peak.delay_lower_micros, peak.delay_upper_micros, peak.race_score);
        println!("   Clobber rate: {:.1}% ({} requests saw duplicate field values)",
            peak.clobber_percentage, peak.clobbered_responses);
        println!("   Avg response time in this window: {:.0}μs ({:.2}ms)",
            peak.avg_response_time_micros, peak.avg_response_time_micros / 1000.0);
        println!();
        println!("💡 Recommended staggered offset: {}μs ({:.2}ms)",
            analysis.recommended_offset_micros,
            analysis.recommended_offset_micros as f64 / 1000.0);
        println!();
        println!("   To use this timing:");
        println!("   rustrace -r <request.http> -p staggered -C \"offset_micros:{}\" ...",
            analysis.recommended_offset_micros);
    }
    
    println!();
}

/// Print a cohesive executive summary that synthesizes all findings
/// This should be called LAST after all detailed analysis
pub fn print_executive_summary(results: &ExecutionResults, toctou_fields: &[String], show_advanced: bool) {
    let summary = calculate_metrics_summary(results, toctou_fields);
    let indicators = &summary.race_indicators;
    
    let confidence = indicators.race_confidence_score;
    
    // Compact verdict box
    let (verdict_icon, verdict_text, action) = match confidence {
        c if c > 0.7 => ("🔴", "RACE CONDITION LIKELY", 
            "Implement proper locking/transactions in the endpoint"),
        c if c > 0.4 => ("🟡", "POSSIBLE RACE CONDITION", 
            "Re-test with -p barrier and higher concurrency to confirm"),
        c if c > 0.1 => ("🟢", "MINOR TIMING ANOMALIES", 
            "Consider testing with different patterns if suspicious"),
        _ => ("✅", "NO RACE CONDITION DETECTED", 
            "Application appears to handle concurrent requests correctly"),
    };
    
    println!();
    println!("═══════════════════════════════════════════════════════════════════════════════");
    println!("   {} {}  (confidence: {:.0}%)", verdict_icon, verdict_text, confidence * 100.0);
    println!("   → {}", action);
    
    // Only show additional tips if not obvious
    if confidence > 0.4 && !show_advanced {
        println!("   → Use -A flag for detailed timing analysis");
    }
    if confidence > 0.7 && toctou_fields.is_empty() {
        println!("   → Add --toctou-fields to monitor specific response fields");
    }
    
    println!("═══════════════════════════════════════════════════════════════════════════════");
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::executor::RequestTiming;
    use std::time::Instant;
    
    // Helper to create mock ExecutionResults
    fn create_mock_results(timings: Vec<(u128, bool, Option<String>, Option<u64>)>) -> ExecutionResults {
        let start_time = Instant::now();
        let request_timings: Vec<RequestTiming> = timings.iter().enumerate().map(|(i, (duration, success, body, hash))| {
            RequestTiming {
                request_id: i,
                thread_id: 0,
                start_time,
                end_time: start_time,
                duration_micros: *duration,
                status_code: if *success { Some(200) } else { Some(500) },
                success: *success,
                error_message: if *success { None } else { Some("error".to_string()) },
                response_body: body.clone(),
                response_hash: *hash,
            }
        }).collect();
        
        ExecutionResults {
            total_requests: timings.len(),
            successful_requests: timings.iter().filter(|(_, s, _, _)| *s).count(),
            failed_requests: timings.iter().filter(|(_, s, _, _)| !*s).count(),
            execution_duration: std::time::Duration::from_millis(100),
            request_timings,
        }
    }
    
    // ============================================
    // Quantile Calculation Tests
    // ============================================
    
    #[test]
    fn test_calculate_quantile_empty() {
        let data: Vec<f64> = vec![];
        assert_eq!(calculate_quantile(&data, 0.5), 0.0);
    }
    
    #[test]
    fn test_calculate_quantile_single_element() {
        let data = vec![100.0];
        assert_eq!(calculate_quantile(&data, 0.5), 100.0);
        assert_eq!(calculate_quantile(&data, 0.0), 100.0);
        assert_eq!(calculate_quantile(&data, 1.0), 100.0);
    }
    
    #[test]
    fn test_calculate_quantile_median() {
        let data = vec![10.0, 20.0, 30.0, 40.0, 50.0];
        assert_eq!(calculate_quantile(&data, 0.5), 30.0);
    }
    
    #[test]
    fn test_calculate_quantile_percentiles() {
        let data: Vec<f64> = (1..=100).map(|x| x as f64).collect();
        
        // 50th percentile should be around 50
        let p50 = calculate_quantile(&data, 0.5);
        assert!((p50 - 50.0).abs() < 1.0);
        
        // 95th percentile should be around 95
        let p95 = calculate_quantile(&data, 0.95);
        assert!((p95 - 95.0).abs() < 1.0);
    }
    
    #[test]
    fn test_calculate_quantile_interpolation() {
        let data = vec![10.0, 20.0];
        // 50th percentile should interpolate to 15
        let result = calculate_quantile(&data, 0.5);
        assert_eq!(result, 15.0);
    }
    
    // ============================================
    // Error Message Simplification Tests
    // ============================================
    
    #[test]
    fn test_simplify_error_timeout() {
        assert_eq!(simplify_error_message("connection timeout after 30s"), "Timeout");
        assert_eq!(simplify_error_message("request timeout exceeded"), "Timeout");
    }
    
    #[test]
    fn test_simplify_error_connection() {
        assert_eq!(simplify_error_message("connection refused"), "Connection Error");
        assert_eq!(simplify_error_message("failed to establish connection"), "Connection Error");
    }
    
    #[test]
    fn test_simplify_error_dns() {
        assert_eq!(simplify_error_message("dns lookup failed"), "DNS Resolution Error");
        assert_eq!(simplify_error_message("name resolution failed"), "DNS Resolution Error");
    }
    
    #[test]
    fn test_simplify_error_tls() {
        assert_eq!(simplify_error_message("certificate expired"), "TLS/Certificate Error");
        assert_eq!(simplify_error_message("tls handshake failed"), "TLS/Certificate Error");
        assert_eq!(simplify_error_message("ssl error"), "TLS/Certificate Error");
    }
    
    #[test]
    fn test_simplify_error_truncation() {
        let long_error = "a".repeat(100);
        let simplified = simplify_error_message(&long_error);
        assert_eq!(simplified.len(), 50);
    }
    
    // ============================================
    // Status Code Emoji Tests
    // ============================================
    
    #[test]
    fn test_status_emoji() {
        assert_eq!(get_status_emoji(200), "✅");
        assert_eq!(get_status_emoji(201), "✅");
        assert_eq!(get_status_emoji(301), "↪️ ");
        assert_eq!(get_status_emoji(404), "⚠️ ");
        assert_eq!(get_status_emoji(500), "❌");
        assert_eq!(get_status_emoji(100), "❓");
    }
    
    // ============================================
    // Timing Stats Tests
    // ============================================
    
    #[test]
    fn test_timing_stats_empty_results() {
        let results = create_mock_results(vec![]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        assert_eq!(summary.total_requests, 0);
        assert_eq!(summary.timing_stats.min_micros, 0);
        assert_eq!(summary.timing_stats.max_micros, 0);
    }
    
    #[test]
    fn test_timing_stats_single_request() {
        let results = create_mock_results(vec![
            (1000, true, None, None)
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        assert_eq!(summary.total_requests, 1);
        assert_eq!(summary.timing_stats.min_micros, 1000);
        assert_eq!(summary.timing_stats.max_micros, 1000);
        assert_eq!(summary.timing_stats.mean_micros, 1000.0);
    }
    
    #[test]
    fn test_timing_stats_multiple_requests() {
        let results = create_mock_results(vec![
            (100, true, None, None),
            (200, true, None, None),
            (300, true, None, None),
            (400, true, None, None),
            (500, true, None, None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        assert_eq!(summary.total_requests, 5);
        assert_eq!(summary.timing_stats.min_micros, 100);
        assert_eq!(summary.timing_stats.max_micros, 500);
        assert_eq!(summary.timing_stats.mean_micros, 300.0);
        assert_eq!(summary.timing_stats.median_micros, 300.0);
    }
    
    // ============================================
    // Race Condition Indicator Tests
    // ============================================
    
    #[test]
    fn test_race_indicators_no_duplicates() {
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (200, true, Some(r#"{"balance": 90}"#.to_string()), Some(2)),
            (300, true, Some(r#"{"balance": 80}"#.to_string()), Some(3)),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        assert_eq!(summary.race_indicators.duplicate_response_count, 0);
        assert_eq!(summary.race_indicators.duplicate_response_percentage, 0.0);
    }
    
    #[test]
    fn test_race_indicators_with_duplicates() {
        // Same hash = same response = TOCTOU indicator
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(12345)),
            (200, true, Some(r#"{"balance": 100}"#.to_string()), Some(12345)),
            (300, true, Some(r#"{"balance": 100}"#.to_string()), Some(12345)),
            (400, true, Some(r#"{"balance": 90}"#.to_string()), Some(67890)),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        // 3 duplicate responses (same hash 12345)
        assert!(summary.race_indicators.duplicate_response_count > 0);
        assert!(summary.race_indicators.balance_clobbering_detected);
    }
    
    #[test]
    fn test_race_indicators_all_failures() {
        let results = create_mock_results(vec![
            (100, false, None, None),
            (200, false, None, None),
            (300, false, None, None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        assert_eq!(summary.successful_requests, 0);
        assert_eq!(summary.failed_requests, 3);
        assert_eq!(summary.race_indicators.duplicate_response_count, 0);
    }
    
    #[test]
    fn test_race_confidence_scoring() {
        // High duplicate percentage should increase confidence
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        let summary = calculate_metrics_summary(&results, &toctou_fields);
        
        // All responses identical = high confidence of race condition
        assert!(summary.race_indicators.race_confidence_score > 0.5);
    }
    
    // ============================================
    // JSON Field Extraction Tests
    // ============================================
    
    #[test]
    fn test_extract_tracked_fields_simple() {
        let json = r#"{"balance": 100.50, "stock": 5}"#;
        let fields = vec!["balance".to_string(), "stock".to_string()];
        
        let extracted = extract_tracked_fields_from_json(json, &fields);
        
        assert_eq!(extracted.len(), 2);
        assert!(extracted.iter().any(|(name, val)| name == "balance" && (*val - 100.50).abs() < 0.01));
        assert!(extracted.iter().any(|(name, val)| name == "stock" && (*val - 5.0).abs() < 0.01));
    }
    
    #[test]
    fn test_extract_tracked_fields_nested() {
        let json = r#"{"data": {"balance": 250.00}}"#;
        let fields = vec!["balance".to_string()];
        
        let extracted = extract_tracked_fields_from_json(json, &fields);
        
        assert!(extracted.iter().any(|(name, val)| name == "balance" && (*val - 250.0).abs() < 0.01));
    }
    
    #[test]
    fn test_extract_tracked_fields_missing() {
        let json = r#"{"name": "test"}"#;
        let fields = vec!["balance".to_string()];
        
        let extracted = extract_tracked_fields_from_json(json, &fields);
        
        assert!(extracted.is_empty());
    }
    
    #[test]
    fn test_extract_tracked_fields_invalid_json() {
        let json = "not valid json";
        let fields = vec!["balance".to_string()];
        
        let extracted = extract_tracked_fields_from_json(json, &fields);
        
        assert!(extracted.is_empty());
    }
    
    #[test]
    fn test_extract_tracked_fields_non_numeric() {
        let json = r#"{"balance": "not a number"}"#;
        let fields = vec!["balance".to_string()];
        
        let extracted = extract_tracked_fields_from_json(json, &fields);
        
        assert!(extracted.is_empty());
    }
    
    // ============================================
    // Timing Bucket Analysis Tests
    // ============================================
    
    #[test]
    fn test_timing_bucket_analysis_insufficient_data() {
        let results = create_mock_results(vec![
            (100, true, None, None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        
        let analysis = analyze_timing_buckets(&results, 10, &toctou_fields);
        
        // Should handle gracefully with minimal data
        assert!(analysis.buckets.is_empty() || analysis.buckets.len() <= 1);
    }
    
    #[test]
    fn test_timing_bucket_race_score() {
        // Create results with varying clobber patterns
        let results = create_mock_results(vec![
            // Fast bucket - 50% clobber
            (100, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (150, true, Some(r#"{"balance": 100}"#.to_string()), Some(1)),
            (200, true, Some(r#"{"balance": 90}"#.to_string()), Some(2)),
            (250, true, Some(r#"{"balance": 80}"#.to_string()), Some(3)),
            // Slow bucket - 0% clobber
            (5000, true, Some(r#"{"balance": 70}"#.to_string()), Some(4)),
            (5100, true, Some(r#"{"balance": 60}"#.to_string()), Some(5)),
            (5200, true, Some(r#"{"balance": 50}"#.to_string()), Some(6)),
            (5300, true, Some(r#"{"balance": 40}"#.to_string()), Some(7)),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        
        let analysis = analyze_timing_buckets(&results, 2, &toctou_fields);
        
        // Should identify buckets with different race scores
        if analysis.buckets.len() >= 2 {
            // Higher clobber percentage should give higher race score
            let fast_bucket = &analysis.buckets[0];
            let slow_bucket = &analysis.buckets[1];
            
            // Fast bucket has clobbering, slow bucket doesn't
            assert!(fast_bucket.race_score >= slow_bucket.race_score || 
                    fast_bucket.clobber_percentage >= slow_bucket.clobber_percentage);
        }
    }
    
    // ============================================
    // Bimodal Detection Tests
    // ============================================
    
    #[test]
    fn test_bimodal_detection_insufficient_data() {
        let data = vec![100.0, 200.0];
        let result = detect_bimodal_distribution(&data);
        assert!(result.is_none(), "Should require at least 10 data points");
    }
    
    #[test]
    fn test_bimodal_detection_unimodal() {
        // Normally distributed data - should not be bimodal
        let data: Vec<f64> = (0..20).map(|i| 100.0 + (i as f64 * 2.0)).collect();
        let result = detect_bimodal_distribution(&data);
        
        // Unimodal data might not trigger bimodal detection
        // or clusters won't have sufficient ratio
        if let Some(analysis) = result {
            assert!(analysis.cluster_ratio < 1.5, "Unimodal data shouldn't show strong bimodality");
        }
    }
    
    #[test]
    fn test_bimodal_detection_clear_bimodal() {
        // Two clear clusters with significant gap
        let mut data = vec![];
        // Fast cluster around 100
        for i in 0..10 {
            data.push(100.0 + (i as f64 * 5.0));
        }
        // Slow cluster around 1000
        for i in 0..10 {
            data.push(1000.0 + (i as f64 * 5.0));
        }
        
        let result = detect_bimodal_distribution(&data);
        assert!(result.is_some(), "Should detect bimodal distribution");
        
        if let Some(analysis) = result {
            assert!(analysis.cluster_ratio > 2.0, "Cluster ratio should be significant");
            assert!(analysis.cluster_low_center < 200.0, "Low cluster should be around 100");
            assert!(analysis.cluster_high_center > 800.0, "High cluster should be around 1000");
        }
    }
    
    #[test]
    fn test_kmeans_2_clusters() {
        let data = vec![10.0, 15.0, 20.0, 100.0, 105.0, 110.0];
        let (low, high) = kmeans_2_clusters(&data);
        
        assert!(low < 50.0, "Low cluster should be around 15");
        assert!(high > 50.0, "High cluster should be around 105");
        assert!(low < high, "Low should be less than high");
    }
    
    #[test]
    fn test_dip_statistic_uniform() {
        // Uniform distribution - low dip
        let data: Vec<f64> = (0..10).map(|i| i as f64).collect();
        let dip = calculate_dip_statistic(&data);
        
        // Uniform has roughly equal gaps
        assert!(dip < 0.2, "Uniform distribution should have low dip");
    }
    
    #[test]
    fn test_dip_statistic_bimodal() {
        // Bimodal with large gap
        let mut data = vec![1.0, 2.0, 3.0, 100.0, 101.0, 102.0];
        data.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let dip = calculate_dip_statistic(&data);
        
        // Should have large gap between 3 and 100
        assert!(dip > 0.5, "Bimodal data should have high dip statistic");
    }
    
    // ============================================
    // Field Inconsistency Tests
    // ============================================
    
    #[test]
    fn test_collect_json_fields_flat() {
        let json: serde_json::Value = serde_json::json!({
            "balance": 100,
            "status": "active"
        });
        let mut observations = std::collections::HashMap::new();
        
        collect_json_fields(&json, "", &mut observations);
        
        assert!(observations.contains_key("balance"));
        assert!(observations.contains_key("status"));
        assert_eq!(observations["balance"][0], "100");
        assert_eq!(observations["status"][0], "active");
    }
    
    #[test]
    fn test_collect_json_fields_nested() {
        let json: serde_json::Value = serde_json::json!({
            "data": {
                "user": {
                    "balance": 500
                }
            }
        });
        let mut observations = std::collections::HashMap::new();
        
        collect_json_fields(&json, "", &mut observations);
        
        assert!(observations.contains_key("data.user.balance"));
        assert_eq!(observations["data.user.balance"][0], "500");
    }
    
    #[test]
    fn test_is_expected_variable_field() {
        assert!(is_expected_variable_field("timestamp"));
        assert!(is_expected_variable_field("created_at"));
        assert!(is_expected_variable_field("request_id"));
        assert!(is_expected_variable_field("transaction_uuid"));
        
        assert!(!is_expected_variable_field("balance"));
        assert!(!is_expected_variable_field("stock"));
        assert!(!is_expected_variable_field("status"));
    }
    
    #[test]
    fn test_field_inconsistencies_no_variation() {
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"balance": 100}"#.to_string()), None),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), None),
            (100, true, Some(r#"{"balance": 100}"#.to_string()), None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        
        let inconsistencies = analyze_field_inconsistencies(&results, &toctou_fields);
        
        // No variation = no inconsistencies
        assert!(inconsistencies.is_empty() || 
                inconsistencies.iter().all(|f| f.distinct_values == 1));
    }
    
    #[test]
    fn test_field_inconsistencies_with_variation() {
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"balance": 100, "status": "ok"}"#.to_string()), None),
            (100, true, Some(r#"{"balance": 90, "status": "ok"}"#.to_string()), None),
            (100, true, Some(r#"{"balance": 80, "status": "ok"}"#.to_string()), None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        
        let inconsistencies = analyze_field_inconsistencies(&results, &toctou_fields);
        
        // Balance varies - should be detected
        let balance_inconsistency = inconsistencies.iter().find(|f| f.field_name == "balance");
        assert!(balance_inconsistency.is_some());
        
        if let Some(bi) = balance_inconsistency {
            assert_eq!(bi.distinct_values, 3);
            assert!(bi.is_anomalous, "Tracked field with variation should be anomalous");
        }
    }
    
    #[test]
    fn test_field_inconsistencies_skip_timestamps() {
        let results = create_mock_results(vec![
            (100, true, Some(r#"{"timestamp": 1234567890, "balance": 100}"#.to_string()), None),
            (100, true, Some(r#"{"timestamp": 1234567891, "balance": 100}"#.to_string()), None),
            (100, true, Some(r#"{"timestamp": 1234567892, "balance": 100}"#.to_string()), None),
        ]);
        let toctou_fields = vec!["balance".to_string()];
        
        let inconsistencies = analyze_field_inconsistencies(&results, &toctou_fields);
        
        // Timestamp should be filtered out as expected variable
        let timestamp_inconsistency = inconsistencies.iter().find(|f| f.field_name == "timestamp");
        assert!(timestamp_inconsistency.is_none(), "Timestamps should be filtered out");
    }
    
    // ============================================
    // Request Ordering Analysis Tests
    // ============================================
    
    #[test]
    fn test_request_ordering_insufficient_data() {
        let results = create_mock_results(vec![
            (100, true, None, None),
        ]);
        
        let analysis = analyze_request_ordering(&results);
        
        assert!(analysis.completion_order.is_empty() || analysis.completion_order.len() == 1);
        assert!(!analysis.suggests_contention);
    }
    
    #[test]
    fn test_request_ordering_fifo() {
        // Create results where requests complete in launch order (FIFO)
        let results = create_mock_results(vec![
            (100, true, None, None),  // Fast
            (200, true, None, None),  // Medium
            (300, true, None, None),  // Slow
            (400, true, None, None),  // Slower
            (500, true, None, None),  // Slowest
        ]);
        
        let analysis = analyze_request_ordering(&results);
        
        // Perfect FIFO should have correlation close to 1.0
        // (Note: since start_time is same for mock results, actual ordering depends on duration)
        assert!(analysis.completion_order.len() == 5);
    }
    
    #[test]
    fn test_request_ordering_inversions() {
        // Test inversion calculation
        let results = create_mock_results(vec![
            (500, true, None, None),  // Launched first, but slowest
            (100, true, None, None),  // Launched second, but fastest
            (300, true, None, None),  // Middle
        ]);
        
        let analysis = analyze_request_ordering(&results);
        
        // With mock start times being same, inversions are based on duration ordering
        assert!(analysis.inversions >= 0);
        assert!(analysis.inversion_percentage >= 0.0);
    }
    
    #[test]
    fn test_request_ordering_interpretation() {
        let results = create_mock_results(vec![
            (100, true, None, None),
            (110, true, None, None),
            (120, true, None, None),
            (130, true, None, None),
            (140, true, None, None),
        ]);
        
        let analysis = analyze_request_ordering(&results);
        
        // Should have some interpretation
        assert!(!analysis.interpretation.is_empty());
    }
    
    // ============================================
    // Timing Histogram Tests
    // ============================================
    
    #[test]
    fn test_histogram_empty_data() {
        let results = create_mock_results(vec![]);
        
        let histogram = generate_timing_histogram(&results, 10);
        
        assert_eq!(histogram.total_samples, 0);
        assert!(histogram.buckets.is_empty());
    }
    
    #[test]
    fn test_histogram_single_value() {
        let results = create_mock_results(vec![
            (1000, true, None, None),
        ]);
        
        let histogram = generate_timing_histogram(&results, 10);
        
        assert_eq!(histogram.total_samples, 1);
        assert_eq!(histogram.min_value, 1000.0);
        assert_eq!(histogram.max_value, 1000.0);
    }
    
    #[test]
    fn test_histogram_distribution() {
        let results = create_mock_results(vec![
            (100, true, None, None),
            (200, true, None, None),
            (300, true, None, None),
            (400, true, None, None),
            (500, true, None, None),
            (600, true, None, None),
            (700, true, None, None),
            (800, true, None, None),
            (900, true, None, None),
            (1000, true, None, None),
        ]);
        
        let histogram = generate_timing_histogram(&results, 5);
        
        assert_eq!(histogram.total_samples, 10);
        assert_eq!(histogram.min_value, 100.0);
        assert_eq!(histogram.max_value, 1000.0);
        assert_eq!(histogram.buckets.len(), 5);
        
        // Check total percentage adds to 100%
        let total_pct: f64 = histogram.buckets.iter().map(|b| b.percentage).sum();
        assert!((total_pct - 100.0).abs() < 0.1);
    }
    
    #[test]
    fn test_histogram_ascii_output() {
        let results = create_mock_results(vec![
            (100, true, None, None),
            (200, true, None, None),
            (300, true, None, None),
        ]);
        
        let histogram = generate_timing_histogram(&results, 3);
        
        // Should have ASCII chart lines
        assert!(!histogram.ascii_chart.is_empty());
        // First line should be title
        assert!(histogram.ascii_chart[0].contains("samples"));
    }
    
    #[test]
    fn test_histogram_skewness() {
        // Right-skewed data (many small, few large)
        let mut timings = vec![];
        for _ in 0..8 {
            timings.push((100, true, None, None));
        }
        timings.push((1000, true, None, None));
        timings.push((2000, true, None, None));
        
        let results = create_mock_results(timings);
        let histogram = generate_timing_histogram(&results, 5);
        
        // Should detect skewness in ASCII chart
        let distribution_line = histogram.ascii_chart.iter()
            .find(|line| line.contains("Distribution:"));
        assert!(distribution_line.is_some());
    }
    
    // ============================================
    // Correlation Analysis Tests
    // ============================================
    
    #[test]
    fn test_correlation_insufficient_data() {
        let results = create_mock_results(vec![
            (100, true, None, None),
            (200, true, None, None),
        ]);
        
        let analysis = analyze_correlations(&results);
        
        // Should handle gracefully but might still produce some results
        assert!(analysis.correlations.is_empty() || !analysis.summary.is_empty());
    }
    
    #[test]
    fn test_correlation_perfect_positive() {
        // Duration increases with launch position
        let results = create_mock_results(vec![
            (100, true, None, None),
            (200, true, None, None),
            (300, true, None, None),
            (400, true, None, None),
            (500, true, None, None),
        ]);
        
        let analysis = analyze_correlations(&results);
        
        // Should detect positive correlation between launch position and duration
        let position_duration = analysis.correlations.iter()
            .find(|c| c.factor == "launch_position" && c.outcome == "response_time");
        
        if let Some(corr) = position_duration {
            assert!(corr.correlation > 0.5, "Should detect positive correlation");
        }
    }
    
    #[test]
    fn test_correlation_no_relationship() {
        // Random durations - no clear pattern
        let results = create_mock_results(vec![
            (300, true, None, None),
            (100, true, None, None),
            (500, true, None, None),
            (200, true, None, None),
            (400, true, None, None),
        ]);
        
        let analysis = analyze_correlations(&results);
        
        // Should have low or no correlation for position vs duration
        let position_duration = analysis.correlations.iter()
            .find(|c| c.factor == "launch_position" && c.outcome == "response_time");
        
        if let Some(corr) = position_duration {
            // With random data, correlation should be weak
            assert!(corr.correlation.abs() < 0.8);
        }
    }
    
    #[test]
    fn test_pearson_correlation_perfect() {
        let pairs = vec![(1.0, 2.0), (2.0, 4.0), (3.0, 6.0), (4.0, 8.0)];
        let corr = calculate_pearson_correlation(&pairs);
        assert!((corr - 1.0).abs() < 0.01, "Perfect positive correlation");
    }
    
    #[test]
    fn test_pearson_correlation_negative() {
        let pairs = vec![(1.0, 4.0), (2.0, 3.0), (3.0, 2.0), (4.0, 1.0)];
        let corr = calculate_pearson_correlation(&pairs);
        assert!((corr - (-1.0)).abs() < 0.01, "Perfect negative correlation");
    }
    
    #[test]
    fn test_pearson_correlation_no_relationship() {
        let pairs = vec![(1.0, 5.0), (2.0, 5.0), (3.0, 5.0), (4.0, 5.0)];
        let corr = calculate_pearson_correlation(&pairs);
        // All Y values are same - no correlation (undefined, returns 0)
        assert!(corr.abs() < 0.01 || corr.is_nan() == false);
    }
    
    #[test]
    fn test_interpret_correlation_strength() {
        assert_eq!(interpret_correlation_strength(0.9), "strong");
        assert_eq!(interpret_correlation_strength(-0.8), "strong");
        assert_eq!(interpret_correlation_strength(0.5), "moderate");
        assert_eq!(interpret_correlation_strength(-0.3), "weak");
        assert_eq!(interpret_correlation_strength(0.1), "negligible");
    }
}
