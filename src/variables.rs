use anyhow::{Context, Result};
use crate::parser::{ParsedRequest, RequestBody};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::collections::hash_map::DefaultHasher;
use std::path::Path;
use std::sync::Arc;
use tokio::fs;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};
use uuid::Uuid;
use chrono::Utc;
use rand::Rng;
use once_cell::sync::Lazy;

/// Field value source types
#[derive(Debug, Clone)]
pub enum FieldSource {
    /// Values from a text file (one per line)
    File { #[allow(dead_code)] path: String, values: Vec<String> },
    /// Values from a CSV file
    Csv { #[allow(dead_code)] path: String, rows: Vec<HashMap<String, String>> },
    /// Dynamic value generator (uuid, timestamp, etc.)
    Generator { generator_type: String, #[allow(dead_code)] config: Option<String> },
    /// Inline literal value passed directly on command line
    Literal { value: String },
    /// Expression that references other fields: "{{amount}}*0.05" or "{{amount}}-{{fee}}"
    Expression { template: String },
    /// Function call that depends on other fields: "lookup(file.csv, key, value, {{field}})"
    Function { name: String, args: Vec<FunctionArg> },
}

/// Function argument (can be literal or field reference)
#[derive(Debug, Clone)]
pub enum FunctionArg {
    /// Literal string value
    Literal(String),
    /// Reference to another field: {{field_name}}
    FieldRef(String),
    /// Nested function call
    Function { name: String, args: Vec<FunctionArg> },
}

/// Parsed function call
#[derive(Debug, Clone)]
pub struct ParsedFunction {
    pub name: String,
    pub args: Vec<FunctionArg>,
}

/// Global CSV cache for lookup operations
static CSV_CACHE: Lazy<Arc<RwLock<HashMap<String, Vec<HashMap<String, String>>>>>> = 
    Lazy::new(|| Arc::new(RwLock::new(HashMap::new())));

/// Dependency graph for field resolution ordering
#[derive(Debug, Default)]
pub struct DependencyGraph {
    /// Map of field name to fields it depends on
    dependencies: HashMap<String, HashSet<String>>,
    /// Cached topological order
    resolution_order: Vec<String>,
}

impl DependencyGraph {
    /// Build dependency graph from field substitutions
    pub fn build(field_substitutions: &HashMap<String, FieldSource>) -> Self {
        let mut graph = DependencyGraph::default();
        
        for (field_name, source) in field_substitutions {
            let deps = Self::extract_dependencies(source);
            graph.dependencies.insert(field_name.clone(), deps);
        }
        
        // Compute topological order
        graph.resolution_order = graph.topological_sort();
        
        graph
    }
    
    /// Extract field dependencies from a source
    fn extract_dependencies(source: &FieldSource) -> HashSet<String> {
        let mut deps = HashSet::new();
        
        match source {
            FieldSource::Expression { template } => {
                Self::extract_field_refs(template, &mut deps);
            }
            FieldSource::Function { args, .. } => {
                Self::extract_function_deps(args, &mut deps);
            }
            _ => {} // No dependencies for File, Csv, Generator, Literal
        }
        
        deps
    }
    
    /// Extract {{field}} references from a template string
    fn extract_field_refs(template: &str, deps: &mut HashSet<String>) {
        let mut remaining = template;
        while let Some(start) = remaining.find("{{") {
            if let Some(end) = remaining[start..].find("}}") {
                let field = &remaining[start + 2..start + end];
                // Don't add built-in generators as dependencies
                if !is_builtin_generator(field) {
                    deps.insert(field.to_string());
                }
                remaining = &remaining[start + end + 2..];
            } else {
                break;
            }
        }
    }
    
    /// Extract dependencies from function arguments
    fn extract_function_deps(args: &[FunctionArg], deps: &mut HashSet<String>) {
        for arg in args {
            match arg {
                FunctionArg::FieldRef(field) => {
                    if !is_builtin_generator(field) {
                        deps.insert(field.clone());
                    }
                }
                FunctionArg::Literal(s) => {
                    // Check for embedded field refs in literal
                    Self::extract_field_refs(s, deps);
                }
                FunctionArg::Function { args: nested_args, .. } => {
                    Self::extract_function_deps(nested_args, deps);
                }
            }
        }
    }
    
    /// Topological sort of fields based on dependencies
    fn topological_sort(&self) -> Vec<String> {
        let mut result = Vec::new();
        let mut visited = HashSet::new();
        let mut temp_visited = HashSet::new();
        
        for field in self.dependencies.keys() {
            self.visit(field, &mut visited, &mut temp_visited, &mut result);
        }
        
        result
    }
    
    /// DFS visit for topological sort
    fn visit(
        &self,
        field: &str,
        visited: &mut HashSet<String>,
        temp_visited: &mut HashSet<String>,
        result: &mut Vec<String>,
    ) {
        if visited.contains(field) {
            return;
        }
        
        if temp_visited.contains(field) {
            warn!("Circular dependency detected involving field: {}", field);
            return;
        }
        
        temp_visited.insert(field.to_string());
        
        if let Some(deps) = self.dependencies.get(field) {
            for dep in deps {
                self.visit(dep, visited, temp_visited, result);
            }
        }
        
        temp_visited.remove(field);
        visited.insert(field.to_string());
        result.push(field.to_string());
    }
    
    /// Get fields in resolution order (dependencies first)
    #[allow(dead_code)]
    pub fn resolution_order(&self) -> &[String] {
        &self.resolution_order
    }
}

/// Check if a field name is a built-in generator (not a dependency)
fn is_builtin_generator(name: &str) -> bool {
    matches!(
        name.to_uppercase().as_str(),
        "UUID" | "TIMESTAMP" | "TIMESTAMP_MS" | "ISO_TIMESTAMP" | 
        "SEQUENCE" | "RANDOM_INT" | "RANDOM_AMOUNT" | "RANDOM_USER"
    )
}

/// Configuration for dynamic amount progression across cycles
#[derive(Debug, Clone)]
pub struct AmountProgression {
    /// Starting amount value
    pub base_amount: f64,
    /// Progression expression: "+10" (add) or "*1.5" (multiply)
    pub progression: Option<String>,
}

impl AmountProgression {
    /// Calculate amount for a given cycle (0-indexed)
    pub fn amount_for_cycle(&self, cycle: usize) -> f64 {
        let mut amount = self.base_amount;
        
        if let Some(ref expr) = self.progression {
            let expr = expr.trim();
            for _ in 0..cycle {
                if let Some(add_value) = expr.strip_prefix('+') {
                    if let Ok(v) = add_value.trim().parse::<f64>() {
                        amount += v;
                    }
                } else if let Some(mult_value) = expr.strip_prefix('*') {
                    if let Ok(v) = mult_value.trim().parse::<f64>() {
                        amount *= v;
                    }
                }
            }
        }
        
        // Round to 2 decimal places
        (amount * 100.0).round() / 100.0
    }
}

/// Evaluate a math expression with +, -, *, /, unary signs, and parentheses.
/// Supports expressions like "10-(10*0.05)", ".5*2", "(1+2)*3", and "10(10-1)".
fn evaluate_math_expression(expr: &str) -> Option<f64> {
    struct Parser<'a> {
        input: &'a [u8],
        pos: usize,
    }

    impl<'a> Parser<'a> {
        fn new(s: &'a str) -> Self {
            Self {
                input: s.as_bytes(),
                pos: 0,
            }
        }

        fn parse(mut self) -> Option<f64> {
            let value = self.parse_expr()?;
            self.skip_ws();
            if self.pos == self.input.len() {
                Some(value)
            } else {
                None
            }
        }

        fn skip_ws(&mut self) {
            while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }

        fn peek(&mut self) -> Option<u8> {
            self.skip_ws();
            self.input.get(self.pos).copied()
        }

        fn consume(&mut self, ch: u8) -> bool {
            self.skip_ws();
            if self.input.get(self.pos).copied() == Some(ch) {
                self.pos += 1;
                true
            } else {
                false
            }
        }

        fn starts_implicit_mul_factor(&mut self) -> bool {
            // Keep implicit multiplication explicit and predictable:
            // only allow adjacency before a parenthesized expression, e.g. 10(9).
            matches!(self.peek(), Some(b'('))
        }

        // expr := term (('+' | '-') term)*
        fn parse_expr(&mut self) -> Option<f64> {
            let mut value = self.parse_term()?;
            loop {
                if self.consume(b'+') {
                    value += self.parse_term()?;
                } else if self.consume(b'-') {
                    value -= self.parse_term()?;
                } else {
                    break;
                }
            }
            Some(value)
        }

        // term := factor (('*' | '/') factor | implicit_mul factor)*
        // implicit_mul is supported for adjacent parenthesized factors like
        // 10(9) or (2+1)(4).
        fn parse_term(&mut self) -> Option<f64> {
            let mut value = self.parse_factor()?;
            loop {
                if self.consume(b'*') {
                    value *= self.parse_factor()?;
                } else if self.consume(b'/') {
                    let rhs = self.parse_factor()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    value /= rhs;
                } else if self.starts_implicit_mul_factor() {
                    // Implicit multiplication: adjacent factors without '*' operator.
                    value *= self.parse_factor()?;
                } else {
                    break;
                }
            }
            Some(value)
        }

        // factor := ('+' | '-') factor | number | '(' expr ')'
        fn parse_factor(&mut self) -> Option<f64> {
            if self.consume(b'+') {
                return self.parse_factor();
            }
            if self.consume(b'-') {
                return Some(-self.parse_factor()?);
            }
            if self.consume(b'(') {
                let value = self.parse_expr()?;
                if !self.consume(b')') {
                    return None;
                }
                return Some(value);
            }
            self.parse_number()
        }

        fn parse_number(&mut self) -> Option<f64> {
            self.skip_ws();
            let start = self.pos;
            let mut seen_digit = false;
            let mut seen_dot = false;

            while self.pos < self.input.len() {
                let ch = self.input[self.pos];
                if ch.is_ascii_digit() {
                    seen_digit = true;
                    self.pos += 1;
                } else if ch == b'.' && !seen_dot {
                    seen_dot = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }

            if !seen_digit {
                return None;
            }

            let num = std::str::from_utf8(&self.input[start..self.pos]).ok()?;
            num.parse::<f64>().ok()
        }
    }

    Parser::new(expr.trim()).parse()
}

// ============================================
// Function Parsing and Evaluation
// ============================================

/// Parse a function call string like "lookup(file.csv, col1, col2, value)"
/// Returns None if not a valid function call
pub fn parse_function(input: &str) -> Option<ParsedFunction> {
    let input = input.trim();
    
    // Check for function pattern: name(...)
    let paren_start = input.find('(')?;
    if !input.ends_with(')') {
        return None;
    }
    
    let name = input[..paren_start].trim().to_lowercase();
    
    // Known function names
    if !matches!(name.as_str(), "lookup" | "if" | "hash" | "exclude" | "concat" | "upper" | "lower" | "default") {
        return None;
    }
    
    let args_str = &input[paren_start + 1..input.len() - 1];
    let args = parse_function_args(args_str)?;
    
    Some(ParsedFunction { name, args })
}

/// Parse function arguments, handling nested functions and commas within strings
fn parse_function_args(args_str: &str) -> Option<Vec<FunctionArg>> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0;
    let mut in_quotes = false;
    
    for c in args_str.chars() {
        match c {
            '"' if depth == 0 => {
                in_quotes = !in_quotes;
                current.push(c);
            }
            '(' if !in_quotes => {
                depth += 1;
                current.push(c);
            }
            ')' if !in_quotes => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 && !in_quotes => {
                args.push(parse_single_arg(current.trim())?);
                current = String::new();
            }
            _ => {
                current.push(c);
            }
        }
    }
    
    // Don't forget the last argument
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        args.push(parse_single_arg(trimmed)?);
    }
    
    Some(args)
}

/// Parse a single function argument
fn parse_single_arg(arg: &str) -> Option<FunctionArg> {
    let arg = arg.trim();
    
    // Check for field reference: {{field_name}}
    if arg.starts_with("{{") && arg.ends_with("}}") {
        let field = arg[2..arg.len() - 2].trim().to_string();
        return Some(FunctionArg::FieldRef(field));
    }
    
    // Check for nested function call
    if let Some(func) = parse_function(arg) {
        return Some(FunctionArg::Function {
            name: func.name,
            args: func.args,
        });
    }
    
    // Strip quotes if present
    let value = if (arg.starts_with('"') && arg.ends_with('"')) || 
                   (arg.starts_with('\'') && arg.ends_with('\'')) {
        arg[1..arg.len() - 1].to_string()
    } else {
        arg.to_string()
    };
    
    Some(FunctionArg::Literal(value))
}

/// Check if a string is a function call
#[allow(dead_code)]
pub fn is_function_call(value: &str) -> bool {
    parse_function(value).is_some()
}

/// Evaluate a function with resolved arguments
/// 
/// # Supported Functions
/// 
/// - `lookup(csv_path, key_col, value_col, key_value)` - Look up value in CSV by key
/// - `if(condition, true_value, false_value)` - Conditional evaluation
/// - `hash(value)` - Generate hash of value
/// - `exclude(csv_path:col, excluded_value)` - Select value excluding certain values
/// - `concat(val1, val2, ...)` - Concatenate values
/// - `upper(value)` - Convert to uppercase
/// - `lower(value)` - Convert to lowercase
/// - `default(value, default)` - Return default if value is empty
pub async fn evaluate_function(
    func: &ParsedFunction,
    resolved_values: &HashMap<String, String>,
    index: usize,
) -> Result<String> {
    // Resolve all arguments first
    let resolved_args: Vec<String> = func.args.iter()
        .map(|arg| resolve_function_arg(arg, resolved_values))
        .collect();
    
    match func.name.as_str() {
        "lookup" => evaluate_lookup(&resolved_args).await,
        "if" => evaluate_if(&resolved_args),
        "hash" => evaluate_hash(&resolved_args),
        "exclude" => evaluate_exclude(&resolved_args, index).await,
        "concat" => Ok(resolved_args.join("")),
        "upper" => Ok(resolved_args.first().map(|s| s.to_uppercase()).unwrap_or_default()),
        "lower" => Ok(resolved_args.first().map(|s| s.to_lowercase()).unwrap_or_default()),
        "default" => evaluate_default(&resolved_args),
        _ => anyhow::bail!("Unknown function: {}", func.name),
    }
}

/// Resolve a function argument to its string value
fn resolve_function_arg(arg: &FunctionArg, resolved_values: &HashMap<String, String>) -> String {
    match arg {
        FunctionArg::Literal(s) => {
            // Substitute any field references in the literal
            let mut result = s.clone();
            for (field, value) in resolved_values {
                let placeholder = format!("{{{{{}}}}}", field);
                result = result.replace(&placeholder, value);
            }
            result
        }
        FunctionArg::FieldRef(field) => {
            resolved_values.get(field).cloned().unwrap_or_default()
        }
        FunctionArg::Function { name, args } => {
            // For nested functions, we need async evaluation - return placeholder for now
            // This gets resolved in the multi-pass substitution
            format!("{}({})", name, args.iter()
                .map(|a| resolve_function_arg(a, resolved_values))
                .collect::<Vec<_>>()
                .join(", "))
        }
    }
}

/// lookup(csv_path, key_column, value_column, key_value)
/// Looks up a value in a CSV file based on a key
async fn evaluate_lookup(args: &[String]) -> Result<String> {
    if args.len() < 4 {
        anyhow::bail!("lookup requires 4 arguments: lookup(csv_path, key_col, value_col, key_value)");
    }
    
    let csv_path = &args[0];
    let key_col = &args[1];
    let value_col = &args[2];
    let key_value = &args[3];
    
    // Check cache first
    let cached = {
        let cache = CSV_CACHE.read().await;
        cache.get(csv_path).cloned()
    };
    
    let rows = match cached {
        Some(rows) => rows,
        None => {
            // Load and cache the CSV
            let loaded = load_csv_file(csv_path).await?;
            let mut cache = CSV_CACHE.write().await;
            cache.insert(csv_path.clone(), loaded.clone());
            loaded
        }
    };
    
    // Find the row with matching key
    for row in &rows {
        if let Some(key) = row.get(key_col) {
            if key == key_value {
                if let Some(value) = row.get(value_col) {
                    return Ok(value.clone());
                }
            }
        }
    }
    
    // Key not found - return empty or the key itself
    debug!("lookup: key '{}' not found in column '{}' of {}", key_value, key_col, csv_path);
    Ok(String::new())
}

/// if(condition, true_value, false_value)
/// Evaluates a simple condition and returns appropriate value
/// Supports: ==, !=, <, >, <=, >=, empty, !empty
fn evaluate_if(args: &[String]) -> Result<String> {
    if args.len() < 3 {
        anyhow::bail!("if requires 3 arguments: if(condition, true_value, false_value)");
    }
    
    let condition = &args[0];
    let true_value = &args[1];
    let false_value = &args[2];
    
    let result = evaluate_condition(condition);
    
    Ok(if result { true_value.clone() } else { false_value.clone() })
}

/// Evaluate a condition string
/// Supports: val1 == val2, val1 != val2, val1 < val2, etc.
fn evaluate_condition(condition: &str) -> bool {
    let condition = condition.trim();
    
    // Check for comparison operators
    let operators = ["==", "!=", "<=", ">=", "<", ">"];
    
    for op in &operators {
        if let Some(pos) = condition.find(op) {
            let left = condition[..pos].trim();
            let right = condition[pos + op.len()..].trim();
            
            // Try numeric comparison first
            if let (Ok(l), Ok(r)) = (left.parse::<f64>(), right.parse::<f64>()) {
                return match *op {
                    "==" => (l - r).abs() < f64::EPSILON,
                    "!=" => (l - r).abs() >= f64::EPSILON,
                    "<" => l < r,
                    ">" => l > r,
                    "<=" => l <= r,
                    ">=" => l >= r,
                    _ => false,
                };
            }
            
            // Fall back to string comparison
            return match *op {
                "==" => left == right,
                "!=" => left != right,
                "<" => left < right,
                ">" => left > right,
                "<=" => left <= right,
                ">=" => left >= right,
                _ => false,
            };
        }
    }
    
    // Check for empty/!empty
    if condition == "empty" || condition.is_empty() {
        return true;
    }
    if condition.starts_with("!empty") || condition.starts_with("!") {
        return false;
    }
    
    // Non-empty string is truthy
    !condition.is_empty()
}

/// hash(value)
/// Generates a deterministic hash of the input value
fn evaluate_hash(args: &[String]) -> Result<String> {
    if args.is_empty() {
        anyhow::bail!("hash requires 1 argument: hash(value)");
    }
    
    let value = &args[0];
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    let hash = hasher.finish();
    
    // Return as hex string
    Ok(format!("{:016x}", hash))
}

/// exclude(csv_path:col, excluded_value)
/// Selects a value from csv_path:col that is not equal to excluded_value
async fn evaluate_exclude(args: &[String], index: usize) -> Result<String> {
    if args.len() < 2 {
        anyhow::bail!("exclude requires 2 arguments: exclude(source:column, excluded_value)");
    }
    
    let source_spec = &args[0];
    let excluded = &args[1];
    
    // Parse source spec: "file.csv:column" or "file.txt"
    // Use rsplit_once to handle Windows paths with drive letters (e.g., C:\path\file.csv:column)
    let (path, column) = if let Some((p, c)) = source_spec.rsplit_once(':') {
        // Check if the left part looks like a file path (not just a drive letter)
        // If p ends with a file extension, treat c as column name
        // Otherwise, this might be a Windows drive letter
        if p.ends_with(".csv") || p.ends_with(".txt") {
            (p.to_string(), Some(c.to_string()))
        } else {
            // No column specified, whole string is the path
            (source_spec.clone(), None)
        }
    } else {
        (source_spec.clone(), None)
    };
    
    if path.ends_with(".csv") {
        // CSV source
        let cached = {
            let cache = CSV_CACHE.read().await;
            cache.get(&path).cloned()
        };
        
        let rows = match cached {
            Some(rows) => rows,
            None => {
                let loaded = load_csv_file(&path).await?;
                let mut cache = CSV_CACHE.write().await;
                cache.insert(path.clone(), loaded.clone());
                loaded
            }
        };
        
        let col_name = column.as_deref().unwrap_or_else(|| {
            rows.first().and_then(|r| r.keys().next()).map(|s| s.as_str()).unwrap_or("")
        });
        
        // Get all non-excluded values
        let available: Vec<&String> = rows.iter()
            .filter_map(|row| row.get(col_name))
            .filter(|v| *v != excluded)
            .collect();
        
        if available.is_empty() {
            debug!("exclude: no available values after excluding '{}'", excluded);
            return Ok(String::new());
        }
        
        Ok(available[index % available.len()].clone())
    } else {
        // Text file source
        let values = load_text_file(&path).await?;
        let available: Vec<&String> = values.iter()
            .filter(|v| *v != excluded)
            .collect();
        
        if available.is_empty() {
            return Ok(String::new());
        }
        
        Ok(available[index % available.len()].clone())
    }
}

/// default(value, default_value)
/// Returns value if non-empty, otherwise default_value
fn evaluate_default(args: &[String]) -> Result<String> {
    if args.len() < 2 {
        anyhow::bail!("default requires 2 arguments: default(value, default_value)");
    }
    
    let value = &args[0];
    let default = &args[1];
    
    Ok(if value.is_empty() { default.clone() } else { value.clone() })
}

/// Parse field substitution arguments and load data
/// Supports both individual -f args and comma-separated: -f "a:x,b:y,c:z"
pub async fn setup_field_substitutions(
    field_args: &[String]
) -> Result<HashMap<String, FieldSource>> {
    let mut substitutions = HashMap::new();
    
    // Expand comma-separated field definitions
    let expanded_args = expand_field_args(field_args);
    
    for arg in expanded_args {
        if let Some((field_name, source_path)) = arg.split_once(':') {
            let field_source = if source_path.ends_with(".csv") && !source_path.contains('(') {
                // Parse CSV file (but not if it's part of a function call)
                debug!("Loading CSV file for field '{}': {}", field_name, source_path);
                let csv_data = load_csv_file(source_path).await?;
                FieldSource::Csv { 
                    path: source_path.to_string(),
                    rows: csv_data,
                }
            } else if Path::new(source_path).exists() && !source_path.contains('(') {
                // Load text file (one value per line), but not if it looks like a function
                debug!("Loading text file for field '{}': {}", field_name, source_path);
                let values = load_text_file(source_path).await?;
                FieldSource::File {
                    path: source_path.to_string(),
                    values,
                }
            } else if is_known_generator(source_path) {
                // Known generator type
                debug!("Setting up generator for field '{}': {}", field_name, source_path);
                FieldSource::Generator {
                    generator_type: source_path.to_string(),
                    config: None,
                }
            } else if let Some(func) = parse_function(source_path) {
                // Function call: lookup(...), if(...), hash(...), exclude(...), etc.
                debug!("Using function '{}' for field '{}': {}", func.name, field_name, source_path);
                FieldSource::Function {
                    name: func.name,
                    args: func.args,
                }
            } else if source_path.contains("{{") {
                // Expression referencing other fields: "{{amount}}*0.05" or "{{amount}}-{{fee}}"
                debug!("Using expression for field '{}': {}", field_name, source_path);
                FieldSource::Expression {
                    template: source_path.to_string(),
                }
            } else {
                // Treat as inline literal value
                debug!("Using literal value for field '{}': {}", field_name, source_path);
                FieldSource::Literal {
                    value: source_path.to_string(),
                }
            };
            
            substitutions.insert(field_name.to_string(), field_source);
        } else {
            anyhow::bail!("Invalid field substitution format: '{}'. Expected 'field_name:value' or 'field_name:/path/to/file'", arg);
        }
    }
    
    info!("Loaded substitutions for {} fields", substitutions.len());
    Ok(substitutions)
}

/// Expand comma-separated field definitions into individual args
/// Handles cases like: "a:file.csv,b:{{x}}*0.5,c:literal"
/// Preserves commas within values by only splitting on ",fieldname:" patterns
fn expand_field_args(field_args: &[String]) -> Vec<String> {
    let mut expanded = Vec::new();
    
    for arg in field_args {
        // Quick check: if no comma, just use as-is
        if !arg.contains(',') {
            expanded.push(arg.clone());
            continue;
        }
        
        // Split on comma, then reconstruct field definitions
        // A field definition starts with "name:" where name is alphanumeric/underscore
        let mut current_field = String::new();
        let parts: Vec<&str> = arg.split(',').collect();
        
        for (i, part) in parts.iter().enumerate() {
            if i == 0 {
                // First part is always a field definition
                current_field = part.to_string();
            } else if looks_like_field_start(part) {
                // This looks like a new field definition, save previous and start new
                if !current_field.is_empty() {
                    expanded.push(current_field);
                }
                current_field = part.to_string();
            } else {
                // This is a continuation of the previous value (comma was part of value)
                current_field.push(',');
                current_field.push_str(part);
            }
        }
        
        // Don't forget the last field
        if !current_field.is_empty() {
            expanded.push(current_field);
        }
    }
    
    expanded
}

/// Check if a string looks like the start of a field definition (name:...)
fn looks_like_field_start(s: &str) -> bool {
    if let Some((name, _value)) = s.split_once(':') {
        // Field name should be alphanumeric with underscores, no spaces
        !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
    } else {
        false
    }
}

/// Load CSV file and parse into rows
async fn load_csv_file(path: &str) -> Result<Vec<HashMap<String, String>>> {
    let content = fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read CSV file: {}", path))?;
    
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        anyhow::bail!("CSV file is empty: {}", path);
    }
    
