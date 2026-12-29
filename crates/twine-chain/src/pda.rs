//! Deterministic PDA derivation shared by off-chain clients.

use solana_sdk::pubkey::Pubkey;
use twine_core::Sku;

pub const STORE_SEED: &[u8] = b"store";
pub const PRODUCT_SEED: &[u8] = b"product";

pub fn derive_store_pda(owner: &Pubkey, program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[STORE_SEED, owner.as_ref()], program_id)
}

/// Derive the product PDA using the SKU's normalized raw UTF-8 bytes.
pub fn derive_product_pda(
    store: &Pubkey,
    sku: &Sku,
    program_id: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[PRODUCT_SEED, store.as_ref(), sku.as_bytes()],
        program_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_pda_uses_normalized_sku_bytes() {
        let program = Pubkey::new_unique();
        let store = Pubkey::new_unique();
        let sku = Sku::parse("sku-42").unwrap();
        let normalized = Sku::parse("SKU-42").unwrap();
        assert_eq!(
            derive_product_pda(&store, &sku, &program),
            derive_product_pda(&store, &normalized, &program)
        );
    }

    #[test]
    fn different_skus_produce_different_addresses() {
        let program = Pubkey::new_unique();
        let store = Pubkey::new_unique();
        let first = Sku::parse("SKU-1").unwrap();
        let second = Sku::parse("SKU-2").unwrap();
        assert_ne!(
            derive_product_pda(&store, &first, &program).0,
            derive_product_pda(&store, &second, &program).0
        );
    }
}
