# Flask Test Server for RustRacer
# Handles concurrent requests properly for race condition testing

from flask import Flask, request, jsonify
import json
import os
import time
import threading
import random
from datetime import datetime

app = Flask(__name__)

# Get the directory where this script is located
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))

# In-memory data structures (initialized from JSON files)
bank_accounts = {}
inventory = {}

# Thread-safe locks for in-memory data
data_locks = {
    'bank_accounts': threading.Lock(),
    'inventory': threading.Lock()
}

def get_db_path(filename):
    """Get absolute path to database file"""
    return os.path.join(SCRIPT_DIR, filename)

def load_initial_data():
    """Load initial data from JSON files into in-memory structures"""
    global bank_accounts, inventory
    
    # Default data if files don't exist
    default_bank_accounts = {
        "user123": {"balance": 1000.0},
        "user456": {"balance": 500.0},
        "user789": {"balance": 750.5}
    }
    
    default_inventory = {
        "LAPTOP001": {"stock": 10},
        "PHONE001": {"stock": 25},
        "TABLET001": {"stock": 15}
    }
    
    # Load bank accounts
    bank_accounts_file = get_db_path('bank_accounts.json')
    if os.path.exists(bank_accounts_file):
        with open(bank_accounts_file, 'r') as f:
            bank_accounts = json.load(f)
        print(f"✅ Loaded bank accounts from {bank_accounts_file}")
    else:
        bank_accounts = default_bank_accounts.copy()
        # Create file for reference but don't overwrite it later
        with open(bank_accounts_file, 'w') as f:
            json.dump(bank_accounts, f, indent=2)
        print(f"📝 Created initial {bank_accounts_file}")
    
    # Load inventory
    inventory_file = get_db_path('inventory.json')
    if os.path.exists(inventory_file):
        with open(inventory_file, 'r') as f:
            inventory = json.load(f)
        print(f"✅ Loaded inventory from {inventory_file}")
    else:
        inventory = default_inventory.copy()
        # Create file for reference but don't overwrite it later
        with open(inventory_file, 'w') as f:
            json.dump(inventory, f, indent=2)
        print(f"📝 Created initial {inventory_file}")
    
    print(f"🏦 Initial bank balances: {bank_accounts}")
    print(f"📦 Initial inventory: {inventory}")

@app.route('/')
def index():
    """Show available endpoints"""
    endpoints = {
        'server_info': {
            'type': 'Flask with Gunicorn',
            'concurrent_capable': True,
            'timestamp': datetime.now().isoformat()
        },
        'vulnerable_endpoints': {
            '/vulnerable_bank_transfer': {
                'method': 'POST',
                'description': 'Original vulnerable bank transfer - prone to race conditions',
                'body_example': {
                    'from_account': 'user123',
                    'to_account': 'user456', 
                    'amount': 100.00,
                    'currency': 'USD'
                }
            },
            '/vulnerable_inventory': {
                'method': 'PUT',
                'description': 'Vulnerable inventory - allows overselling',
                'body_example': {
                    'product_id': 'LAPTOP001',
                    'quantity': 1,
                    'user_id': 'user123'
                }
            }
        },
        'secure_endpoints': {
            '/secure_bank_transfer': {
                'method': 'POST', 
                'description': 'Secure bank transfer with proper locking',
                'body_example': {
                    'from_account': 'user123',
                    'to_account': 'user456',
                    'amount': 100.00,
                    'currency': 'USD'
                }
            },
            '/secure_inventory': {
                'method': 'PUT',
                'description': 'Secure inventory with atomic operations',
                'body_example': {
                    'product_id': 'LAPTOP001',
                    'quantity': 1,
                    'user_id': 'user123'
                }
            }
        },
        'validation_endpoints': {
            '/balance': {
                'method': 'GET',
                'description': 'Get current account balances for validation',
                'returns': 'All account balances from in-memory data'
            },
            '/inventory': {
                'method': 'GET', 
                'description': 'Get current inventory levels for validation',
                'returns': 'All product stock levels from in-memory data'
            }
        }
    }
    return jsonify(endpoints)

