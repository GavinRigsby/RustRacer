use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;
use tracing::debug;

mod assertions;
mod client;
mod executor;
mod hooks;
mod metrics;
mod parser;
mod response_matchers;
mod scenario;
mod variables;

const BANNER: &str = r#"
          ____             __  ____                 
         / __ \__  _______/ /_/ __ \____ __________ 
        / /_/ / / / / ___/ __/ /_/ / __ `/ ___/ _ \
       / _, _/ /_/ (__  ) /_/ _, _/ /_/ / /__/  __/
      /_/ |_|\__,_/____/\__/_/ |_|\__,_/\___/\___/ 

                _.-":==================-._
             _.-' _J . : ::::|| ::::::  `L-_
          _.-'  _J' :: : ::  || :::::: :. :L-...__________
  _.----'':.==_J_------------ll----------(__>L-----------''-_
 l_\''''''''_____-..''''''''''|'''''''''''''''\'''''_____''l_L
[:-! ____ J/.---.\L\          |               |    /.---.\ =_ ]
 `-.\_    // JlL \\ L _______/______________ / __ // adl \\_J'
     '''-' \ 7l7 / '-----'''''''''''''''''''-----' \ 7l7 /
   '''''''' '---' ''''''''''''''''''''''''''''''''' '---' ''
"#;

#[derive(Parser, Debug)]
#[command(name = "rustrace")]
#[command(version, about = "🏁 Concurrent HTTP request testing tool for race condition detection")]
#[command(long_about = "
RustRace launches configurable numbers of concurrent HTTP requests with precise timing 
synchronization to detect race conditions in web applications.

Features:
• Multiple launch patterns (barrier, staggered, burst, ramp, poisson)
• HTTP/1.1, HTTP/2, HTTPS support with microsecond timing precision
• Field substitution from CSV/text files for dynamic requests
• Built-in validation requests for post-test analysis
• Comprehensive race condition metrics and reporting

Examples:
  # Basic race condition test with 10 threads, 50 requests
  rustrace -r bank_transfer.http -t 10 -n 50

  # Staggered requests with 15ms delay between each
  rustrace -r bank_transfer.http -t 8 -n 20 -p staggered --pattern-config offset_ms:15

  # Test with validation request to check final state  
  rustrace -r bank_transfer.http -t 5 -n 25 -W balance_check.http

  # Bidirectional transfer test with verbose output
  rustrace -r bidirectional_transfer.http -t 12 -n 30 -v --log-responses
")]
pub struct Args {
    /// Path to raw HTTP request file (Burp Suite/curl format)
    #[arg(short, long, value_name = "FILE", help = "HTTP request file (.http format)")]
    pub request_file: PathBuf,

    /// Number of concurrent threads/requests to launch
    #[arg(short = 't', long, default_value = "10", help = "Number of concurrent threads")]
    pub threads: usize,

    /// Total number of requests to send
    #[arg(short = 'n', long, default_value = "100", help = "Total requests to execute")]
    pub requests: usize,

    /// Connection strategy: 'shared' or 'fresh'
    #[arg(short = 'c', long, default_value = "shared", 
          value_parser = clap::builder::PossibleValuesParser::new(["shared", "fresh"]),
          help = "Connection reuse strategy (use -C for pattern config)")]
    pub connection_mode: String,

    /// Output JSON metrics to file
    #[arg(short = 'j', long, value_name = "FILE", help = "Save detailed metrics to JSON file")]
    pub json_output: Option<PathBuf>,

    /// Request timeout in seconds
    #[arg(short = 'T', long, default_value = "30", help = "HTTP request timeout in seconds")]
    pub timeout: u64,

    /// Verbosity level: -v (info), -vv (debug), -vvv (trace)
    #[arg(short, long, action = clap::ArgAction::Count, help = "Increase verbosity (-v, -vv, -vvv)")]
    pub verbose: u8,

    /// Log HTTP response bodies
    #[arg(short = 'L', long, help = "Log full HTTP response bodies for analysis")]
    pub log_responses: bool,

    /// Enable HTTP/2 (default is HTTP/1.1)
    #[arg(short = 'H', long, help = "Force HTTP/2 protocol (default: HTTP/1.1)")]
    pub enable_http2: bool,

    /// Disable cookie jar (cookies enabled by default for session persistence)
    #[arg(short = 'K', long, help = "Disable cookie jar (Set-Cookie won't persist)")]
    pub no_cookies: bool,

    /// Launch pattern: 'barrier', 'burst', 'ramp', 'staggered', 'poisson'
    #[arg(short = 'p', long, default_value = "barrier", 
          value_parser = clap::builder::PossibleValuesParser::new(["barrier", "burst", "ramp", "staggered", "poisson"]),
          help = "Request launch timing pattern")]
    pub launch_pattern: String,

    /// Pattern-specific configuration (note: -C not -c)
    /// Examples: staggered: "offset_micros:500", burst: "wave_size:5,wave_delay:100ms"
    #[arg(short = 'C', long, value_name = "CONFIG", 
          help = "Pattern config (staggered: offset_micros:N, burst: wave_size:N,wave_delay:Nms)")]
    pub pattern_config: Option<String>,

    /// Inter-request delay in milliseconds
    #[arg(short = 'd', long, value_name = "MS", help = "Additional delay between requests")]
    pub inter_request_delay: Option<u64>,

    /// Field substitution from file
    #[arg(short = 'f', long, action = clap::ArgAction::Append, value_name = "FIELD:FILE", help = "Dynamic field substitution")]
    pub field_substitution: Vec<String>,

    /// Substitution strategy: 'one-to-one', 'one-to-many', or 'sequential'
    #[arg(short = 's', long, default_value = "one-to-one",
          value_parser = clap::builder::PossibleValuesParser::new(["one-to-one", "one-to-many", "sequential"]),
          help = "How to combine substitutions (sequential for round-robin)")]
    pub substitution_strategy: String,

    /// Repeat each row N times before moving to next (for sequential strategy)
    #[arg(short = 'R', long, default_value = "1", help = "Repeats per row before advancing (sequential strategy)")]
    pub repeat_per_row: usize,

    /// Number of complete cycles through all rows (for sequential strategy)
    #[arg(long, default_value = "1", help = "Complete cycles through all rows (sequential strategy)")]
    pub cycles: usize,

    /// Base amount for sequential progression (replaces {{amount}} field)
    #[arg(long, value_name = "VALUE", help = "Starting amount for sequential progression (e.g., 10)")]
    pub base_amount: Option<f64>,

    /// Amount progression per cycle: +N (add) or *N (multiply)
    #[arg(long, value_name = "EXPR", help = "Amount change per cycle: +10 (add) or *1.5 (multiply)")]
    pub amount_progression: Option<String>,

    /// Path to validation request file (runs after main requests)
    #[arg(short = 'W', long, value_name = "FILE", help = "Post-test validation request")]
    pub validation_request: Option<PathBuf>,

    /// Delay before running validation request
    #[arg(short = 'D', long, default_value = "2", help = "Validation delay in seconds")]
    pub validation_delay: u64,

    /// TOCTOU detection field names (comma-separated)
    #[arg(long, value_name = "FIELDS", default_value = "balance,stock,quantity,remaining_stock,available_balance", 
          help = "JSON fields to monitor for TOCTOU detection")]
    pub toctou_fields: String,

    /// Enable advanced analysis: timing histograms, request ordering, correlations, and timing windows
    #[arg(short = 'A', long, help = "Show advanced analysis (histograms, ordering, correlations, timing windows)")]
    pub analyze_timing: bool,

    /// Print first N generated requests for debugging (doesn't execute)
    #[arg(long, value_name = "N", help = "Debug: print first N requests and exit")]
    pub debug_requests: Option<usize>,

    /// Exit with code 1 if race confidence score exceeds threshold (for CI/CD integration)
    #[arg(long, value_name = "THRESHOLD", help = "Fail if race confidence >= threshold (0.0-1.0)")]
    pub fail_threshold: Option<f64>,

    /// Assertions to validate after test (can be specified multiple times)
    /// Examples: "success_count <= 1", "race_confidence < 0.5"
    #[arg(long = "assert", action = clap::ArgAction::Append, value_name = "EXPR",
          help = "Assertion to validate (e.g., 'success_count <= 1')")]
    pub assertions: Vec<String>,

    /// Command to run before test execution (setup hook)
    #[arg(long, value_name = "CMD", help = "Setup command (e.g., 'curl -X POST localhost:8080/reset')")]
    pub before: Option<String>,

    /// Command to run after test execution (cleanup hook)
    #[arg(long, value_name = "CMD", help = "Cleanup command to run after test")]
    pub after: Option<String>,

    /// Expected final state values from validation response (FIELD=VALUE)
    /// Compare validation response JSON against expected values
    #[arg(long, action = clap::ArgAction::Append, value_name = "FIELD=VALUE",
          help = "Expected state (e.g., 'balance=900' or 'stock=0')")]
    pub expect: Vec<String>,

    /// Load test configuration from a YAML scenario file
    /// Scenario files can define all test parameters for reproducible testing
    #[arg(short = 'S', long, value_name = "FILE", 
          help = "Load test config from YAML scenario file")]
    pub scenario: Option<PathBuf>,

    /// Disable TLS certificate verification (for self-signed certs)
    #[arg(short = 'k', long, help = "Skip TLS certificate verification")]
    pub insecure: bool,

    /// HTTP/SOCKS5 proxy for requests (supports auth: user:pass@host:port)
    #[arg(short = 'x', long, value_name = "URL",
          help = "Proxy URL (e.g., 'http://127.0.0.1:8080' or 'user:pass@proxy:8080')")]
    pub proxy: Option<String>,

    /// Response success criteria (can be specified multiple times)
    /// Examples: "status:200", "[status:200,body_contains:success]", "json:balance=100"
    #[arg(long = "success-when", action = clap::ArgAction::Append, value_name = "MATCHER",
          help = "Define response success criteria (use [] for AND, () for OR)")]
    pub success_matchers: Vec<String>,

    /// Fields to extract for duplicate detection
    /// Examples: "balance", "user.id", "data[0].amount"  
    #[arg(long = "duplicate-fields", value_name = "FIELDS",
          help = "JSON/multipart fields for duplicate detection (comma-separated)")]
    pub duplicate_fields: Option<String>,

    /// Duplicate detection mode: all, any, weighted
    #[arg(long = "duplicate-mode", default_value = "all",
          value_parser = clap::builder::PossibleValuesParser::new(["all", "any", "weighted"]),
          help = "How to combine duplicate fields (all=must match all, any=match any)")]
    pub duplicate_mode: String,

    /// Fall back to full body hash when no fields can be extracted
    #[arg(long = "fallback-body-hash", help = "Use full body hash when field extraction fails")]
    pub fallback_body_hash: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = Args::parse();
    
    // Load scenario file if specified
    if let Some(ref scenario_path) = args.scenario {
        let mut scenario = scenario::Scenario::load(scenario_path)?;
        
        // Resolve relative paths based on scenario file location
        if let Some(scenario_dir) = scenario_path.parent() {
            scenario.resolve_paths(scenario_dir);
        }
        
        // Validate scenario configuration
        scenario.validate()?;
        
        // Print scenario summary
        scenario.print_summary();
        
        // Override args with scenario values
        args = merge_scenario_with_args(args, scenario);
    }
    
    // Initialize tracing/logging (only shows with -v)
    init_tracing(args.verbose);
    
    // Print banner and settings
    print_banner();
    print_settings(&args);
    
    // Validate arguments
    validate_args(&args)?;
    
    // Parse HTTP request file
    print_status("Parsing", &format!("{:?}", args.request_file));
    let template_requests = parser::parse_request_file(&args.request_file).await?;
    print_status("Loaded", &format!("{} request template(s)", template_requests.len()));
    
    // Setup field substitutions if any
    let field_substitutions = if !args.field_substitution.is_empty() {
        print_status("Fields", &args.field_substitution.join(", "));
        variables::setup_field_substitutions(&args.field_substitution).await?
    } else {
        std::collections::HashMap::new()
    };
    
    // Generate requests with substitutions
    let amount_config = args.base_amount.map(|base| {
        variables::AmountProgression {
            base_amount: base,
            progression: args.amount_progression.clone(),
        }
    });
    
    let requests = variables::generate_requests_with_substitutions(
        template_requests,
        field_substitutions,
        args.requests,
        &args.substitution_strategy,
        args.repeat_per_row,
        args.cycles,
        amount_config,
    ).await?;
    
    print_status("Generated", &format!("{} requests", requests.len()));
    
    // Debug mode: print requests and exit
    if let Some(count) = args.debug_requests {
        println!("\n🔍 Debug: Showing first {} request(s)\n", count.min(requests.len()));
        for (i, req) in requests.iter().take(count).enumerate() {
            println!("═══════════════════════════════════════");
            println!("Request #{}", i + 1);
            println!("═══════════════════════════════════════");
            println!("{} {} HTTP/1.1", req.method, req.url.path());
            println!("Host: {}", req.url.host_str().unwrap_or("unknown"));
            for (name, value) in req.headers.iter() {
                println!("{}: {}", name, value.to_str().unwrap_or("<binary>"));
            }
            println!();
            if !req.body.is_empty() {
                match String::from_utf8(req.body.clone()) {
                    Ok(body) => println!("{}", body),
                    Err(_) => println!("<binary body: {} bytes>", req.body.len()),
                }
            } else {
                println!("<no body>");
            }
            println!();
        }
        println!("Debug mode: exiting without executing requests.");
        return Ok(());
    }
    
    // Run before hook if specified
    if let Some(ref before_cmd) = args.before {
        hooks::run_hook(before_cmd, "before")?;
        println!();
    }
    
    // Parse proxy configuration if provided
    let proxy_config = if let Some(ref proxy_str) = args.proxy {
        match client::ProxyConfig::parse(proxy_str) {
            Ok(config) => {
                println!("🔗 Using proxy: {}", config.url);
                Some(config)
            }
            Err(e) => {
                eprintln!("⚠️  Invalid proxy configuration '{}': {}", proxy_str, e);
                None
            }
        }
    } else {
        None
    };
    
    // Configure HTTP client based on connection mode
    let client_config = client::ClientConfig::new()
        .with_timeout(std::time::Duration::from_secs(args.timeout))
        .with_connection_mode(&args.connection_mode)
        .with_http2_enabled(args.enable_http2)
        .with_cookies_enabled(!args.no_cookies)
        .with_insecure(args.insecure)
        .with_proxy(proxy_config);
    
    // Execute concurrent requests with timing
    println!();
    println!("🚀 Launching {} requests...", args.requests);
    println!("┌─────────────────────────────────────────────────────────┐");
    println!("│  Pattern: {:<12}  Threads: {:<5}  Requests: {:<6} │", 
             args.launch_pattern, args.threads, args.requests);
    if let Some(ref config) = args.pattern_config {
        println!("│  Config:  {:<46} │", config);
    }
    println!("└─────────────────────────────────────────────────────────┘");
    println!();
    
    // Build response matcher config from CLI arguments
    let matcher_config = if !args.success_matchers.is_empty() || args.duplicate_fields.is_some() {
        let config = response_matchers::build_matcher_config_from_args(
            &args.success_matchers,
            args.duplicate_fields.as_deref(),
            &args.duplicate_mode,
            args.fallback_body_hash,
        )?;
        Some(config)
    } else {
        None
    };
    
    let results = executor::execute_concurrent_requests(
        client_config.clone(),
        requests,
        args.threads,
        args.requests,
        &args.launch_pattern,
        args.pattern_config.as_deref(),
        args.log_responses,
        matcher_config.clone(),
    ).await?;
    
    // Run validation request if provided
    // State validation from validation request response
    let mut state_validation_failed = false;
    
    if let Some(validation_file) = &args.validation_request {
        println!();
        println!("⏳ Waiting {}s before validation...", args.validation_delay);
        tokio::time::sleep(std::time::Duration::from_secs(args.validation_delay)).await;
        
        println!("🔍 Running validation: {:?}", validation_file.file_name().unwrap_or_default());
        let validation_requests = parser::parse_request_file(validation_file).await?;
        
        // Execute validation request(s) - single threaded for clarity
        let validation_results = executor::execute_validation_requests(
            client_config.clone(),
            validation_requests,
            args.log_responses,
            matcher_config.clone(),
        ).await?;
        
        println!("✅ Validation complete: {}/{} successful", 
                 validation_results.successful_requests, validation_results.total_requests);
        
        // State expectations validation (--expect)
        if !args.expect.is_empty() {
            // Get the first successful validation response body
            let validation_body = validation_results.request_timings
                .iter()
                .filter(|t| t.transport_success)
                .filter_map(|t| t.response_body.as_ref())
                .next();
            
            if let Some(body) = validation_body {
                let expectations: Vec<assertions::StateExpectation> = args.expect
                    .iter()
                    .filter_map(|s| {
                        match assertions::parse_state_expectation(s) {
                            Ok(e) => Some(e),
                            Err(err) => {
                                eprintln!("⚠️  Invalid expectation '{}': {}", s, err);
                                None
                            }
                        }
                    })
                    .collect();
                
                let state_results = assertions::validate_state_expectations(&expectations, body);
                assertions::print_state_validation_results(&state_results);
                
                state_validation_failed = state_results.iter().any(|r| !r.passed);
            } else {
                eprintln!("⚠️  No validation response body available for state expectations");
            }
        }
    }
    
    // Output results and get metrics summary
    let summary = output_results(&results, &args).await?;
    let race_confidence = summary.race_indicators.race_confidence_score;
    
    // Evaluate assertions if any are specified
    let mut assertions_failed = false;
    if !args.assertions.is_empty() {
        let parsed_assertions: Vec<assertions::Assertion> = args.assertions
            .iter()
            .filter_map(|s| {
                match assertions::parse_assertion(s) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        eprintln!("⚠️  Invalid assertion '{}': {}", s, e);
                        None
                    }
                }
            })
            .collect();
        
        let assertion_results = assertions::evaluate_all_assertions(
            &parsed_assertions,
            &results,
            &summary,
        );
        
        assertions::print_assertion_results(&assertion_results);
        
        assertions_failed = assertion_results.iter().any(|r| !r.passed);
    }
    
    // Check fail threshold for CI/CD integration
    if let Some(threshold) = args.fail_threshold {
        if race_confidence >= threshold {
            // Run after hook even on failure
            if let Some(ref after_cmd) = args.after {
                println!();
                let _ = hooks::run_hook_optional(after_cmd, "after");
            }
            eprintln!();
            eprintln!("❌ CI FAILURE: Race condition detected!");
            eprintln!("   Confidence: {:.2} >= threshold {:.2}", race_confidence, threshold);
            eprintln!("   Use --fail-threshold to adjust sensitivity");
            std::process::exit(1);
        } else {
            println!();
            println!("✅ CI PASSED: Race confidence {:.2} < threshold {:.2}", race_confidence, threshold);
        }
    }
    
    // Exit with error if assertions failed
    if assertions_failed {
        // Run after hook even on failure
        if let Some(ref after_cmd) = args.after {
            println!();
            let _ = hooks::run_hook_optional(after_cmd, "after");
        }
        eprintln!();
        eprintln!("❌ CI FAILURE: One or more assertions failed");
        std::process::exit(2);
    }
    
    // Exit with error if state validation failed
    if state_validation_failed {
        // Run after hook even on failure
        if let Some(ref after_cmd) = args.after {
            println!();
            let _ = hooks::run_hook_optional(after_cmd, "after");
        }
        eprintln!();
        eprintln!("❌ CI FAILURE: State validation failed");
        eprintln!("   Expected values did not match actual values from validation request");
        std::process::exit(3);
    }
    
    // Run after hook if specified
    if let Some(ref after_cmd) = args.after {
        println!();
        hooks::run_hook(after_cmd, "after")?;
    }
    
    Ok(())
}

/// Initialize tracing based on verbosity level
/// 0 = warn only, 1 = info, 2 = debug, 3+ = trace
fn init_tracing(verbosity: u8) {
    let level = match verbosity {
        0 => "warn",
        1 => "info",
        2 => "debug",
        _ => "trace",
    };
    
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| format!("rustrace={}", level).into()),
        )
        .init();
    
    if verbosity >= 2 {
        debug!("Verbosity level: {} ({})", verbosity, level);
    }
}

fn validate_args(args: &Args) -> Result<()> {
    // Show usage examples if no request file provided
    if !args.request_file.exists() {
        println!("📁 Request file not found: {:?}", args.request_file);
        println!("\n💡 Quick Examples:");
        println!("  rustrace -r bank_transfer.http -t 10 -n 50");
        println!("  rustrace -r vulnerable.http -t 8 -n 20 -p staggered -C offset_ms:15");
        println!("  rustrace -r transfer.http -t 5 -n 25 -W balance_check.http");
        println!("\n📖 Use 'rustrace --help' for full documentation");
        anyhow::bail!("Request file does not exist: {:?}", args.request_file);
    }
    
    if args.threads == 0 {
        anyhow::bail!("Thread count must be greater than 0");
    }
    
    if args.requests == 0 {
        anyhow::bail!("Request count must be greater than 0");
    }
    
    match args.connection_mode.as_str() {
        "shared" | "fresh" => {},
        _ => anyhow::bail!("Invalid connection mode '{}'. Must be 'shared' or 'fresh'", args.connection_mode),
    }
    
    match args.launch_pattern.as_str() {
        "barrier" | "burst" | "ramp" | "staggered" | "poisson" => {},
        _ => anyhow::bail!("Invalid launch pattern '{}'. Must be 'barrier', 'burst', 'ramp', 'staggered', or 'poisson'", args.launch_pattern),
    }
    
    match args.substitution_strategy.as_str() {
        "one-to-one" | "one-to-many" => {},
        _ => anyhow::bail!("Invalid substitution strategy '{}'. Must be 'one-to-one' or 'one-to-many'", args.substitution_strategy),
    }
    
    // Warn if --expect is used without a validation request
    if !args.expect.is_empty() && args.validation_request.is_none() {
        eprintln!("⚠️  Warning: --expect requires -W/--validation-request to validate state");
        eprintln!("   State expectations will be ignored without a validation request");
    }
    
    Ok(())
}

/// Merge scenario configuration with CLI arguments
/// CLI arguments take precedence over scenario values
fn merge_scenario_with_args(cli_args: Args, scenario: scenario::Scenario) -> Args {
    Args {
        // Core settings from scenario
        request_file: PathBuf::from(&scenario.request_file),
        threads: scenario.threads,
        requests: scenario.requests,
        connection_mode: scenario.connection_mode.clone(),
        launch_pattern: scenario.pattern.clone(),
        timeout: scenario.timeout,
        
        // Optional fields
        json_output: scenario.json_output.as_ref().map(PathBuf::from),
        validation_request: scenario.validation_request.as_ref().map(PathBuf::from),
        validation_delay: scenario.validation_delay,
        
        // Pattern config
        pattern_config: scenario.pattern_config.first().cloned(),
        
        // Field substitutions
        field_substitution: scenario.fields.clone(),
        substitution_strategy: scenario.substitution_strategy.clone(),
        
        // HTTP options
        enable_http2: scenario.http2,
        insecure: scenario.insecure,
        proxy: scenario.proxy.clone().or(cli_args.proxy),
        
        // CI/CD options
        fail_threshold: scenario.fail_threshold,
        assertions: scenario.assert.clone(),
        expect: scenario.expect.clone(),
        before: scenario.before.clone(),
        after: scenario.after.clone(),
        
        // Logging
        log_responses: scenario.log_responses,
        verbose: scenario.verbose,
        toctou_fields: scenario.toctou_fields.clone(),
        
        // Keep scenario reference
        scenario: cli_args.scenario,
        
        // Response matcher fields (can be overridden by scenario)
        success_matchers: if scenario.success_matchers.is_empty() { cli_args.success_matchers } else { scenario.success_matchers },
        duplicate_fields: scenario.duplicate_fields.or(cli_args.duplicate_fields),
        duplicate_mode: scenario.duplicate_mode,
        fallback_body_hash: scenario.fallback_body_hash,
        
        // These are kept from CLI or defaults - scenario doesn't override
        no_cookies: cli_args.no_cookies,
        inter_request_delay: cli_args.inter_request_delay,
        repeat_per_row: cli_args.repeat_per_row,
        cycles: cli_args.cycles,
        base_amount: cli_args.base_amount,
        amount_progression: cli_args.amount_progression,
        analyze_timing: cli_args.analyze_timing,
        debug_requests: cli_args.debug_requests,
    }
}

/// Output results and return metrics summary for CI threshold and assertion checking
async fn output_results(
    results: &executor::ExecutionResults,
    args: &Args
) -> Result<metrics::MetricsSummary> {
    // Parse TOCTOU fields from comma-separated string
    let toctou_fields: Vec<String> = args.toctou_fields
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    
    // Calculate metrics summary (needed for race confidence score and assertions)
    let summary = metrics::calculate_metrics_summary(results, &toctou_fields);
    
    // Console output (always)
    metrics::print_console_summary(results, &toctou_fields);
    
    // Advanced analysis (timing windows, histograms, correlations, ordering)
    if args.analyze_timing {
        metrics::print_advanced_analysis(results, &toctou_fields);
    }
    
    // Executive summary - synthesizes all findings into actionable conclusions
    metrics::print_executive_summary(results, &toctou_fields, args.analyze_timing);
    
    // JSON output (optional)
    if let Some(json_file) = &args.json_output {
        metrics::export_json_metrics(results, json_file, &toctou_fields).await?;
        println!("📄 JSON metrics saved to: {:?}", json_file);
    }
    
    Ok(summary)
}

/// Print the ASCII banner
fn print_banner() {
    println!("{}", BANNER);
    println!("  v{} | github.com/yourusername/rustrace", env!("CARGO_PKG_VERSION"));
    println!();
}

/// Print current settings in a nice format
fn print_settings(args: &Args) {
    println!("  ┌─ Configuration ──────────────────────────────────────┐");
    println!("  │                                                      │");
    println!("  │  Target:     {:<40} │", 
             args.request_file.file_name()
                 .unwrap_or_default()
                 .to_string_lossy()
                 .chars().take(40).collect::<String>());
    println!("  │  Threads:    {:<4}     Requests: {:<6}              │", 
             args.threads, args.requests);
    println!("  │  Pattern:    {:<12}                            │", 
             args.launch_pattern);
    println!("  │  Connection: {:<12}                            │", 
             args.connection_mode);
    if args.enable_http2 {
        println!("  │  Protocol:   HTTP/2                                  │");
    }
    if !args.no_cookies {
        println!("  │  Cookies:    Enabled                                 │");
    }
    if args.verbose > 0 {
        let level_str = match args.verbose {
            1 => "Info",
            2 => "Debug",
            _ => "Trace",
        };
        println!("  │  Verbosity:  {:<4} ({:<5})                         │", args.verbose, level_str);
    }
    println!("  │                                                      │");
    println!("  └──────────────────────────────────────────────────────┘");
    println!();
}

/// Print a status message with consistent formatting
fn print_status(label: &str, message: &str) {
    println!("  [{:>10}] {}", label, message);
}