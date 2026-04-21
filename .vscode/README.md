# VSCode Debug Configuration for RustRacer

This directory contains VSCode configuration files to enhance your development experience with RustRacer.

## Debug Configurations (launch.json)

Access these via the Run and Debug panel (Ctrl+Shift+D) or F5:

### Available Configurations:

1. **Debug RustRace - Bank Transfer Test**
   - Tests race conditions with secure bank transfer endpoint
   - 5 threads, 20 requests, barrier pattern
   - Debug logging enabled

2. **Debug RustRace - Simple GET Test**  
   - Basic GET request testing
   - 3 threads, 10 requests, barrier pattern
   - Info-level logging

3. **Debug RustRace - Burst Pattern Test**
   - Tests burst launch pattern with waves
   - 4 threads, 16 requests in waves of 4
   - 100ms delay between waves

4. **Debug RustRace - Staggered Pattern**
   - Tests staggered launch with time offsets
   - 8 threads, 32 requests, 10ms stagger
   - Useful for timing-sensitive race conditions

5. **Debug RustRace - Variable Substitution**
   - Tests dynamic field substitution from CSV
   - Uses one-to-many substitution strategy
   - Requires sample_users.csv file

6. **Debug RustRace - Custom Args**
   - Customizable configuration for ad-hoc testing
   - Modify args array as needed
   - Trace-level logging for detailed analysis

## Tasks (tasks.json)

Access via Command Palette (Ctrl+Shift+P) → "Tasks: Run Task":

- **Cargo: Build (Debug)** - Standard debug build (default)
- **Cargo: Build (Release)** - Optimized release build
- **Cargo: Check** - Fast compile check without building
- **Cargo: Test** - Run unit and integration tests
- **Cargo: Clean** - Clean build artifacts
- **RustRace: Show Help** - Display command line help

## Prerequisites

**Required Extensions:**

1. **rust-analyzer** (Essential for Rust support)
   - Name: `rust-analyzer`
   - Publisher: `The Rust Programming Language`

**Choose ONE debugger option:**

### Option A: CodeLLDB (Recommended for Rust)
2. **CodeLLDB**  
   - Name: `CodeLLDB`
   - Publisher: `Vadim Chugunov`
   - ID: `vadimcn.vscode-lldb`

**If you get "lldb not found" error**, install LLDB:
```powershell
# Option 1: Using Chocolatey
choco install llvm

# Option 2: Using winget  
winget install LLVM.LLVM

# Option 3: Download from https://github.com/llvm/llvm-project/releases
```

### Option B: Microsoft C/C++ Extension
2. **C/C++**
   - Name: `C/C++` 
   - Publisher: `Microsoft`
   - ID: `ms-vscode.cpptools`

## Debug Configurations

I've provided **both debugger types** - try the one that works for you:

- **🦀 LLDB configs** - Use if you have CodeLLDB extension
- **🔧 MSVC configs** - Use if you have Microsoft C/C++ extension

## Quick Setup Steps:

1. **Install rust-analyzer extension** (Required)
2. **Install CodeLLDB extension** (Required for variable inspection)
3. **Run setup script**: `.\install-debug-extensions.bat`
4. **Restart VSCode** after installing extensions
5. **Press F5** and select a debug configuration

## Debugging & Variable Inspection

### ✅ **Variable Inspection Setup:**
- **Extensions Required**: rust-analyzer + CodeLLDB
- **Debug symbols**: Enabled in Cargo.toml (`debug = true`)
- **Hover inspection**: Works when execution is paused at breakpoints
- **Debug console**: Type variable names for detailed inspection

### 🔍 **How to Inspect Variables:**
1. **Set breakpoints** by clicking line numbers
2. **Start debugging** with F5
3. **Wait for execution to pause** at breakpoint
4. **Hover over variables** to see values
5. **Right-click variables** → "Add to Watch" for persistent viewing
6. **Use Debug Console** for complex expressions

### 🧪 **Test Variable Inspection:**
- **🔍 Debug Variable Inspection Test** - Simple test program for verifying debugging works
- Set breakpoints in `debug_test.rs` and practice variable inspection

## Usage

1. **Start Debugging**: Press F5 → Select configuration matching your debugger
2. **Set Breakpoints**: Click in the gutter next to line numbers  
3. **Debug Console**: View output and execute debug commands
4. **Variables Panel**: Inspect variable values during execution

### Configuration Examples:
- **Debug RustRace - Bank Transfer Test** - Race condition testing 
- **Debug RustRace - Simple GET Test** - Basic HTTP request debugging
- **🔍 Debug Variable Inspection Test** - Practice debugging skills
- **Custom Args** configurations - Modify for your specific testing needs

**Troubleshooting Variable Inspection:**
- Ensure CodeLLDB extension is installed and active
- Restart VSCode after installing extensions  
- Check that execution is paused at a breakpoint
- Try right-click → "Add to Watch" if hovering doesn't work
- Use Debug Console to manually inspect variables

## Environment Variables

- `RUST_LOG`: Controls logging verbosity (trace/debug/info/warn/error)
- `RUST_BACKTRACE`: Automatically set to 1 for better error traces

## Tips

- Use "Debug RustRace - Custom Args" for quick testing with different parameters
- Enable trace logging (`RUST_LOG=trace`) for detailed execution flow
- Set breakpoints in critical sections like barrier synchronization points
- Use the integrated terminal for additional cargo commands during debugging