@app.route('/debug', methods=['GET'])
def debug_state():
    """Debug endpoint to check current server state"""
    return jsonify({
        'bank_accounts': bank_accounts,
        'inventory': inventory,
        'server_info': {
            'timestamp': datetime.now().isoformat(),
            'script_dir': SCRIPT_DIR
        }
    })

@app.route('/balance', methods=['GET'])
def get_balances():
    """Get current account balances from in-memory data - useful for validation after race condition tests"""
    try:
        # Use lock to ensure consistent read of in-memory data
        with data_locks['bank_accounts']:
            current_balances = bank_accounts.copy()  # Create a snapshot
        
        return jsonify({
            'status': 'success',
            'balances': current_balances,
            'timestamp': datetime.now().isoformat()
        })
        
    except Exception as e:
        return jsonify({
            'status': 'failed',
            'error': str(e)
        }), 500

@app.route('/inventory', methods=['GET'])
def get_inventory():
    """Get current inventory levels from in-memory data - useful for validation after race condition tests"""
    try:
        # Use lock to ensure consistent read of in-memory data
        with data_locks['inventory']:
            current_inventory = inventory.copy()  # Create a snapshot
        
        return jsonify({
            'status': 'success',
            'inventory': current_inventory,
            'timestamp': datetime.now().isoformat()
        })
        
    except Exception as e:
        return jsonify({
            'status': 'failed',
            'error': str(e)
        }), 500

@app.route('/vulnerable_bank_transfer.php', methods=['POST'])
@app.route('/vulnerable_bank_transfer', methods=['POST'])
def vulnerable_bank_transfer():
    """Vulnerable bank transfer endpoint - race condition prone"""
    try:
        print(f"🔧 Thread {threading.current_thread().name}: Processing vulnerable bank transfer")
        data = request.get_json()
        if data is None:
            print("❌ No JSON data received")
            return jsonify({
                'status': 'failed',
                'error': 'No JSON data received'
            }), 400
        
        print(f"📊 Request data: {data}")
        from_account = data['from_account']
        to_account = data['to_account']
        amount = float(data['amount'])
        
        print(f"💰 Current bank_accounts state: {bank_accounts}")
        
        # Read current balances from in-memory data (without lock - vulnerable!)
        # This creates a race condition window
        
        # Validate accounts exist
        if from_account not in bank_accounts or to_account not in bank_accounts:
            return jsonify({
                'status': 'failed',
                'error': 'Account not found'
            }), 404
        
        # Check if from_account has sufficient balance (race condition window here!)
        if bank_accounts[from_account]['balance'] < amount:
            return jsonify({
                'status': 'failed',
                'error': 'Insufficient funds',
                'balance': bank_accounts[from_account]['balance'],
                'requested_amount': amount
            }), 400
        
        # Simulate processing delay (this is where race condition occurs)
        time.sleep(0.01)  # 10ms delay - reduced to prevent client disconnections
        
        # ASYMMETRIC RACE CONDITION: Credit is more reliable than debit
        # This creates money because credits succeed more often than debits
        
        # REALISTIC RACE CONDITION: Both use read-modify-write
        # But different timing creates asymmetric reliability
        
        # Credit operation - Happens FIRST (more likely to succeed)
        print(f"💰 Thread {threading.current_thread().name}: CREDIT PHASE")
        to_current_balance = bank_accounts[to_account]['balance']
        print(f"💰 Credit reads: {to_current_balance}")
        time.sleep(0.001)  # Short business logic delay
        bank_accounts[to_account]['balance'] = to_current_balance + amount
        print(f"💰 Credit writes: {to_current_balance + amount}")
        
        # Longer delay between operations (realistic business logic)
        time.sleep(0.010)  # Account validation, fraud checks, etc.
        
        # Debit operation - Happens LATER (more vulnerable to overwrites)  
        print(f"💸 Thread {threading.current_thread().name}: DEBIT PHASE")
        from_current_balance = bank_accounts[from_account]['balance']
        print(f"💸 Debit reads: {from_current_balance}")
        time.sleep(0.008)  # Longer business logic (compliance checks, etc.)
        
        # By now, other threads may have modified the balance
        calculated_new_balance = from_current_balance - amount
        
        # Additional realistic failure scenarios
        if random.random() < 0.15:  # 15% network timeout simulation
            print(f"🌐 Thread {threading.current_thread().name}: NETWORK TIMEOUT - debit lost")
        else:
            bank_accounts[from_account]['balance'] = calculated_new_balance
            print(f"💸 Debit writes: {calculated_new_balance}")
        
        print(f"🏦 Thread {threading.current_thread().name}: TRANSACTION COMPLETE")
        print(f"💸 Thread {threading.current_thread().name}: DEBIT WRITE from_balance={from_current_balance} -> {calculated_new_balance}")
        
        print(f"🏦 Thread {threading.current_thread().name}: FINAL BALANCES - from={bank_accounts[from_account]['balance']}, to={bank_accounts[to_account]['balance']}")
        
        return jsonify({
            'status': 'success',
            'from_account': from_account,
            'to_account': to_account,
            'amount': amount,
            'balance': bank_accounts[from_account]['balance'],
            'timestamp': datetime.now().isoformat()
        })
        
    except KeyError as e:
        return jsonify({
            'status': 'failed',
            'error': f'Missing required field: {str(e)}'
        }), 400
    except ValueError as e:
        return jsonify({
            'status': 'failed',
            'error': f'Invalid data format: {str(e)}'
        }), 400
    except Exception as e:
        print(f"❌ Exception in vulnerable_bank_transfer: {str(e)}")
        print(f"❌ Exception type: {type(e)}")
        import traceback
        traceback.print_exc()
        return jsonify({
            'status': 'failed',
            'error': str(e)
        }), 500

