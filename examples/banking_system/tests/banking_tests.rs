//! Integration tests for the twine banking library.
//!
//! These tests exercise the public API (`twine::Account`,
//! `twine::BankAccount`, `twine::Bank`) exactly as an external consumer
//! would, through the re-exports in `lib.rs`.

use twine::error::is_insufficient_funds;
use twine::{Account, Bank, BankAccount};

fn account(number: &str, balance: f64) -> BankAccount {
    BankAccount::new(number, "Test Holder", balance)
}

#[test]
fn successful_deposit_increases_balance_and_returns_ok() {
    let mut acct = account("ACC-1", 100.0);
    assert_eq!(acct.deposit(50.0), Ok(()));
    assert_eq!(acct.balance(), 150.0);
}

#[test]
fn successful_withdrawal_decreases_balance_and_returns_ok() {
    let mut acct = account("ACC-2", 100.0);
    assert_eq!(acct.withdraw(40.0), Ok(()));
    assert_eq!(acct.balance(), 60.0);
}

#[test]
fn zero_or_negative_deposit_is_rejected() {
    let mut acct = account("ACC-3", 100.0);
    assert!(acct.deposit(0.0).is_err());
    assert!(acct.deposit(-25.0).is_err());
    // A rejected deposit leaves the balance untouched.
    assert_eq!(acct.balance(), 100.0);
}

#[test]
fn overdraft_is_rejected_and_balance_unchanged() {
    let mut acct = account("ACC-4", 40.0);
    let result = acct.withdraw(50.0);
    assert!(result.is_err());
    assert!(is_insufficient_funds(&result.unwrap_err()));
    assert_eq!(acct.balance(), 40.0);
}

#[test]
fn non_positive_withdrawal_is_rejected() {
    let mut acct = account("ACC-5", 40.0);
    assert!(acct.withdraw(0.0).is_err());
    assert!(acct.withdraw(-10.0).is_err());
    assert_eq!(acct.balance(), 40.0);
}

#[test]
fn balance_reflects_a_sequence_of_operations() {
    let mut acct = account("ACC-6", 200.0);
    assert_eq!(acct.deposit(50.0), Ok(()));
    assert_eq!(acct.withdraw(30.0), Ok(()));
    assert_eq!(acct.deposit(10.0), Ok(()));
    assert_eq!(acct.balance(), 230.0);
}

#[test]
fn bank_propagates_results_and_reports_unknown_accounts() {
    let mut bank = Bank::new();
    bank.add_account(account("ACC-7", 100.0));

    // Operations on known accounts propagate the trait's Result unchanged.
    assert_eq!(bank.deposit_to("ACC-7", 25.0), Ok(()));
    assert_eq!(bank.withdraw_from("ACC-7", 15.0), Ok(()));

    // Operations on unknown accounts produce the bank's own error.
    assert!(bank.deposit_to("NOPE", 10.0).is_err());
    assert!(bank.withdraw_from("NOPE", 10.0).is_err());
}
