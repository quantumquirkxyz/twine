//! Binary entry point for twine.
//!
//! This demonstration creates two accounts, performs a successful deposit
//! and a successful withdrawal, then exercises a failing withdrawal so both
//! the `Ok` and `Err` branches are visible at runtime. Every `Result` is
//! handled with an explicit `match`; no `unwrap()` or `expect()` is used
//! on fallible operations.

use twine::{Account, BankAccount};

fn main() {
    // 1. Create two owned accounts with different numbers and holders.
    let mut savings = BankAccount::new("ACC-1001", "Ada Lovelace", 500.00);
    let mut checking = BankAccount::new("ACC-2002", "Alan Turing", 150.00);

    println!("=== twine: banking demo ===");

    // 2. A successful deposit on the first account, handled with `match`.
    println!("Depositing 250.00 into ACC-1001...");
    match savings.deposit(250.00) {
        Ok(()) => println!("Deposit succeeded."),
        Err(message) => println!("Deposit failed: {message}"),
    }

    // 3. A successful withdrawal on the second account, handled with `match`.
    println!("Withdrawing 75.00 from ACC-2002...");
    match checking.withdraw(75.00) {
        Ok(()) => println!("Withdrawal succeeded."),
        Err(message) => println!("Withdrawal failed: {message}"),
    }

    // 4. A failing case at runtime: overdrawing the checking account.
    println!("Withdrawing 9999.00 from ACC-2002 (expected to fail)...");
    match checking.withdraw(9999.00) {
        Ok(()) => println!("Withdrawal succeeded."),
        Err(message) => println!("Withdrawal rejected: {message}"),
    }

    // 5. Read balances before formatting to avoid overlapping immutable and
    // mutable borrows inside the println! argument list.
    let savings_balance = savings.balance();
    let checking_balance = checking.balance();
    println!(
        "Account {} ({}): balance = {:.2}",
        savings.account_number,
        savings.holder_name,
        savings_balance
    );
    println!(
        "Account {} ({}): balance = {:.2}",
        checking.account_number,
        checking.holder_name,
        checking_balance
    );
}