@app.route('/secure_bank_transfer.php', methods=['POST'])
@app.route('/secure_bank_transfer', methods=['POST'])
def secure_bank_transfer():
    """Secure bank transfer with proper file locking"""
    try:
        data = request.get_json()
        if data is None:
            return jsonify({
                'status': 'failed',
                'error': 'No JSON data received'
            }), 400
            
        from_account = data['from_account']
        to_account = data['to_account']
        amount = float(data['amount'])
        
        # Use thread-safe locking on in-memory data
        with data_locks['bank_accounts']:
            # Validate accounts exist
            if from_account not in bank_accounts or to_account not in bank_accounts:
                return jsonify({
                    'status': 'failed',
                    'error': 'Account not found'
                }), 404
            
            # Check if from_account has sufficient balance
            if bank_accounts[from_account]['balance'] < amount:
                return jsonify({
                    'status': 'failed',
                    'error': 'Insufficient funds',
                    'balance': bank_accounts[from_account]['balance'],
                    'requested_amount': amount
                }), 400
            
            # Perform atomic transaction on in-memory data
            bank_accounts[from_account]['balance'] -= amount
            bank_accounts[to_account]['balance'] += amount
        
        return jsonify({
            'status': 'success',
            'from_account': from_account,
            'to_account': to_account,
            'amount': amount,
            'balance': bank_accounts[from_account]['balance'],
            'timestamp': datetime.now().isoformat()
        })
        
    except KeyError as e:
        return jsonify({
            'status': 'failed',
            'error': f'Missing required field: {str(e)}'
        }), 400
    except ValueError as e:
        return jsonify({
            'status': 'failed',
            'error': f'Invalid data format: {str(e)}'
        }), 400
    except Exception as e:
        return jsonify({
            'status': 'failed',
            'error': str(e)
        }), 500

@app.route('/vulnerable_inventory.php', methods=['PUT'])
@app.route('/vulnerable_inventory', methods=['PUT'])
def vulnerable_inventory():
    """Vulnerable inventory endpoint - allows overselling"""
    try:
        data = request.get_json()
        product_id = data['product_id']
        quantity = int(data['quantity'])
        user_id = data['user_id']
        
        # NO LOCKING - intentionally vulnerable to race conditions
        
        # Check if product exists and has sufficient stock (race condition window!)
        if product_id not in inventory:
            return jsonify({
                'success': False,
                'error': 'Product not found'
            }), 404
            
        current_stock = inventory[product_id]['stock']
        if current_stock < quantity:
            return jsonify({
                'success': False,
                'error': 'Insufficient stock',
                'available': current_stock,
                'requested': quantity
            }), 400
        
        # Simulate processing delay (race condition window)
        time.sleep(0.05)  # 50ms delay
        
        # Update stock (vulnerable to race condition - multiple threads can modify!)
        inventory[product_id]['stock'] -= quantity
        
        return jsonify({
            'success': True,
            'message': 'Reservation completed (vulnerable)',
            'product_id': product_id,
            'quantity': quantity,
            'remaining_stock': inventory[product_id]['stock'],
            'user_id': user_id,
            'timestamp': datetime.now().isoformat()
        })
        
    except Exception as e:
        return jsonify({
            'success': False,
            'error': str(e)
        }), 500

