//! # RustRace - HTTP Race Condition Testing Library
//! 
//! A high-performance concurrent HTTP testing tool for detecting race conditions in web applications.
//! This library provides the core functionality for launching precisely synchronized HTTP requests
//! with microsecond timing precision to identify race condition vulnerabilities.

pub mod client;
pub mod executor;
pub mod parser;
pub mod metrics;
pub mod variables;
pub mod assertions;
pub mod scenario;
pub mod hooks;
pub mod response_matchers;

// Re-export commonly used types for convenience
pub use client::{ClientConfig, ConnectionMode, ProxyConfig};
pub use executor::{LaunchPattern, ExecutionResults, RequestTiming};
pub use parser::{ParsedRequest, RequestBody, MultipartPart};
pub use metrics::{MetricsSummary, TimingStats, RaceConditionIndicators};
pub use variables::{FieldSource, DependencyGraph};
pub use assertions::{Assertion, Operator};
pub use scenario::Scenario;
pub use response_matchers::{ResponseMatcherConfig, MatcherResult, MatcherLogicMode, DuplicateMode, ResponseMatcher};