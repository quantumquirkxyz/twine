//! Chain-agnostic domain primitives for Twine.
#![forbid(unsafe_code)]

pub mod inventory;
pub mod product;
pub mod sku;
pub mod store;

pub use inventory::{Inventory, InventoryError, InventoryItem};
pub use product::{Product, ProductError};
pub use sku::{Sku, SkuError, MAX_SKU_BYTES};
pub use store::{Store, StoreError, WalletAddress, MAX_MANAGERS};