@app.route('/secure_inventory.php', methods=['PUT'])
@app.route('/secure_inventory', methods=['PUT']) 
def secure_inventory():
    """Secure inventory with proper locking"""
    try:
        data = request.get_json()
        product_id = data['product_id']
        quantity = int(data['quantity'])
        user_id = data['user_id']
        
        # Use thread-safe locking on in-memory data
        with data_locks['inventory']:
            # Check if product exists and has sufficient stock
            if product_id not in inventory:
                return jsonify({
                    'success': False,
                    'error': 'Product not found'
                }), 404
                
            current_stock = inventory[product_id]['stock']
            if current_stock < quantity:
                return jsonify({
                    'success': False,
                    'error': 'Insufficient stock',
                    'available': current_stock,
                    'requested': quantity
                }), 400
            
            # Perform atomic update on in-memory data
            inventory[product_id]['stock'] -= quantity
        
        return jsonify({
            'success': True,
            'message': 'Reservation completed securely',
            'product_id': product_id,
            'quantity': quantity,
            'remaining_stock': inventory[product_id]['stock'],
            'user_id': user_id,
            'timestamp': datetime.now().isoformat()
        })
        
    except Exception as e:
        return jsonify({
            'success': False,
            'error': str(e)
        }), 500

@app.route('/reset', methods=['POST', 'GET'])
def reset_data():
    """Reset all in-memory data by re-reading from JSON files.
    
    Use this endpoint to reset state between race condition tests.
    Accepts both POST and GET for convenience.
    """
    global bank_accounts, inventory
    
    try:
        print("🔄 Resetting server state from JSON files...")
        
        # Reload bank accounts
        bank_accounts_file = get_db_path('bank_accounts.json')
        if os.path.exists(bank_accounts_file):
            with data_locks['bank_accounts']:
                with open(bank_accounts_file, 'r') as f:
                    bank_accounts.clear()
                    bank_accounts.update(json.load(f))
            print(f"✅ Reloaded bank accounts: {bank_accounts}")
        else:
            with data_locks['bank_accounts']:
                bank_accounts.clear()
                bank_accounts.update({
                    "user123": {"balance": 1000.0},
                    "user456": {"balance": 500.0},
                    "user789": {"balance": 750.5}
                })
            print("📝 Reset to default bank accounts (no file found)")
        
        # Reload inventory
        inventory_file = get_db_path('inventory.json')
        if os.path.exists(inventory_file):
            with data_locks['inventory']:
                with open(inventory_file, 'r') as f:
                    inventory.clear()
                    inventory.update(json.load(f))
            print(f"✅ Reloaded inventory: {inventory}")
        else:
            with data_locks['inventory']:
                inventory.clear()
                inventory.update({
                    "LAPTOP001": {"stock": 10},
                    "PHONE001": {"stock": 25},
                    "TABLET001": {"stock": 15}
                })
            print("📝 Reset to default inventory (no file found)")
        
        return jsonify({
            'status': 'success',
            'message': 'All data reset from JSON files',
            'bank_accounts': bank_accounts,
            'inventory': inventory,
            'timestamp': datetime.now().isoformat()
        })
        
    except Exception as e:
        print(f"❌ Error resetting data: {str(e)}")
        return jsonify({
            'status': 'failed',
            'error': str(e)
        }), 500

if __name__ == '__main__':
    load_initial_data()
    print("🚀 Flask server starting...")
    print("📈 Endpoints available at http://localhost:8080/")
    print("🧪 Ready for concurrent race condition testing!")
    print("🔄 Use POST /reset to reset state between tests")
    
    # For development - use Gunicorn in production
    app.run(host='0.0.0.0', port=8080, debug=True, threaded=True)