    // Parse header row
    let headers: Vec<String> = lines[0]
        .split(',')
        .map(|h| h.trim().to_string())
        .collect();
    
    let mut rows = Vec::new();
    
    // Parse data rows
    for (line_num, line) in lines.iter().skip(1).enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        
        let values: Vec<&str> = line.split(',').map(|v| v.trim()).collect();
        
        if values.len() != headers.len() {
            anyhow::bail!("CSV row {} has {} values but {} headers expected", 
                         line_num + 2, values.len(), headers.len());
        }
        
        let mut row = HashMap::new();
        for (header, value) in headers.iter().zip(values.iter()) {
            row.insert(header.clone(), value.to_string());
        }
        rows.push(row);
    }
    
    debug!("Loaded CSV with {} rows and {} columns", rows.len(), headers.len());
    Ok(rows)
}

/// Load text file (one value per line)
async fn load_text_file(path: &str) -> Result<Vec<String>> {
    let content = fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read text file: {}", path))?;
    
    let values: Vec<String> = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
        .collect();
    
    if values.is_empty() {
        anyhow::bail!("Text file is empty: {}", path);
    }
    
    debug!("Loaded {} values from text file", values.len());
    Ok(values)
}

/// Generate requests with field substitutions
pub async fn generate_requests_with_substitutions(
    template_requests: Vec<ParsedRequest>,
    field_substitutions: HashMap<String, FieldSource>,
    total_requests: usize,
    substitution_strategy: &str,
    repeat_per_row: usize,
    cycles: usize,
    amount_config: Option<AmountProgression>,
) -> Result<Vec<ParsedRequest>> {
    if field_substitutions.is_empty() && amount_config.is_none() {
        // No substitutions needed, just replicate templates
        let mut requests = Vec::new();
        for i in 0..total_requests {
            let template = &template_requests[i % template_requests.len()];
            requests.push(template.clone());
        }
        return Ok(requests);
    }
    
    match substitution_strategy {
        "one-to-one" => generate_one_to_one(template_requests, field_substitutions, total_requests, amount_config).await,
        "one-to-many" => generate_one_to_many(template_requests, field_substitutions, total_requests).await,
        "sequential" => generate_sequential(template_requests, field_substitutions, repeat_per_row, cycles, amount_config).await,
        _ => anyhow::bail!("Invalid substitution strategy: {}", substitution_strategy),
    }
}

