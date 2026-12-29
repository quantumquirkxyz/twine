//! The `Bank` struct: a manager for many `BankAccount`s.
//!
//! This layer shows error propagation beyond `main`: its methods forward
//! the `Result` produced by the `Account` trait up to their own callers
//! unchanged, so a failure deep in the bank surfaces where a decision can
//! be made about it.

use crate::account::Account;
use crate::bank_account::BankAccount;

/// Owns a collection of accounts and routes operations to them.
#[derive(Debug, Default)]
pub struct Bank {
    accounts: Vec<BankAccount>,
}

impl Bank {
    /// Creates an empty bank.
    pub fn new() -> Self {
        Self {
            accounts: Vec::new(),
        }
    }

    /// Adds an account to the bank, taking ownership of it.
    pub fn add_account(&mut self, account: BankAccount) {
        self.accounts.push(account);
    }

    /// Finds an account by its account number, as a mutable borrow so the
    /// caller can operate on it through the `Account` trait.
    pub fn find_account_mut(&mut self, account_number: &str) -> Option<&mut BankAccount> {
        self.accounts
            .iter_mut()
            .find(|account| account.account_number == account_number)
    }

    /// Deposits into the account with the given number.
    ///
    /// The `Result` from `Account::deposit` is propagated unchanged: the
    /// bank does not swallow or reinterpret failures.
    pub fn deposit_to(&mut self, account_number: &str, amount: f64) -> Result<(), String> {
        match self.find_account_mut(account_number) {
            Some(account) => account.deposit(amount),
            None => Err(format!("Account {account_number} not found")),
        }
    }

    /// Withdraws from the account with the given number, propagating the
    /// `Result` from `Account::withdraw` unchanged.
    pub fn withdraw_from(&mut self, account_number: &str, amount: f64) -> Result<(), String> {
        match self.find_account_mut(account_number) {
            Some(account) => account.withdraw(amount),
            None => Err(format!("Account {account_number} not found")),
        }
    }
}
