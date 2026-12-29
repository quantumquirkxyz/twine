//! Safe decoding of Anchor-owned inventory accounts.

use crate::ChainError;
use sha2::{Digest, Sha256};
use solana_sdk::pubkey::Pubkey;
use twine_core::{MAX_PRODUCT_NAME_BYTES, MAX_SKU_BYTES};

const PRODUCT_ACCOUNT_BYTES: usize =
    8 + 32 + 4 + MAX_SKU_BYTES + 4 + MAX_PRODUCT_NAME_BYTES + 8 + 8 + 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnChainProduct {
    pub address: Pubkey,
    pub store: Pubkey,
    pub sku: String,
    pub name: String,
    pub price: u64,
    pub stock: u64,
    pub bump: u8,
}

impl OnChainProduct {
    pub fn decode(address: Pubkey, data: &[u8]) -> Result<Self, ChainError> {
        if data.len() != PRODUCT_ACCOUNT_BYTES {
            return Err(ChainError(format!(
                "invalid Product account size: expected {PRODUCT_ACCOUNT_BYTES} bytes, got {}",
                data.len()
            )));
        }
        let discriminator = Sha256::digest(b"account:Product");
        if data.len() < 8 || data[..8] != discriminator[..8] {
            return Err(ChainError(
                "invalid Product account discriminator".to_owned(),
            ));
        }
        let mut offset = 8;
        let store = read_pubkey(data, &mut offset)?;
        let sku = read_string(data, &mut offset, MAX_SKU_BYTES)?;
        let name = read_string(data, &mut offset, MAX_PRODUCT_NAME_BYTES)?;
        let price = read_u64(data, &mut offset)?;
        let stock = read_u64(data, &mut offset)?;
        let bump = *data
            .get(offset)
            .ok_or_else(|| ChainError("truncated Product bump".to_owned()))?;
        offset += 1;
        // Anchor allocates a fixed maximum account size. Borsh serializes the
        // populated fields and leaves the remaining allocation zero-filled.
        if data[offset..].iter().any(|byte| *byte != 0) {
            return Err(ChainError(
                "unexpected non-zero trailing bytes in Product account".to_owned(),
            ));
        }
        Ok(Self {
            address,
            store,
            sku,
            name,
            price,
            stock,
            bump,
        })
    }

    /// Validate the decoded account against the configured program and domain contract.
    ///
    /// Account bytes are untrusted RPC input. A valid discriminator and Borsh
    /// layout do not prove that the account is the canonical Product PDA.
    pub fn validate(&self, program_id: Pubkey) -> Result<(), ChainError> {
        if self.sku.is_empty()
            || self.sku.trim() != self.sku
            || self.sku.len() > MAX_SKU_BYTES
            || self.sku.chars().any(char::is_control)
            || self
                .sku
                .chars()
                .any(|ch| ch.to_uppercase().to_string() != ch.to_string())
        {
            return Err(ChainError(
                "invalid or non-canonical Product SKU".to_owned(),
            ));
        }
        if self.name.trim().is_empty()
            || self.name.len() > MAX_PRODUCT_NAME_BYTES
            || self.price == 0
        {
            return Err(ChainError(
                "Product account violates name or price constraints".to_owned(),
            ));
        }

        let (expected_address, expected_bump) = Pubkey::find_program_address(
            &[b"product", self.store.as_ref(), self.sku.as_bytes()],
            &program_id,
        );
        if self.address != expected_address || self.bump != expected_bump {
            return Err(ChainError(
                "Product account address or bump does not match its PDA".to_owned(),
            ));
        }
        Ok(())
    }
}

fn read_pubkey(data: &[u8], offset: &mut usize) -> Result<Pubkey, ChainError> {
    let end = (*offset)
        .checked_add(32)
        .ok_or_else(|| ChainError("account offset overflow".to_owned()))?;
    let bytes: [u8; 32] = data
        .get(*offset..end)
        .ok_or_else(|| ChainError("truncated Product public key".to_owned()))?
        .try_into()
        .map_err(|_| ChainError("invalid Product public key".to_owned()))?;
    *offset = end;
    Ok(Pubkey::new_from_array(bytes))
}

