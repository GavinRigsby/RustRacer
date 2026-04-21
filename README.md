# RustRace - HTTP Race Condition Testing Tool

[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

**RustRace** is a high-performance concurrent HTTP testing tool designed to detect race conditions in web applications. It launches precisely synchronized HTTP requests with microsecond timing precision to identify resource contention and race condition vulnerabilities.

## 🎯 Purpose

Race conditions in web applications can lead to serious security vulnerabilities:
- **Double spending** in payment systems
- **Inventory overselling** in e-commerce
- **Privilege escalation** through concurrent account modifications
- **Data corruption** from simultaneous database updates

RustRace helps identify these vulnerabilities by sending multiple concurrent requests with minimal timing variance.

## ⚡ Features

- **Precise Synchronization**: Uses Rust's `tokio::sync::Barrier` for simultaneous request launches
- **Multiple Launch Patterns**: Barrier, burst, ramp, staggered, and Poisson distribution
- **Protocol Support**: HTTP/1.1, HTTP/2, HTTPS with automatic protocol detection
- **Connection Strategies**: Shared connection pools or fresh connections per request
- **Cookie/Session Support**: Automatic cookie persistence for session-based testing
- **Microsecond Timing**: High-precision latency measurement and statistical analysis
- **TOCTOU Detection**: Monitors JSON fields for duplicate values indicating race conditions
- **Timing Bucket Analysis**: Identifies optimal timing windows for race condition exploitation
- **Dynamic Requests**: Field substitution from CSV, text files, or inline literals
- **Flexible Input**: Parses raw HTTP requests (Burp Suite, OWASP ZAP exports)
- **Multiple Output Formats**: Human-readable console output and machine-readable JSON

## 🚀 Quick Start

### Installation

```bash
# Clone the repository
git clone https://github.com/your-username/rustrace.git
cd rustrace

# Build the tool
cargo build --release

# The binary will be at target/release/rustrace
```

### Test Against Vulnerable Examples

**1. Start the Test Server**
```bash
cd examples/test_servers
python flask_server.py
```

**2. Test Banking Race Condition with Variable Substitution**
```bash
# Test with field substitution from CSV (account data) and text file (amounts)
rustrace -r examples/requests/dynamic/variable_substitution_demo.http -t 20 -n 40 -c fresh \
  -f "account_id:examples/field_data/accounts.csv" \
  -f "amount:examples/field_data/transfer_amounts.txt" \
  --substitution-strategy one-to-many

# Test with burst pattern (10 requests per wave, 100ms between waves)
rustrace -r examples/requests/static/bank_transfer_vulnerable.http -t 20 -n 40 -c fresh \
  --launch-pattern burst --pattern-config "wave_size:10,wave_delay:100ms"
```

**3. Test Inventory Race Condition with Staggered Launch**
```bash
# Test with staggered timing (1000μs between requests)
rustrace -r examples/requests/static/inventory_reserve_vulnerable.http -t 10 -n 15 -c fresh \
  -f "product_id:examples/field_data/product_ids.txt" \
  --launch-pattern staggered --pattern-config "offset_micros:1000"
```

**4. Advanced Patterns**
```bash
# Ramp pattern - gradually increasing request rate
rustrace -r examples/requests/static/bank_transfer_secure.http -t 10 -n 30 \
  --launch-pattern ramp --pattern-config "initial_delay:2s,increment:100ms"

# Poisson distribution - realistic user behavior
rustrace -r examples/requests/static/inventory_reserve_vulnerable.http -t 15 -n 50 \
  --launch-pattern poisson --pattern-config "lambda:5.0"
```

### Basic Usage

```bash
# Test for race conditions with 50 concurrent requests
./rustrace -r examples/requests/static/bank_transfer_vulnerable.http -t 50 -n 100

# Use fresh connections to isolate connection pooling effects
./rustrace -r examples/requests/static/inventory_reserve_vulnerable.http -t 20 -c fresh

# Export detailed metrics to JSON
./rustrace -r examples/requests/static/post_json.http -t 10 -n 50 -j results.json

# Reset server state between tests
curl -X POST http://localhost:8080/reset
```

## 🎯 Launch Patterns

RustRace supports multiple request launching strategies for different race condition testing scenarios:

### **Barrier Pattern** (default)
All requests wait at a synchronization barrier, then launch simultaneously for maximum race condition detection.
```bash
rustrace -r request.http --launch-pattern barrier
```
**When to use**: Classic race condition testing, double-spending vulnerabilities

### **Burst Pattern** 
Releases requests in waves with configurable delays between waves.
```bash
rustrace -r request.http --launch-pattern burst --pattern-config "wave_size:10,wave_delay:100ms"
```
**When to use**: Testing system behavior under bursty load, API rate limiting bypass

### **Ramp Pattern**
Gradually increases request rate, starting slow and ramping up.
```bash
rustrace -r request.http --launch-pattern ramp --pattern-config "initial_delay:2s,increment:100ms"
```
**When to use**: Load testing race conditions that emerge under increasing load

### **Staggered Pattern**
Launches requests with precise microsecond offsets.
```bash
rustrace -r request.http --launch-pattern staggered --pattern-config "offset_micros:1000"
```
**When to use**: Testing timing-sensitive race conditions, cache coherency issues

### **Poisson Pattern**
Models realistic user behavior using Poisson distribution for request timing.
```bash
rustrace -r request.http --launch-pattern poisson --pattern-config "lambda:5.0"
```
**When to use**: Testing race conditions under realistic user load patterns

## 🔄 Field Substitution & Variables

RustRace supports dynamic request modification with field substitution and built-in variable generators.

### **Built-in Variables**
Use these variables directly in your HTTP request templates:
- `{{UUID}}` - Unique identifier per request
- `{{TIMESTAMP}}` - Unix timestamp  
- `{{TIMESTAMP_MS}}` - Timestamp in milliseconds
- `{{ISO_TIMESTAMP}}` - ISO 8601 timestamp
- `{{SEQUENCE}}` - Incremental sequence number (0, 1, 2...)
- `{{RANDOM_INT}}` - Random integer (0-1000)
- `{{RANDOM_AMOUNT}}` - Random monetary amount (1.00-1000.00)
- `{{RANDOM_USER}}` - Random user ID (user1-user1000)

### **File-based Field Substitution**

**Text File Substitution** (one value per line):
```bash
rustrace -r request.http -f "account_id:accounts.txt" -f "amount:amounts.txt"
```

**CSV File Substitution** (structured data):
```bash  
rustrace -r request.http -f "account_data:accounts.csv"
```

**Inline Literal Values** (no file needed):
```bash
# Use a fixed value directly on the command line
rustrace -r request.http -f "amount:100" -f "currency:USD"
```

### **Substitution Strategies**

**One-to-One** (index = n): Each request gets values from the same index
```bash
rustrace -r request.http -f "account:accounts.txt" --substitution-strategy one-to-one
```

**One-to-Many** (all combinations): Cycles through all combinations of field values
```bash
rustrace -r request.http -f "account:accounts.txt" -f "amount:amounts.txt" --substitution-strategy one-to-many
```

### **Example Template Usage**

```http
POST /api/transfer HTTP/1.1
Host: bank.example.com
X-Request-ID: {{UUID}}
X-Timestamp: {{TIMESTAMP}}

{
  "from_account": "{{account_id}}",
  "to_account": "target_account", 
  "amount": {{amount}},
  "timestamp": {{ISO_TIMESTAMP}},
  "sequence": {{SEQUENCE}}
}
```

## 📝 Request File Format

RustRace accepts raw HTTP request files (compatible with Burp Suite exports):

```http
POST /api/v1/transfer HTTP/1.1
Host: api.bank.example.com
Authorization: Bearer eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9
Content-Type: application/json
Content-Length: 85

{"from_account": "123456", "to_account": "789012", "amount": 100.00, "currency": "USD"}
```

### Multiple Requests Per File

Separate multiple requests with `###`, `---`, or triple blank lines:

```http
GET /endpoint1 HTTP/1.1
Host: api.example.com
Accept: application/json

###

POST /endpoint2 HTTP/1.1
Host: api.example.com
Content-Type: application/json

{"test": "data"}
```

> **Note**: Single blank lines are used to separate headers from body. Use `###` or `---` as explicit request delimiters.

## 🎯 Advanced Usage Examples

### **Multi-Account Banking Race Condition Test**
Test double spending across multiple accounts with realistic amounts:
```bash
# Test with burst pattern and field substitution
rustrace -r examples/requests/dynamic/variable_substitution_demo.http \
  -f "account_id:examples/field_data/accounts.csv" \
  -f "amount:examples/field_data/transfer_amounts.txt" \
  --launch-pattern burst --pattern-config "wave_size:5,wave_delay:50ms" \
  --substitution-strategy one-to-many \
  -t 15 -n 50 -c fresh -j results.json
```

### **Realistic E-commerce Inventory Test**  
Simulate realistic user behavior with Poisson distribution:
```bash
rustrace -r examples/requests/static/inventory_reserve_vulnerable.http \
  -f "product_id:examples/field_data/product_ids.txt" \
  --launch-pattern poisson --pattern-config "lambda:8.0" \
  -t 20 -n 100 --substitution-strategy one-to-one
```

### **Microservice Race Condition Analysis**
Test with gradually increasing load to find race condition threshold:
```bash
rustrace -r examples/requests/static/post_json.http \
  --launch-pattern ramp --pattern-config "initial_delay:1s,increment:50ms" \
  -t 25 -n 75 -v -j ramp_analysis.json
```

## 🔧 Command Line Options

```
rustrace [OPTIONS] --request-file <FILE>

REQUIRED:
    -r, --request-file <FILE>     Path to raw HTTP request file (.http format)

REQUEST CONFIGURATION:
    -t, --threads <NUMBER>        Number of concurrent threads [default: 10]
    -n, --requests <NUMBER>       Total number of requests [default: 100]
    -T, --timeout <SECONDS>       Request timeout [default: 30]
    -c, --connection-mode <MODE>  'shared' or 'fresh' connections [default: shared]
    -H, --enable-http2            Force HTTP/2 protocol (default: HTTP/1.1)
    -K, --no-cookies              Disable cookie jar (cookies enabled by default)

LAUNCH PATTERNS:
    -p, --launch-pattern <PATTERN>  barrier | burst | ramp | staggered | poisson [default: barrier]
    -C, --pattern-config <CONFIG>   Pattern-specific config (see Launch Patterns section)

FIELD SUBSTITUTION:
    -f, --field-substitution <FIELD:SOURCE>  Field substitution (file, CSV, literal, or generator)
    -s, --substitution-strategy <STRATEGY>   'one-to-one' or 'one-to-many' [default: one-to-one]

VALIDATION:
    -W, --validation-request <FILE>  Post-test validation request file
    -D, --validation-delay <SECS>    Delay before validation [default: 2]

ANALYSIS:
    -A, --analyze-timing             Analyze timing buckets and recommend optimal offset
        --toctou-fields <FIELDS>     Comma-separated JSON fields to monitor for TOCTOU [default: balance,stock,quantity]

OUTPUT:
    -j, --json-output <FILE>      Export detailed metrics to JSON file
    -L, --log-responses           Log full HTTP response bodies (requires -vv)
    -v, --verbose                 Increase verbosity: -v (info), -vv (debug), -vvv (trace)
        --debug-requests <N>      Print first N generated requests and exit (no execution)

HELP:
    -h, --help                   Print help information
    -V, --version                Print version
```

## 📊 Output Interpretation

### Console Output

```
🏁 RustRace Results Summary
═══════════════════════════════════════
📊 Request Statistics:
   Total Requests:     100
   Successful:         98 (98.0%)
   Failed:             2
   Execution Time:     1,250.45ms
   Throughput:         80 requests/sec

⏱️  Timing Analysis (Race Condition Detection):
   Min Latency:        1,230μs
   Max Latency:        45,670μs
   Mean Latency:       5,420μs
   Median (P50):       4,100μs
   95th Percentile:    12,500μs
   99th Percentile:    35,200μs
   Std Deviation:      8,750μs

🏁 Race Condition Analysis:
   ⚠️  HIGH timing variation detected (CV: 0.68)
      This could indicate resource contention or race conditions
```

### Race Condition Indicators

- **High Coefficient of Variation (>0.5)**: Indicates inconsistent response times, potentially due to resource contention
- **Timing Outliers**: Requests that take significantly longer might indicate lock contention
- **Error Clustering**: Multiple requests failing simultaneously could indicate race condition handling

## 📈 Timing Bucket Analysis

Use `-A` / `--analyze-timing` to analyze timing windows and find the optimal race condition timing:

```bash
rustrace -r bank_transfer.http -t 10 -n 1000 --launch-pattern ramp -A
```

This produces a timing bucket analysis showing which delay ranges have the highest race condition probability:

```
  Delay Range (μs)    │ Reqs │ Success │ Clobber │ Avg Resp (μs) │ Race Score
──────────────────────┼──────┼─────────┼─────────┼───────────────┼───────────
→      114 -      518 │  100 │     100 │   61.0% │       1175081 │ ██████████ 0.73
       519 -      758 │  100 │     100 │   69.0% │       1134325 │ ██████████ 0.78
       758 -     1311 │  100 │     100 │   66.0% │       1156952 │ █████████░ 0.76
...
      Peak Race Window: 519μs - 758μs (score: 0.78)
```

**Race Score Calculation**:
- **Clobber percentage (70% weight)**: Higher duplicate field values = more likely race condition
- **Success rate (30% weight)**: Requests must complete successfully to be exploitable

Use this to tune `staggered` pattern timing:
```bash
# Use the recommended offset from analysis
rustrace -r bank_transfer.http -t 10 -n 100 --launch-pattern staggered -C offset_micros:600
```

## 🔍 TOCTOU Detection

RustRace automatically detects Time-of-Check-Time-of-Use (TOCTOU) vulnerabilities by monitoring JSON response fields for duplicate values across concurrent requests.

### Default Monitored Fields
`balance`, `stock`, `quantity`, `remaining_stock`, `available_balance`

### Custom Field Monitoring
```bash
# Monitor specific fields for your API
rustrace -r api_request.http -t 10 -n 50 --toctou-fields "credits,points,inventory_count"
```

### How It Works
When multiple requests return the same field value (e.g., `"balance": 1000`), it indicates they read the same state before any writes completed - a classic TOCTOU race.

```
💰 Field Clobbering Detected: 'balance'
   ⚠️  Value 900.00 returned by 4 requests: [2, 5, 7, 12]
   🔴 This indicates TOCTOU: multiple operations read same initial value
```

## 🔊 Verbosity Levels

Control output detail with `-v` flags:

| Flag | Level | What You See |
|------|-------|--------------|
| (none) | warn | Errors only |
| `-v` | info | Execution progress, summary |
| `-vv` | debug | Individual request responses (with `-L`), detailed timing |
| `-vvv` | trace | Everything including internal operations |

```bash
# Normal run with progress info
rustrace -r request.http -t 10 -n 50 -v

# Debug mode with response bodies
rustrace -r request.http -t 10 -n 50 -vv -L

# Full trace for troubleshooting
rustrace -r request.http -t 10 -n 50 -vvv
```

## 🍪 Cookie & Session Support

RustRace maintains a cookie jar by default, automatically persisting cookies across requests:

- **Set-Cookie headers** are captured and stored
- **Subsequent requests** include stored cookies
- **Session-based testing** works out of the box

```bash
# Cookies enabled (default) - good for session-based race conditions
rustrace -r login_then_transfer.http -t 10 -n 50

# Disable cookies for stateless testing
rustrace -r stateless_api.http -t 10 -n 50 -K
```

## 🐛 Debug Mode

Preview generated requests without executing them:

```bash
# Show first 3 requests with variable substitution applied
rustrace -r template.http -f "account:accounts.csv" --debug-requests 3
```

Output shows the fully substituted request:
```
═══════════════════════════════════════
Request #1
═══════════════════════════════════════
POST /api/transfer HTTP/1.1
Host: api.example.com
Content-Type: application/json

{"from_account": "ACC001", "amount": 100}

Debug mode: exiting without executing requests.
```

## 🏦 Example Use Cases

### Included Vulnerable Test Servers
RustRace includes a Flask test server demonstrating race condition vulnerabilities:

**Banking Double Spending** (`/vulnerable_bank_transfer`)
- Classic check-then-act race condition
- No atomic transactions or locking
- 10ms processing delay increases race window
- Test with: `rustrace -r examples/requests/static/bank_transfer_vulnerable.http -t 20 -n 40 -c fresh`

**Inventory Overselling** (`/vulnerable_inventory`)  
- Separate availability check and reservation
- Delay between operations
- Allows reserving more items than in stock
- Test with: `rustrace -r examples/requests/static/inventory_reserve_vulnerable.http -t 10 -n 15 -c fresh`

**Secure Counterparts** 
- `/secure_bank_transfer` - Uses thread locking for atomic operations
- `/secure_inventory` - Atomic check-and-reserve with proper locking

**Reset State Between Tests**
```bash
curl -X POST http://localhost:8080/reset
```

### Banking Transfer Race Condition

```bash
# Test double-spending vulnerability
./rustrace -r examples/requests/static/bank_transfer_vulnerable.http -t 10 -n 20 -c fresh
```

Look for:
- Multiple successful transfers when only one should succeed
- Database constraint violations
- Inconsistent account balances

### E-commerce Inventory Race

```bash
# Test inventory overselling
./rustrace -r examples/requests/static/inventory_reserve_vulnerable.http -t 50 -n 100
```

Look for:
- More reservations than available inventory
- Negative stock quantities
- Inconsistent reservation responses

## 🔬 Technical Details

### Synchronization Strategy

RustRace uses Rust's `tokio::sync::Barrier` to ensure all requests start as simultaneously as possible:

1. **Barrier Wait**: All request tasks wait at a synchronization barrier
2. **Simultaneous Release**: All tasks proceed at exactly the same time
3. **Precise Timing**: Microsecond-precision measurements begin immediately after barrier release

### Connection Handling

- **Shared Mode** (default): Uses connection pooling for realistic testing
- **Fresh Mode**: Creates new connections per request to isolate connection effects

### Protocol Support

- **HTTP/1.1**: Full support with keepalive optimization
- **HTTP/2**: Automatic multiplexed concurrent streams
- **HTTPS**: TLS/SSL with automatic certificate validation

## ⚙️ Building from Source

Requirements:
- Rust 1.70+ (2021 edition)
- Cargo

```bash
git clone https://github.com/your-username/rustrace.git
cd rustrace
cargo build --release
```

## 🧪 Testing

```bash
# Run unit tests
cargo test

# Run integration tests (requires internet)
cargo test --features integration-tests

# Test with example files
./target/release/rustrace -r examples/requests/static/post_json.http -t 5 -n 10
```

## 📚 Dependencies

- **reqwest**: HTTP client with full protocol support
- **tokio**: Async runtime for high-concurrency operations  
- **clap**: Command-line argument parsing
- **statrs**: Statistical analysis of timing data
- **hdrhistogram**: High-precision latency histograms

## 📁 Project Structure

- `src/` - Core RustRace implementation
  - `main.rs` - CLI entry point with launch pattern support
  - `executor.rs` - Concurrent execution engine with multiple patterns
  - `parser.rs` - HTTP request file parsing
  - `variables.rs` - Field substitution and variable generation
  - `client.rs` - HTTP client configuration
  - `metrics.rs` - Timing analysis and race condition detection
- `examples/` - Example requests and test data
  - `requests/static/` - Fixed HTTP request files (no variables)
  - `requests/dynamic/` - HTTP requests with {{variable}} templates
  - `field_data/` - CSV and text files for field substitution
  - `test_servers/` - Flask test server with vulnerable/secure endpoints
- `tests/` - Integration and unit tests

## 🤝 Contributing

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Commit your changes (`git commit -m 'Add amazing feature'`)
4. Push to the branch (`git push origin feature/amazing-feature`)
5. Open a Pull Request

## ⚠️ Ethical Usage

RustRace is designed for:
- **Security testing** of your own applications
- **Penetration testing** with proper authorization
- **Load testing** race condition scenarios

**DO NOT** use this tool against systems you don't own or without explicit permission.

## 📄 License

MIT License - see [LICENSE](LICENSE) file for details.

## 🙏 Acknowledgments

- Rust community for excellent async/concurrency primitives
- reqwest contributors for robust HTTP client implementation
- Security researchers who identify and document race condition vulnerabilities

---

**Happy race condition hunting! 🏁**