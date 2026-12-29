//! twine: a small banking system demonstrating a layered Rust project.
//!
//! The crate is organised as a library plus a thin binary:
//!
//! * [`account`] defines the `Account` trait: the contract every account
//!   must fulfil. Failing operations return `Result<(), String>`.
//! * [`bank_account`] provides `BankAccount`, one concrete implementation.
//! * [`bank`] provides `Bank`, which owns many accounts and shows error
//!   propagation beyond `main`.
//! * [`error`] centralises the error message text so it is never
//!   duplicated as magic strings.
//!
//! The binary (`main.rs`) only orchestrates a demonstration: it creates
//! accounts through the library API, handles every `Result` with `match`,
//! and prints balances. All logic lives in the library so it can be tested
//! with integration tests.

pub mod account;
pub mod bank;
pub mod bank_account;
pub mod error;

pub use account::Account;
pub use bank::Bank;
pub use bank_account::BankAccount;
