//! Centralised error message helpers.
//!
//! The public `Account` trait deliberately keeps its simple
//! `Result<(), String>` surface, as the exercise requires. This module
//! exists so the message text is defined exactly once and stays consistent
//! across the implementation, the bank layer, `main`, and the tests:
//! callers match on the message via these helpers rather than on raw
//! string literals scattered through the code.

/// Message used when a deposit or withdrawal amount is not positive.
pub const NON_POSITIVE_AMOUNT: &str = "amount must be positive";

/// Message used when a withdrawal exceeds the current balance.
pub const INSUFFICIENT_FUNDS: &str = "Insufficient funds";

/// Builds the canonical error for a non-positive amount, naming the
/// operation that failed (for example "Deposit" or "Withdrawal").
pub fn non_positive_error(operation: &str) -> String {
    format!("{operation} amount must be positive")
}

/// Returns the canonical error for a withdrawal that exceeds the balance.
pub fn insufficient_funds_error() -> String {
    INSUFFICIENT_FUNDS.to_string()
}

/// Returns `true` when `message` is the canonical insufficient-funds
/// error, so tests and callers can match without a string literal.
pub fn is_insufficient_funds(message: &str) -> bool {
    message == INSUFFICIENT_FUNDS
}