/// Generate requests with 1-to-1 mapping (index = n)
async fn generate_one_to_one(
    template_requests: Vec<ParsedRequest>,
    field_substitutions: HashMap<String, FieldSource>,
    total_requests: usize,
    amount_config: Option<AmountProgression>,
) -> Result<Vec<ParsedRequest>> {
    let mut requests = Vec::new();
    
    for request_index in 0..total_requests {
        let template = &template_requests[request_index % template_requests.len()];
        let mut request = template.clone();
        
        // For one-to-one, treat each request as its own "cycle" for amount progression
        let amount_value = amount_config.as_ref().map(|cfg| cfg.amount_for_cycle(request_index));
        
        // Apply substitutions
        substitute_request_fields(&mut request, &field_substitutions, request_index, amount_value).await?;
        
        requests.push(request);
    }
    
    Ok(requests)
}

/// Generate requests with 1-to-many mapping (all combinations)
async fn generate_one_to_many(
    template_requests: Vec<ParsedRequest>,
    field_substitutions: HashMap<String, FieldSource>,
    target_requests: usize,
) -> Result<Vec<ParsedRequest>> {
    let mut requests = Vec::new();
    let mut combination_index = 0;
    
    // Calculate total combinations available
    let total_combinations = calculate_total_combinations(&field_substitutions);
    
    debug!("Generating one-to-many with {} total combinations", total_combinations);
    
    for _ in 0..target_requests {
        let template = &template_requests[combination_index % template_requests.len()];
        let mut request = template.clone();
        
        // Apply substitutions using combination index (no amount progression for one-to-many)
        substitute_request_fields(&mut request, &field_substitutions, combination_index, None).await?;
        
        requests.push(request);
        combination_index += 1;
        
        // Cycle through combinations
        if combination_index >= total_combinations {
            combination_index = 0;
        }
    }
    
    Ok(requests)
}

