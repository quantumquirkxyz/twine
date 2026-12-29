//! In-memory domain operations for product stock.

use crate::{Product, Sku};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    ProductAlreadyExists,
    ProductNotFound,
    InvalidQuantity,
    InsufficientStock { available: u64, requested: u64 },
    StockOverflow,
    ProductHasStock { quantity: u64 },
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProductAlreadyExists => write!(f, "product already exists"),
            Self::ProductNotFound => write!(f, "product not found"),
            Self::InvalidQuantity => write!(f, "quantity must be greater than zero"),
            Self::InsufficientStock {
                available,
                requested,
            } => write!(
                f,
                "insufficient stock: {available} available, {requested} requested"
            ),
            Self::StockOverflow => write!(f, "stock quantity overflow"),
            Self::ProductHasStock { quantity } => {
                write!(f, "product cannot be deleted while stock is {quantity}")
            }
        }
    }
}

impl std::error::Error for InventoryError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryItem {
    product: Product,
    quantity: u64,
}

impl InventoryItem {
    pub fn product(&self) -> &Product {
        &self.product
    }
    pub fn quantity(&self) -> u64 {
        self.quantity
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Inventory {
    items: BTreeMap<Sku, InventoryItem>,
}

impl Inventory {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Sku, &InventoryItem)> {
        self.items.iter()
    }

    pub fn get(&self, sku: &Sku) -> Option<&InventoryItem> {
        self.items.get(sku)
    }

    pub fn register(&mut self, product: Product) -> Result<(), InventoryError> {
        let sku = product.sku().clone();
        if self.items.contains_key(&sku) {
            return Err(InventoryError::ProductAlreadyExists);
        }
        self.items.insert(
            sku,
            InventoryItem {
                product,
                quantity: 0,
            },
        );
        Ok(())
    }

    pub fn add_stock(&mut self, sku: &Sku, quantity: u64) -> Result<u64, InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }
        let item = self
            .items
            .get_mut(sku)
            .ok_or(InventoryError::ProductNotFound)?;
        item.quantity = item
            .quantity
            .checked_add(quantity)
            .ok_or(InventoryError::StockOverflow)?;
        Ok(item.quantity)
    }

    pub fn remove_stock(&mut self, sku: &Sku, quantity: u64) -> Result<u64, InventoryError> {
        if quantity == 0 {
            return Err(InventoryError::InvalidQuantity);
        }
        let item = self
            .items
            .get_mut(sku)
            .ok_or(InventoryError::ProductNotFound)?;
        if quantity > item.quantity {
            return Err(InventoryError::InsufficientStock {
                available: item.quantity,
                requested: quantity,
            });
        }
        item.quantity -= quantity;
        Ok(item.quantity)
    }

    /// Removes product metadata only when its stock is exactly zero.
    pub fn delete(&mut self, sku: &Sku) -> Result<Product, InventoryError> {
        let quantity = self
            .items
            .get(sku)
            .ok_or(InventoryError::ProductNotFound)?
            .quantity;
        if quantity != 0 {
            return Err(InventoryError::ProductHasStock { quantity });
        }
        let item = self
            .items
            .remove(sku)
            .ok_or(InventoryError::ProductNotFound)?;
        Ok(item.product)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(sku: &str) -> Product {
        Product::new(Sku::parse(sku).unwrap(), "Widget", 100).unwrap()
    }

    #[test]
    fn stock_changes_are_checked_and_deletion_requires_zero_stock() {
        let sku = Sku::parse("W-1").unwrap();
        let mut inventory = Inventory::new();
        inventory.register(product("W-1")).unwrap();
        assert_eq!(inventory.add_stock(&sku, 10), Ok(10));
        assert_eq!(
            inventory.delete(&sku),
            Err(InventoryError::ProductHasStock { quantity: 10 })
        );
        assert_eq!(inventory.remove_stock(&sku, 4), Ok(6));
        assert_eq!(
            inventory.remove_stock(&sku, 7),
            Err(InventoryError::InsufficientStock {
                available: 6,
                requested: 7
            })
        );
        inventory.remove_stock(&sku, 6).unwrap();
        inventory.delete(&sku).unwrap();
        assert!(inventory.is_empty());
    }

    #[test]
    fn zero_quantity_is_rejected() {
        let sku = Sku::parse("W-1").unwrap();
        let mut inventory = Inventory::new();
        inventory.register(product("W-1")).unwrap();
        assert_eq!(
            inventory.add_stock(&sku, 0),
            Err(InventoryError::InvalidQuantity)
        );
        assert_eq!(
            inventory.remove_stock(&sku, 0),
            Err(InventoryError::InvalidQuantity)
        );
    }

    #[test]
    fn add_stock_overflow_does_not_mutate_inventory() {
        let sku = Sku::parse("W-OVERFLOW").unwrap();
        let mut inventory = Inventory::new();
        inventory.register(product("W-OVERFLOW")).unwrap();
        assert_eq!(inventory.add_stock(&sku, u64::MAX), Ok(u64::MAX));
        assert_eq!(
            inventory.add_stock(&sku, 1),
            Err(InventoryError::StockOverflow)
        );
        assert_eq!(
            inventory.get(&sku).map(InventoryItem::quantity),
            Some(u64::MAX)
        );
    }

    #[test]
    fn insufficient_removal_does_not_mutate_inventory() {
        let sku = Sku::parse("W-REMOVE").unwrap();
        let mut inventory = Inventory::new();
        inventory.register(product("W-REMOVE")).unwrap();
        inventory.add_stock(&sku, 5).unwrap();
        assert_eq!(
            inventory.remove_stock(&sku, 6),
            Err(InventoryError::InsufficientStock {
                available: 5,
                requested: 6
            })
        );
        assert_eq!(inventory.get(&sku).map(InventoryItem::quantity), Some(5));
    }

    #[test]
    fn duplicate_sku_is_rejected() {
        let mut inventory = Inventory::new();
        inventory.register(product("W-1")).unwrap();
        assert_eq!(
            inventory.register(product("W-1")),
            Err(InventoryError::ProductAlreadyExists)
        );
    }
}
