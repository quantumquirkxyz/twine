//! twine: a small banking system demonstrating Rust traits.
//!
//! The `Account` trait defines the contract every bank account must fulfil:
//! deposit, withdraw, and report a balance. All three take `&mut self`,
//! because each operation either mutates the account's state (deposit,
//! withdraw) or is declared on the same footing for a uniform trait surface.
//! The `BankAccount` struct provides one concrete implementation.

/// The contract for any bank account.
///
/// Every method takes `&mut self` as specified by the exercise: the trait
/// is designed around mutation of the implementing value, so callers must
/// own the account or hold a mutable reference to it.
trait Account {
    /// Adds `amount` to the account balance.
    fn deposit(&mut self, amount: f64);

    /// Subtracts `amount` from the account balance.
    fn withdraw(&mut self, amount: f64);

    /// Returns the current balance.
    fn balance(&mut self) -> f64;
}

/// A concrete bank account identified by a number and a holder name.
struct BankAccount {
    /// The account identifier. A `String` is chosen over an integer because
    /// real account numbers are labels, not quantities: they may carry
    /// leading zeros, dashes, or country prefixes that integer types would
    /// silently destroy.
    account_number: String,
    /// The name of the account holder.
    holder_name: String,
    /// The current balance in unspecified currency units.
    balance: f64,
}

impl BankAccount {
    /// Creates a new `BankAccount` with the given details and initial
    /// balance, so instances in `main` read clearly at a glance.
    fn new(account_number: &str, holder_name: &str, balance: f64) -> Self {
        Self {
            account_number: account_number.to_string(),
            holder_name: holder_name.to_string(),
            balance,
        }
    }
}

impl Account for BankAccount {
    /// Adds a deposit to the balance.
    ///
    /// Chosen behaviour: non-positive amounts are rejected silently (the
    /// call is a no-op) so the balance can never be corrupted by an
    /// invalid deposit. A production system would return an error instead.
    fn deposit(&mut self, amount: f64) {
        if amount > 0.0 {
            self.balance += amount;
        }
    }

    /// Subtracts a withdrawal from the balance.
    ///
    /// Chosen behaviour: a withdrawal larger than the current balance is
    /// ignored (an early return) so the balance can never go negative.
    /// A production system would return a `Result` instead.
    fn withdraw(&mut self, amount: f64) {
        if amount > self.balance {
            // Insufficient funds: refuse the withdrawal.
            return;
        }
        self.balance -= amount;
    }

    /// Returns the current balance.
    fn balance(&mut self) -> f64 {
        self.balance
    }
}

fn main() {
    // 1. Create two accounts with different numbers, holders, and initial
    //    balances. Both are owned by `main`.
    let mut savings = BankAccount::new("ACC-1001", "Ada Lovelace", 500.00);
    let mut checking = BankAccount::new("ACC-2002", "Alan Turing", 150.00);

    // 2. Deposit into the first account.
    savings.deposit(250.00);

    // 3. Withdraw from the second account.
    checking.withdraw(75.00);

    // 4. Report both balances. The calls go through the `Account` trait,
    //    not through inherent methods: any other type implementing
    //    `Account` could be used interchangeably here.
    println!(
        "Account {} ({}): balance = {:.2}",
        savings.account_number,
        savings.holder_name,
        savings.balance()
    );
    println!(
        "Account {} ({}): balance = {:.2}",
        checking.account_number,
        checking.holder_name,
        checking.balance()
    );
}

#[cfg(test)]
mod tests {
    use super::{Account, BankAccount};

    #[test]
    fn deposit_and_withdraw_update_balance() {
        let mut acct = BankAccount::new("001", "Test", 100.0);
        acct.deposit(50.0);
        assert_eq!(acct.balance(), 150.0);
        acct.withdraw(30.0);
        assert_eq!(acct.balance(), 120.0);
    }

    #[test]
    fn non_positive_deposit_is_ignored() {
        let mut acct = BankAccount::new("002", "Test", 100.0);
        acct.deposit(-25.0);
        acct.deposit(0.0);
        assert_eq!(acct.balance(), 100.0);
    }

    #[test]
    fn overdraft_is_refused() {
        let mut acct = BankAccount::new("003", "Test", 40.0);
        acct.withdraw(50.0);
        assert_eq!(acct.balance(), 40.0);
    }
}
