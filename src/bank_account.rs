//! A concrete bank account implementing the `Account` trait.

use crate::account::Account;
use crate::error;

/// A bank account identified by a number and a holder name.
#[derive(Debug, Clone, PartialEq)]
pub struct BankAccount {
    /// The account identifier. A `String` is chosen over an integer
    /// because account numbers are labels, not quantities: they may carry
    /// leading zeros, dashes, or country prefixes that integer types would
    /// silently destroy.
    pub account_number: String,
    /// The name of the account holder.
    pub holder_name: String,
    /// The current balance in unspecified currency units. Private: state
    /// changes only through the `Account` methods, which validate them.
    balance: f64,
}

impl BankAccount {
    /// Creates a new `BankAccount`, keeping construction sites in `main`
    /// and tests free of struct-literal noise.
    pub fn new(account_number: &str, holder_name: &str, initial_balance: f64) -> Self {
        Self {
            account_number: account_number.to_string(),
            holder_name: holder_name.to_string(),
            balance: initial_balance,
        }
    }
}

impl Account for BankAccount {
    /// Adds a positive amount to the balance.
    ///
    /// The amount is validated first; the balance is only mutated on the
    /// success path, so a rejected deposit leaves the account untouched.
    fn deposit(&mut self, amount: f64) -> Result<(), String> {
        if amount <= 0.0 {
            return Err(error::non_positive_error("Deposit"));
        }
        self.balance += amount;
        Ok(())
    }

    /// Subtracts a positive amount from the balance.
    ///
    /// Validation happens before any mutation: non-positive amounts and
    /// overdrafts are refused, guaranteeing the balance never goes
    /// negative.
    fn withdraw(&mut self, amount: f64) -> Result<(), String> {
        if amount <= 0.0 {
            return Err(error::non_positive_error("Withdrawal"));
        }
        if amount > self.balance {
            return Err(error::insufficient_funds_error());
        }
        self.balance -= amount;
        Ok(())
    }

    /// Returns the current balance. Read-only apart from the `&mut self`
    /// required by the trait signature.
    fn balance(&mut self) -> f64 {
        self.balance
    }
}
