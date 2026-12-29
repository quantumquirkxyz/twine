//! Inventory product domain model.

use crate::Sku;
use std::fmt;

/// Maximum product-name size shared with the Anchor account layout.
pub const MAX_PRODUCT_NAME_BYTES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProductError {
    InvalidPrice,
    EmptyName,
    NameTooLong { actual: usize, maximum: usize },
}

impl fmt::Display for ProductError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPrice => write!(f, "price must be greater than zero"),
            Self::EmptyName => write!(f, "product name cannot be empty"),
            Self::NameTooLong { actual, maximum } => {
                write!(
                    f,
                    "product name is {actual} UTF-8 bytes; maximum is {maximum}"
                )
            }
        }
    }
}

impl std::error::Error for ProductError {}

/// Product metadata. Monetary values are represented in the smallest
/// configured currency unit to avoid floating-point arithmetic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Product {
    sku: Sku,
    name: String,
    price_minor: u64,
}

impl Product {
    pub fn new(sku: Sku, name: impl Into<String>, price_minor: u64) -> Result<Self, ProductError> {
        let name = name.into().trim().to_owned();
        if name.is_empty() {
            return Err(ProductError::EmptyName);
        }
        if name.len() > MAX_PRODUCT_NAME_BYTES {
            return Err(ProductError::NameTooLong {
                actual: name.len(),
                maximum: MAX_PRODUCT_NAME_BYTES,
            });
        }
        if price_minor == 0 {
            return Err(ProductError::InvalidPrice);
        }
        Ok(Self {
            sku,
            name,
            price_minor,
        })
    }

    pub fn sku(&self) -> &Sku {
        &self.sku
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn price_minor(&self) -> u64 {
        self.price_minor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_price() {
        let sku = Sku::parse("SKU-1").unwrap();
        assert_eq!(
            Product::new(sku, "Widget", 0),
            Err(ProductError::InvalidPrice)
        );
    }

    #[test]
    fn enforces_product_name_utf8_byte_limit() {
        let sku = Sku::parse("SKU-1").unwrap();
        assert!(Product::new(sku.clone(), "W".repeat(64), 1).is_ok());
        assert!(matches!(
            Product::new(sku, "W".repeat(65), 1),
            Err(ProductError::NameTooLong {
                actual: 65,
                maximum: 64,
            })
        ));
    }

    #[test]
    fn product_name_limit_counts_utf8_bytes_after_trimming() {
        let sku = Sku::parse("SKU-UTF8").unwrap();
        let at_limit = format!("  {}  ", "é".repeat(32));
        assert_eq!(
            Product::new(sku.clone(), at_limit, 1).unwrap().name(),
            "é".repeat(32)
        );

        let over_limit = format!("  {}  ", "é".repeat(33));
        assert!(matches!(
            Product::new(sku, over_limit, 1),
            Err(ProductError::NameTooLong {
                actual: 66,
                maximum: 64
            })
        ));
    }
}