/// Generate requests with sequential round-robin pattern
/// Each row is repeated N times before moving to the next row.
/// The entire sequence is repeated for the specified number of cycles.
/// 
/// Example: 3 rows, repeat_per_row=5, cycles=2
///   Row 0 x5, Row 1 x5, Row 2 x5, Row 0 x5, Row 1 x5, Row 2 x5 = 30 requests
async fn generate_sequential(
    template_requests: Vec<ParsedRequest>,
    field_substitutions: HashMap<String, FieldSource>,
    repeat_per_row: usize,
    cycles: usize,
    amount_config: Option<AmountProgression>,
) -> Result<Vec<ParsedRequest>> {
    let mut requests = Vec::new();
    
    // Determine the number of rows from the first CSV/File source
    let num_rows = field_substitutions.values()
        .find_map(|source| match source {
            FieldSource::Csv { rows, .. } => Some(rows.len()),
            FieldSource::File { values, .. } => Some(values.len()),
            _ => None,
        })
        .unwrap_or(1);
    
    let repeat_per_row = repeat_per_row.max(1);
    let cycles = cycles.max(1);
    
    // Log amount progression if configured
    if let Some(ref cfg) = amount_config {
        info!(
            "Sequential strategy: {} rows × {} repeats × {} cycles = {} requests",
            num_rows, repeat_per_row, cycles, num_rows * repeat_per_row * cycles
        );
        info!(
            "Amount progression: base=${:.2}, progression={:?}",
            cfg.base_amount, cfg.progression
        );
        for c in 0..cycles {
            info!("  Cycle {}: ${:.2}", c + 1, cfg.amount_for_cycle(c));
        }
    } else {
        info!(
            "Sequential strategy: {} rows × {} repeats × {} cycles = {} requests",
            num_rows, repeat_per_row, cycles, num_rows * repeat_per_row * cycles
        );
    }
    
    for cycle in 0..cycles {
        // Calculate amount for this cycle
        let amount_value = amount_config.as_ref().map(|cfg| cfg.amount_for_cycle(cycle));
        
        for row_index in 0..num_rows {
            for _repeat in 0..repeat_per_row {
                let template = &template_requests[row_index % template_requests.len()];
                let mut request = template.clone();
                
                // Apply substitutions using row_index (not request index)
                substitute_request_fields(&mut request, &field_substitutions, row_index, amount_value).await?;
                
                requests.push(request);
            }
        }
    }
    
    Ok(requests)
}

