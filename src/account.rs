//! The `Account` trait: the contract for any bank account.
//!
//! Every method takes `&mut self` because the operations mutate the
//! implementing value's state. Failing operations return
//! `Result<(), String>`: `Ok(())` on success and `Err(message)` with a
//! human-readable explanation on failure, so callers can react with a
//! plain `match` instead of a panic.

/// The contract every bank account must fulfil.
pub trait Account {
    /// Adds `amount` to the balance.
    ///
    /// # Errors
    /// Returns `Err` when `amount` is zero or negative: a deposit must
    /// be a positive quantity.
    fn deposit(&mut self, amount: f64) -> Result<(), String>;

    /// Subtracts `amount` from the balance.
    ///
    /// # Errors
    /// Returns `Err` when `amount` is zero or negative, or when the
    /// request exceeds the current balance, so the balance can never go
    /// negative.
    fn withdraw(&mut self, amount: f64) -> Result<(), String>;

    /// Returns the current balance. This operation cannot fail.
    fn balance(&mut self) -> f64;
}