fn read_u32(data: &[u8], offset: &mut usize) -> Result<u32, ChainError> {
    let end = (*offset)
        .checked_add(4)
        .ok_or_else(|| ChainError("account offset overflow".to_owned()))?;
    let bytes: [u8; 4] = data
        .get(*offset..end)
        .ok_or_else(|| ChainError("truncated Product string length".to_owned()))?
        .try_into()
        .map_err(|_| ChainError("invalid Product string length".to_owned()))?;
    *offset = end;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(data: &[u8], offset: &mut usize) -> Result<u64, ChainError> {
    let end = (*offset)
        .checked_add(8)
        .ok_or_else(|| ChainError("account offset overflow".to_owned()))?;
    let bytes: [u8; 8] = data
        .get(*offset..end)
        .ok_or_else(|| ChainError("truncated Product integer".to_owned()))?
        .try_into()
        .map_err(|_| ChainError("invalid Product integer".to_owned()))?;
    *offset = end;
    Ok(u64::from_le_bytes(bytes))
}

fn read_string(
    data: &[u8],
    offset: &mut usize,
    maximum_bytes: usize,
) -> Result<String, ChainError> {
    let length = usize::try_from(read_u32(data, offset)?)
        .map_err(|_| ChainError("Product string length overflow".to_owned()))?;
    if length > maximum_bytes {
        return Err(ChainError(format!(
            "Product string length {length} exceeds the {maximum_bytes}-byte limit"
        )));
    }
    let end = (*offset)
        .checked_add(length)
        .ok_or_else(|| ChainError("account offset overflow".to_owned()))?;
    let bytes = data
        .get(*offset..end)
        .ok_or_else(|| ChainError("truncated Product string".to_owned()))?;
    *offset = end;
    String::from_utf8(bytes.to_vec())
        .map_err(|_| ChainError("Product string is not valid UTF-8".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_anchor_product_layout_and_zero_padding() {
        let address = Pubkey::new_unique();
        let store = Pubkey::new_unique();
        let mut data = Sha256::digest(b"account:Product")[..8].to_vec();
        data.extend_from_slice(store.as_ref());
        for value in ["SKU-9", "Widget"] {
            data.extend_from_slice(&(value.len() as u32).to_le_bytes());
            data.extend_from_slice(value.as_bytes());
        }
        data.extend_from_slice(&125_u64.to_le_bytes());
        data.extend_from_slice(&7_u64.to_le_bytes());
        data.push(254);
        data.resize(161, 0);
        let product = OnChainProduct::decode(address, &data).unwrap();
        assert_eq!(product.address, address);
        assert_eq!(product.store, store);
        assert_eq!(product.sku, "SKU-9");
        assert_eq!(product.name, "Widget");
        assert_eq!(product.price, 125);
        assert_eq!(product.stock, 7);
        assert_eq!(product.bump, 254);
    }

    #[test]
    fn validates_product_pda_bump_and_domain_constraints() {
        let program_id = Pubkey::new_unique();
        let store = Pubkey::new_unique();
        let sku = "SKU-9";
        let (address, bump) = Pubkey::find_program_address(
            &[b"product", store.as_ref(), sku.as_bytes()],
            &program_id,
        );
        let product = OnChainProduct {
            address,
            store,
            sku: sku.to_owned(),
            name: "Widget".to_owned(),
            price: 125,
            stock: 7,
            bump,
        };
        assert!(product.validate(program_id).is_ok());

        let mut wrong_bump = product.clone();
        wrong_bump.bump = wrong_bump.bump.wrapping_add(1);
        assert!(wrong_bump.validate(program_id).is_err());

        let mut wrong_sku = product.clone();
        wrong_sku.sku = "sku-9".to_owned();
        assert!(wrong_sku.validate(program_id).is_err());

        let mut zero_price = product;
        zero_price.price = 0;
        assert!(zero_price.validate(program_id).is_err());
    }

    #[test]
    fn rejects_wrong_discriminator_and_truncated_data() {
        assert!(OnChainProduct::decode(Pubkey::new_unique(), &[0; 20]).is_err());
    }

    #[test]
    fn rejects_oversized_product_accounts_and_strings() {
        let address = Pubkey::new_unique();
        assert!(OnChainProduct::decode(address, &[0; PRODUCT_ACCOUNT_BYTES + 1]).is_err());

        let store = Pubkey::new_unique();
        let mut data = Sha256::digest(b"account:Product")[..8].to_vec();
        data.extend_from_slice(store.as_ref());
        data.extend_from_slice(&((MAX_SKU_BYTES + 1) as u32).to_le_bytes());
        data.extend_from_slice(&vec![b'A'; MAX_SKU_BYTES + 1]);
        data.resize(PRODUCT_ACCOUNT_BYTES, 0);
        assert!(OnChainProduct::decode(address, &data).is_err());
    }
}
