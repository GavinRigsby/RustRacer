# Race Condition Test Servers

This directory contains server examples demonstrating race condition vulnerabilities and their secure counterparts for testing with RustRace.

## ⚠️ CRITICAL: Concurrency Requirements

**PHP Development Server is NOT suitable for race condition testing!**

PHP's `php -S` development server is **single-threaded** and can only handle one request at a time. When RustRacer sends multiple concurrent requests, you get:
```
[501]: NOTIMPLEMENTED * - No such file or directory  ❌
```

## ✅ SOLUTION: Use Flask Server

### Quick Setup (Choose One):

**Option 1: Automatic setup**
```bash
# From project root - installs everything and starts server
.\setup-concurrent-server.bat
```

**Option 2: Flask development server**
```bash
.\start-flask-server.bat
```

**Option 3: Gunicorn production server**
```bash  
.\start-gunicorn-server.bat
```

### Why Flask Works:
- ✅ **Multi-threaded**: Handles concurrent requests properly
- ✅ **Race condition friendly**: Perfect for testing concurrent behavior
- ✅ **Compatible URLs**: Supports both `/endpoint.php` and `/endpoint` formats
- ✅ **Intentional vulnerabilities**: Designed to demonstrate race conditions

### Verify Setup:
```bash
.\test-server-connection.bat
```

## 🧪 Testing Concurrent Behavior

With the Flask server running, your VS Code debug configurations will work:

```bash
# This will now work properly (was failing with PHP server)
cargo run -- -r ../bank_transfer_vulnerable.http -t 5 -n 20 --launch-pattern barrier
```

## 📊 Server Comparison

| Server | Concurrent Requests | Race Testing | Setup |
|--------|-------------------|-------------|-------|
| **PHP `php -S`** | ❌ Single-threaded | ❌ 501 errors | ❌ Fails |
| **Flask** | ✅ Multi-threaded | ✅ Perfect | ✅ Simple |
| **Gunicorn** | ✅ Multi-worker | ✅ Production-grade | ✅ Scalable |

## 📋 Server Logs Should Show:

## 📋 Server Logs Should Show:
```
PHP 8.x Development Server (http://localhost:8080) started
[timestamp] [::1]:port [200]: GET / - Connection closed
[timestamp] [::1]:port [200]: POST /vulnerable_bank_transfer.php - Connection closed
```

**NOT:**
```
[501]: NOTIMPLEMENTED * - No such file or directory  ❌
```

## 🏦 Banking Transfer Examples

### Vulnerable: `vulnerable_bank_transfer.php`
**Race Condition**: Check-then-act pattern allows double spending

**Vulnerabilities:**
- No atomic transactions
- Time gap between balance check and deduction (100ms delay)
- No locking mechanism
- Separate read-modify-write operations

**Test Command:**
```bash
# Test double spending with 20 concurrent $100 transfers
rustrace -r ../bank_transfer_vulnerable.http -t 20 -n 40 -c fresh
```

**Expected Vulnerability**: Multiple transfers succeed even when balance is insufficient

### Secure: `secure_bank_transfer.php`
**Protection**: File locking ensures atomic operations

**Security Features:**
- Exclusive file locking
- Atomic balance check and deduction
- Proper error handling
- Transaction integrity

---

## 🛒 Inventory Examples

### Vulnerable: `vulnerable_inventory.php`
**Race Condition**: Inventory overselling when stock is low

**Vulnerabilities:**
- Check availability separately from reservation
- 150ms processing delay increases race window
- Non-atomic stock updates
- Multiple requests can reserve same item

**Test Command:**
```bash
# Test overselling with 10 concurrent reservations for 2-stock item
rustrace -r ../inventory_reserve_test.http -t 10 -n 15 -c fresh
```

**Expected Vulnerability**: More reservations than available stock

### Secure: `secure_inventory.php`
**Protection**: Atomic check-and-reserve operations

**Security Features:**
- File locking for inventory consistency
- Atomic availability check and reservation
- Proper error responses
- Transaction logging

---

## 🚀 Setup Instructions

### 1. PHP Server Setup
```bash
# Navigate to test servers directory
cd examples/test_servers

# Start PHP built-in server
php -S localhost:8080
```

### 2. Create Test HTTP Requests

**Bank Transfer Test** (`../bank_transfer_vulnerable.http`):
```http
POST /vulnerable_bank_transfer.php HTTP/1.1
Host: localhost:8080
Content-Type: application/json
Content-Length: 85

{"from_account": "user123", "to_account": "user456", "amount": 100.00}
```

**Inventory Test** (`../inventory_reserve_test.http`):
```http
PUT /vulnerable_inventory.php HTTP/1.1
Host: localhost:8080
Content-Type: application/json
Content-Length: 67

{"product_id": "LAPTOP001", "quantity": 1, "user_id": "user123"}
```

### 3. Run Race Condition Tests

**Test Banking Vulnerability:**
```bash
# Reset accounts
rm bank_accounts.json transfer_log.json

# Run race condition test
rustrace -r ../bank_transfer_vulnerable.http -t 10 -n 20 -c fresh

# Check if double spending occurred
cat transfer_log.json | jq '.from_balance_after' | sort -n
```

**Test Inventory Vulnerability:**
```bash
# Reset inventory
rm inventory.json reservation_log.json

# Run overselling test
rustrace -r ../inventory_reserve_test.http -t 8 -n 12 -c fresh

# Check if overselling occurred
cat reservation_log.json | jq '.reserved_after'
```

**Test Secure Versions:**
```bash
# Test secure bank transfer
POST /secure_bank_transfer.php

# Test secure inventory
PUT /secure_inventory.php
```

---

## 📊 Analyzing Results

### Banking Double Spending Indicators
- **Negative Balance**: `from_balance_after` shows negative values
- **Excessive Transfers**: More successful transfers than account balance allows
- **Inconsistent State**: Total money in system increases

### Inventory Overselling Indicators  
- **Over-reservation**: `reserved_after` > `stock`
- **Negative Available**: Available stock becomes negative
- **Successful Over-reservations**: More reservations succeed than stock available

### Timing Analysis
- **High Coefficient of Variation**: Indicates resource contention
- **Clustered Response Times**: Shows locking behavior in secure version
- **Outliers**: Long response times indicate lock waiting

---

## 🔍 Log Analysis

**View Transaction Logs:**
```bash
# Vulnerable banking logs
cat transfer_log.json | jq '.'

# Secure banking logs
cat secure_transfer_log.json | jq '.'

# Vulnerable inventory logs
cat reservation_log.json | jq '.'

# Secure inventory logs  
cat secure_reservation_log.json | jq '.'
```

**Detect Race Conditions:**
```bash
# Check for negative balances
cat transfer_log.json | jq 'select(.from_balance_after < 0)'

# Check for over-reservations
cat reservation_log.json | jq 'select(.reserved_after > 10)' # assuming stock=10
```

These examples provide realistic race condition scenarios for testing RustRace's effectiveness at detecting concurrent request vulnerabilities.