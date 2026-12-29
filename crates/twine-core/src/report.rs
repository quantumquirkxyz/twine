//! Deterministic inventory reporting and valuation.

use crate::Inventory;
use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportError {
    ArithmeticOverflow,
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ArithmeticOverflow => write!(f, "inventory report arithmetic overflow"),
        }
    }
}

impl std::error::Error for ReportError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProductReport {
    pub sku: String,
    pub name: String,
    pub unit_price_minor: u64,
    pub quantity: u64,
    pub line_value_minor: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryReport {
    pub product_count: usize,
    pub total_units: u64,
    pub total_valuation_minor: u64,
    pub products: Vec<ProductReport>,
}

impl InventoryReport {
    /// Build a stable SKU-sorted report. Values are integer minor currency units.
    pub fn from_inventory(inventory: &Inventory) -> Result<Self, ReportError> {
        let mut products = Vec::with_capacity(inventory.len());
        let mut total_units = 0_u64;
        let mut total_valuation_minor = 0_u64;

        for (sku, item) in inventory.iter() {
            let line_value_minor = item
                .product()
                .price_minor()
                .checked_mul(item.quantity())
                .ok_or(ReportError::ArithmeticOverflow)?;
            total_units = total_units
                .checked_add(item.quantity())
                .ok_or(ReportError::ArithmeticOverflow)?;
            total_valuation_minor = total_valuation_minor
                .checked_add(line_value_minor)
                .ok_or(ReportError::ArithmeticOverflow)?;
            products.push(ProductReport {
                sku: sku.to_string(),
                name: item.product().name().to_owned(),
                unit_price_minor: item.product().price_minor(),
                quantity: item.quantity(),
                line_value_minor,
            });
        }

        Ok(Self {
            product_count: products.len(),
            total_units,
            total_valuation_minor,
            products,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Product, Sku};

    #[test]
    fn report_aggregates_products_in_deterministic_sku_order() {
        let mut inventory = Inventory::new();
        let sku_b = Sku::parse("B-2").unwrap();
        let sku_a = Sku::parse("A-1").unwrap();
        inventory
            .register(Product::new(sku_b.clone(), "Beta", 250).unwrap())
            .unwrap();
        inventory
            .register(Product::new(sku_a.clone(), "Alpha", 100).unwrap())
            .unwrap();
        inventory.add_stock(&sku_b, 3).unwrap();
        inventory.add_stock(&sku_a, 5).unwrap();

        let report = InventoryReport::from_inventory(&inventory).unwrap();
        assert_eq!(report.product_count, 2);
        assert_eq!(report.total_units, 8);
        assert_eq!(report.total_valuation_minor, 1_250);
        assert_eq!(report.products[0].sku, "A-1");
        assert_eq!(report.products[1].sku, "B-2");
    }

    #[test]
    fn report_rejects_total_unit_overflow() {
        let mut inventory = Inventory::new();
        let sku_a = Sku::parse("A-MAX").unwrap();
        let sku_b = Sku::parse("B-ONE").unwrap();
        inventory
            .register(Product::new(sku_a.clone(), "Max", 1).unwrap())
            .unwrap();
        inventory
            .register(Product::new(sku_b.clone(), "One", 1).unwrap())
            .unwrap();
        inventory.add_stock(&sku_a, u64::MAX).unwrap();
        inventory.add_stock(&sku_b, 1).unwrap();
        assert_eq!(
            InventoryReport::from_inventory(&inventory),
            Err(ReportError::ArithmeticOverflow)
        );
    }

    #[test]
    fn report_rejects_aggregate_valuation_overflow() {
        let mut inventory = Inventory::new();
        let sku_a = Sku::parse("A-MAX").unwrap();
        let sku_b = Sku::parse("B-ONE").unwrap();
        inventory
            .register(Product::new(sku_a.clone(), "Max", u64::MAX).unwrap())
            .unwrap();
        inventory
            .register(Product::new(sku_b.clone(), "One", 1).unwrap())
            .unwrap();
        inventory.add_stock(&sku_a, 1).unwrap();
        inventory.add_stock(&sku_b, 1).unwrap();
        assert_eq!(
            InventoryReport::from_inventory(&inventory),
            Err(ReportError::ArithmeticOverflow)
        );
    }

    #[test]
    fn report_rejects_valuation_overflow() {
        let mut inventory = Inventory::new();
        let sku = Sku::parse("MAX").unwrap();
        inventory
            .register(Product::new(sku.clone(), "Overflow", u64::MAX).unwrap())
            .unwrap();
        inventory.add_stock(&sku, 2).unwrap();
        assert_eq!(
            InventoryReport::from_inventory(&inventory),
            Err(ReportError::ArithmeticOverflow)
        );
    }
}