/// Calculate total number of value combinations
fn calculate_total_combinations(field_substitutions: &HashMap<String, FieldSource>) -> usize {
    let mut total = 1;
    
    for source in field_substitutions.values() {
        let count = match source {
            FieldSource::File { values, .. } => values.len(),
            FieldSource::Csv { rows, .. } => rows.len(),
            FieldSource::Generator { .. } => 1000000, // Generators are effectively infinite
            FieldSource::Literal { .. } => 1, // Literals are always the same value
            FieldSource::Expression { .. } => 1, // Expressions are calculated, not iterated
            FieldSource::Function { .. } => 1, // Functions are calculated, not iterated
        };
        total *= count;
        
        // Prevent overflow and unreasonably large combinations
        if total > 1_000_000 {
            return 1_000_000;
        }
    }
    
    total
}

/// Apply field substitutions to a request (async version)
/// amount_value: Optional amount for dynamic progression (calculated from base + progression)
async fn substitute_request_fields(
    request: &mut ParsedRequest,
    field_substitutions: &HashMap<String, FieldSource>,
    index: usize,
    amount_value: Option<f64>,
) -> Result<()> {
    // Convert request body to string for substitution
    let body_str = String::from_utf8_lossy(&request.body);
    let mut modified_body = body_str.to_string();
    
    // Get URL as string for path/query substitution
    let mut url_string = request.url.to_string();
    // Url parsing percent-encodes braces in path placeholders ({{field}} -> %7B%7Bfield%7D%7D).
    // Normalize common encoded forms so placeholder replacement works for dynamic URL segments.
    url_string = url_string
        .replace("%7B%7B", "{{")
        .replace("%7b%7b", "{{")
        .replace("%7D%7D", "}}")
        .replace("%7d%7d", "}}");
    
    // Build dependency graph for proper resolution order
    // The graph is used to determine field evaluation order, but multi-pass
    // evaluation handles chained dependencies automatically
    let _dep_graph = DependencyGraph::build(field_substitutions);
    
    // PASS 1: Build a map of all non-dependent substitutions
    let mut all_substitutions: HashMap<String, String> = HashMap::new();
    let mut pending_expressions: Vec<(String, String)> = Vec::new();
    let mut pending_functions: Vec<(String, ParsedFunction)> = Vec::new();
    
    for (field_name, field_source) in field_substitutions {
        match field_source {
            FieldSource::Expression { template } => {
                // Defer expression evaluation until after other values are resolved
                pending_expressions.push((field_name.clone(), template.clone()));
            }
            FieldSource::Function { name, args } => {
                // Defer function evaluation until dependencies are resolved
                pending_functions.push((field_name.clone(), ParsedFunction { 
                    name: name.clone(), 
                    args: args.clone() 
                }));
            }
            FieldSource::Csv { rows, .. } => {
                // For CSV sources, add all column values
                if let Some(row) = rows.get(index % rows.len()) {
                    for (col_name, col_value) in row {
                        all_substitutions.insert(col_name.clone(), col_value.clone());
                    }
                }
            }
            _ => {
                let value = get_substitution_value(field_source, index)?;
                all_substitutions.insert(field_name.clone(), value);
            }
        }
    }
    
    // Apply amount progression if provided
    if let Some(amount) = amount_value {
        all_substitutions.insert("amount".to_string(), format!("{:.2}", amount));
    }
    
    // PASS 2: Evaluate expressions and functions in dependency order
    // Use multiple passes to handle expressions/functions that depend on other expressions
    let max_passes = 10; // Prevent infinite loops
    for _pass in 0..max_passes {
        let mut any_resolved = false;
        
        // Process expressions
        let mut remaining_expressions = Vec::new();
        for (field_name, template) in pending_expressions.drain(..) {
            let mut resolved = template.clone();
            
            // Substitute field references in the expression
            for (name, value) in &all_substitutions {
                let placeholder = format!("{{{{{}}}}}", name);
                resolved = resolved.replace(&placeholder, value);
            }
            
            // Check if all placeholders are resolved (no remaining {{ }})
            if !resolved.contains("{{") {
                // Try to evaluate as math expression, otherwise use as literal
                let final_value = if let Some(result) = evaluate_math_expression(&resolved) {
                    format!("{:.2}", result)
                } else {
                    resolved
                };
                
                all_substitutions.insert(field_name, final_value);
                any_resolved = true;
            } else {
                // Still has unresolved references, try again next pass
                remaining_expressions.push((field_name, template));
            }
        }
        pending_expressions = remaining_expressions;
        
        // Process functions
        let mut remaining_functions = Vec::new();
        for (field_name, func) in pending_functions.drain(..) {
            // Check if all dependencies are resolved
            let deps_resolved = func.args.iter().all(|arg| {
                match arg {
                    FunctionArg::FieldRef(field) => {
                        is_builtin_generator(field) || all_substitutions.contains_key(field)
                    }
                    FunctionArg::Literal(s) => {
                        // Check if literal contains unresolved refs
                        !s.contains("{{") || s.split("{{").skip(1).all(|part| {
                            if let Some(end) = part.find("}}") {
                                let field = &part[..end];
                                is_builtin_generator(field) || all_substitutions.contains_key(field)
                            } else {
                                true
                            }
                        })
                    }
                    FunctionArg::Function { .. } => false, // Nested functions need resolution
                }
            });
            
            if deps_resolved {
                // Evaluate the function
                match evaluate_function(&func, &all_substitutions, index).await {
                    Ok(value) => {
                        all_substitutions.insert(field_name, value);
                        any_resolved = true;
                    }
                    Err(e) => {
                        warn!("Failed to evaluate function '{}': {}", func.name, e);
                        all_substitutions.insert(field_name, String::new());
                    }
                }
            } else {
                remaining_functions.push((field_name, func));
            }
        }
        pending_functions = remaining_functions;
        
        if (pending_expressions.is_empty() && pending_functions.is_empty()) || !any_resolved {
            break;
        }
    }
    
    // Insert any remaining unresolved expressions as-is
    for (field_name, template) in pending_expressions {
        warn!("Unresolved expression for field '{}': {}", field_name, template);
        all_substitutions.insert(field_name, template);
    }
    
    // Insert any remaining unresolved functions as error
    for (field_name, func) in pending_functions {
        warn!("Unresolved function for field '{}': {}", field_name, func.name);
        all_substitutions.insert(field_name, String::new());
    }
    
    // Apply all substitutions to body and URL
    for (field_name, substitution_value) in &all_substitutions {
        let field_placeholder = format!("{{{{{}}}}}", field_name);
        let encoded_field_placeholder_upper = format!("%7B%7B{}%7D%7D", field_name);
        let encoded_field_placeholder_lower = format!("%7b%7b{}%7d%7d", field_name);
        modified_body = modified_body.replace(&field_placeholder, substitution_value);
        url_string = url_string.replace(&field_placeholder, substitution_value);
        url_string = url_string.replace(&encoded_field_placeholder_upper, substitution_value);
        url_string = url_string.replace(&encoded_field_placeholder_lower, substitution_value);
        
        // Also check for JSON field replacements
        let json_field = format!("\"{}\":", field_name);
        if modified_body.contains(&json_field) {
            // For JSON numeric values, don't add quotes
            if substitution_value.parse::<f64>().is_ok() {
                let json_placeholder = format!("\"{}\": \"{{{}}}\"", field_name, field_name);
                let json_replacement = format!("\"{}\": {}", field_name, substitution_value);
                modified_body = modified_body.replace(&json_placeholder, &json_replacement);
            }
        }
    }
    
    // Apply substitutions to headers
    let mut new_headers = reqwest::header::HeaderMap::new();
    for (name, value) in request.headers.iter() {
        let value_str = value.to_str().unwrap_or_default().to_string();
        let mut new_value = value_str.clone();
        
        // Apply all substitutions to header value
        for (field_name, substitution_value) in &all_substitutions {
            let field_placeholder = format!("{{{{{}}}}}", field_name);
            new_value = new_value.replace(&field_placeholder, substitution_value);
        }
        
        // Apply built-in generators to header value
        new_value = apply_builtin_generators(new_value, index);
        
        if let Ok(header_value) = reqwest::header::HeaderValue::from_str(&new_value) {
            new_headers.insert(name.clone(), header_value);
        }
    }
    request.headers = new_headers;
    
    // Apply built-in variable generators to body and URL
    modified_body = apply_builtin_generators(modified_body, index);
    url_string = apply_builtin_generators(url_string, index);
    
    // Update the request URL if it changed
    if url_string != request.url.to_string() {
        request.url = url_string.parse()
            .with_context(|| format!("Invalid URL after substitution: {}", url_string))?;
    }
    
    // Update both body and body_type with the modified content
    // This ensures Content-Length is calculated correctly from the actual substituted body
    let body_bytes = modified_body.into_bytes();
    request.body = body_bytes.clone();
    request.body_type = RequestBody::Raw(body_bytes);
    
    Ok(())
}

