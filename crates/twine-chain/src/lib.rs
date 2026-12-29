//! Solana integration boundary.
//!
//! Chain-specific errors are intentionally isolated here. Domain types in
//! twine-core do not depend on Solana SDK types.
#![forbid(unsafe_code)]

pub mod error;

pub use error::ChainError;
