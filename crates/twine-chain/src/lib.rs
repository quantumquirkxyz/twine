//! Solana integration boundary.
//!
//! The domain crate remains independent of Solana SDK types. Blocking RPC
//! calls are isolated with Tokio's `spawn_blocking`.
#![forbid(unsafe_code)]

pub mod client;
pub mod error;
pub mod pda;

pub use client::ChainClient;
pub use error::ChainError;
pub use pda::{derive_product_pda, derive_store_pda};