/// Get substitution value for a field at given index
fn get_substitution_value(field_source: &FieldSource, index: usize) -> Result<String> {
    match field_source {
        FieldSource::File { values, .. } => {
            Ok(values[index % values.len()].clone())
        }
        FieldSource::Csv { rows, .. } => {
            let row = &rows[index % rows.len()];
            // For CSV, return the first column value by default
            // In a more advanced implementation, you'd specify which column
            if let Some(first_value) = row.values().next() {
                Ok(first_value.clone())
            } else {
                anyhow::bail!("CSV row has no values");
            }
        }
        FieldSource::Generator { generator_type, .. } => {
            generate_value(generator_type, index)
        }
        FieldSource::Literal { value } => {
            Ok(value.clone())
        }
        FieldSource::Expression { template } => {
            // Expressions are evaluated separately in substitute_request_fields
            // Return the template as-is (will be resolved later)
            Ok(template.clone())
        }
        FieldSource::Function { name, .. } => {
            // Functions are evaluated separately in substitute_request_fields
            // Return a placeholder indicating it needs async evaluation
            Ok(format!("__PENDING_FUNCTION_{}__", name))
        }
    }
}

/// Apply built-in variable generators
fn apply_builtin_generators(mut body: String, index: usize) -> String {
    // UUID generator
    body = body.replace("{{UUID}}", &Uuid::new_v4().to_string());
    
    // Timestamp generators
    let now = Utc::now();
    body = body.replace("{{TIMESTAMP}}", &now.timestamp().to_string());
    body = body.replace("{{TIMESTAMP_MS}}", &now.timestamp_millis().to_string());
    body = body.replace("{{ISO_TIMESTAMP}}", &now.to_rfc3339());
    
    // Sequence number
    body = body.replace("{{SEQUENCE}}", &index.to_string());
    
    // Random generators
    let mut rng = rand::thread_rng();
    
    // Simple random int (0-1000)
    body = body.replace("{{RANDOM_INT}}", &rng.gen_range(0..1000).to_string());
    
    // Random amount for financial testing
    let random_amount: f64 = rng.gen_range(1.0..1000.0);
    body = body.replace("{{RANDOM_AMOUNT}}", &format!("{:.2}", random_amount));
    
    // Random user ID
    body = body.replace("{{RANDOM_USER}}", &format!("user{}", rng.gen_range(1..1000)));
    
    body
}

/// Check if a string is a known generator type
fn is_known_generator(value: &str) -> bool {
    matches!(
        value.to_lowercase().as_str(),
        "uuid" | "timestamp" | "sequence" | "random_int" | "random_amount"
    )
}

/// Generate value using specified generator
fn generate_value(generator_type: &str, index: usize) -> Result<String> {
    match generator_type.to_lowercase().as_str() {
        "uuid" => Ok(Uuid::new_v4().to_string()),
        "timestamp" => Ok(Utc::now().timestamp().to_string()),
        "sequence" => Ok(index.to_string()),
        "random_int" => Ok(rand::thread_rng().gen_range(0..1000).to_string()),
        "random_amount" => {
            let amount: f64 = rand::thread_rng().gen_range(1.0..1000.0);
            Ok(format!("{:.2}", amount))
        }
        // This shouldn't be reached since we check is_known_generator first
        _ => Ok(generator_type.to_string()),
    }
}

