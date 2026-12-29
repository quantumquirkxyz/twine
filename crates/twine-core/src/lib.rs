//! Chain-agnostic domain primitives for Twine.
#![forbid(unsafe_code)]

pub mod product;
pub mod sku;

pub use product::{Product, ProductError};
pub use sku::{Sku, SkuError};
