//! Inventory product domain model.

use crate::Sku;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProductError {
    InvalidPrice,
    EmptyName,
}

impl fmt::Display for ProductError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPrice => write!(f, "price must be greater than zero"),
            Self::EmptyName => write!(f, "product name cannot be empty"),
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
}
