use anchor_lang::prelude::*;

declare_id!("Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b");

pub const MAX_SKU_BYTES: usize = 32;
pub const MAX_PRODUCT_NAME_BYTES: usize = 64;
pub const MAX_MANAGERS: usize = 16;
pub const STORE_SPACE: usize = 580;
pub const WALK_IN_BUYER: Pubkey = Pubkey::new_from_array([0; 32]);

#[program]
pub mod twine_program {
    use super::*;

    pub fn initialize_store(ctx: Context<InitializeStore>) -> Result<()> {
        let store = &mut ctx.accounts.store;
        store.owner = ctx.accounts.owner.key();
        store.bump = ctx.bumps.store;
        store.manager_count = 0;
        store.managers = [Pubkey::default(); MAX_MANAGERS];
        store.reserved = [0; 26];
        emit!(StoreInitialized {
            store: store.key(),
            owner: store.owner
        });
        Ok(())
    }

    pub fn add_manager(ctx: Context<ManageStore>, manager: Pubkey) -> Result<()> {
        let store = &mut ctx.accounts.store;
        store.add_manager(manager)?;
        emit!(ManagerChanged {
            store: store.key(),
            manager,
            added: true
        });
        Ok(())
    }

    pub fn remove_manager(ctx: Context<ManageStore>, manager: Pubkey) -> Result<()> {
        let store = &mut ctx.accounts.store;
        store.remove_manager(manager)?;
        emit!(ManagerChanged {
            store: store.key(),
            manager,
            added: false
        });
        Ok(())
    }

    pub fn create_product(
        ctx: Context<CreateProduct>,
        sku: String,
        name: String,
        price: u64,
    ) -> Result<()> {
        validate_sku(&sku)?;
        let name = name.trim().to_owned();
        require!(!name.is_empty(), TwineError::EmptyProductName);
        require!(
            name.as_bytes().len() <= MAX_PRODUCT_NAME_BYTES,
            TwineError::ProductNameTooLong
        );
        require!(price > 0, TwineError::InvalidPrice);
        let product = &mut ctx.accounts.product;
        product.store = ctx.accounts.store.key();
        product.sku = sku;
        product.name = name;
        product.price = price;
        product.stock = 0;
        product.bump = ctx.bumps.product;
        emit!(ProductRegistered {
            store: product.store,
            sku: product.sku.clone(),
            price: product.price
        });
        Ok(())
    }

    pub fn update_product(ctx: Context<AuthorizedProduct>, name: String, price: u64) -> Result<()> {
        let name = name.trim().to_owned();
        require!(!name.is_empty(), TwineError::EmptyProductName);
        require!(
            name.as_bytes().len() <= MAX_PRODUCT_NAME_BYTES,
            TwineError::ProductNameTooLong
        );
        require!(price > 0, TwineError::InvalidPrice);

        let product = &mut ctx.accounts.product;
        product.name = name.clone();
        product.price = price;
        emit!(ProductUpdated {
            store: product.store,
            sku: product.sku.clone(),
            name,
            price,
        });
        Ok(())
    }

    pub fn adjust_stock(
        ctx: Context<AuthorizedProduct>,
        delta: i64,
        reason: InventoryMovementReason,
        external_reference: Option<String>,
    ) -> Result<()> {
        require!(delta != 0, TwineError::InvalidQuantity);
        validate_external_reference(external_reference.as_deref())?;
        validate_movement_reason(delta, reason)?;

        let product = &mut ctx.accounts.product;
        let signed_delta = i128::from(delta);
        if delta > 0 {
            product.stock = product
                .stock
                .checked_add(delta as u64)
                .ok_or(TwineError::ArithmeticOverflow)?;
        } else {
            let quantity = delta.unsigned_abs();
            require!(product.stock >= quantity, TwineError::InsufficientStock);
            product.stock = product
                .stock
                .checked_sub(quantity)
                .ok_or(TwineError::ArithmeticOverflow)?;
        }

        emit!(StockChanged {
            store: product.store,
            sku: product.sku.clone(),
            delta: signed_delta,
            new_stock: product.stock,
            buyer: WALK_IN_BUYER,
        });
        emit!(InventoryMovementRecorded {
            schema_version: 1,
            store: product.store,
            sku: product.sku.clone(),
            actor: ctx.accounts.authority.key(),
            delta: signed_delta,
            resulting_stock: product.stock,
            reason,
            external_reference,
        });
        Ok(())
    }

    pub fn increase_stock(ctx: Context<AuthorizedProduct>, quantity: u64) -> Result<()> {
        require!(quantity > 0, TwineError::InvalidQuantity);
        let product = &mut ctx.accounts.product;
        product.stock = product
            .stock
            .checked_add(quantity)
            .ok_or(TwineError::ArithmeticOverflow)?;
        emit!(StockChanged {
            store: product.store,
            sku: product.sku.clone(),
            delta: i128::from(quantity),
            new_stock: product.stock,
            buyer: WALK_IN_BUYER
        });
        emit!(InventoryMovementRecorded {
            schema_version: 1,
            store: product.store,
            sku: product.sku.clone(),
            actor: ctx.accounts.authority.key(),
            delta: i128::from(quantity),
            resulting_stock: product.stock,
            reason: InventoryMovementReason::LegacyUnspecified,
            external_reference: None,
        });
        Ok(())
    }

    pub fn decrease_stock(ctx: Context<AuthorizedProduct>, quantity: u64) -> Result<()> {
        require!(quantity > 0, TwineError::InvalidQuantity);
        let product = &mut ctx.accounts.product;
        require!(product.stock >= quantity, TwineError::InsufficientStock);
        product.stock = product
            .stock
            .checked_sub(quantity)
            .ok_or(TwineError::ArithmeticOverflow)?;
        emit!(StockChanged {
            store: product.store,
            sku: product.sku.clone(),
            delta: -i128::from(quantity),
            new_stock: product.stock,
            buyer: WALK_IN_BUYER
        });
        emit!(InventoryMovementRecorded {
            schema_version: 1,
            store: product.store,
            sku: product.sku.clone(),
            actor: ctx.accounts.authority.key(),
            delta: -i128::from(quantity),
            resulting_stock: product.stock,
            reason: InventoryMovementReason::LegacyUnspecified,
            external_reference: None,
        });
        Ok(())
    }

    pub fn delete_product(ctx: Context<DeleteProduct>) -> Result<()> {
        require!(ctx.accounts.product.stock == 0, TwineError::ProductHasStock);
        emit!(ProductDeleted {
            store: ctx.accounts.product.store,
            sku: ctx.accounts.product.sku.clone()
        });
        Ok(())
    }
}

pub const MAX_EXTERNAL_REFERENCE_BYTES: usize = 64;

fn validate_external_reference(reference: Option<&str>) -> Result<()> {
    if let Some(reference) = reference {
        require!(
            !reference.trim().is_empty(),
            TwineError::InvalidExternalReference
        );
        require!(
            reference.as_bytes().len() <= MAX_EXTERNAL_REFERENCE_BYTES,
            TwineError::ExternalReferenceTooLong
        );
    }
    Ok(())
}

fn validate_movement_reason(delta: i64, reason: InventoryMovementReason) -> Result<()> {
    let valid = match reason {
        InventoryMovementReason::LegacyUnspecified | InventoryMovementReason::Correction => true,
        InventoryMovementReason::Purchase
        | InventoryMovementReason::Return
        | InventoryMovementReason::TransferIn => delta > 0,
        InventoryMovementReason::Sale
        | InventoryMovementReason::Damage
        | InventoryMovementReason::TransferOut => delta < 0,
    };
    require!(valid, TwineError::MovementReasonDirectionMismatch);
    Ok(())
}

fn validate_sku(sku: &str) -> Result<()> {
    require!(!sku.is_empty(), TwineError::EmptySku);
    require!(
        sku.as_bytes().len() <= MAX_SKU_BYTES,
        TwineError::SkuTooLong
    );
    require!(sku == sku.trim(), TwineError::SkuNotNormalized);
    require!(
        sku.chars().all(|ch| !ch.is_control()),
        TwineError::InvalidSku
    );
    require!(
        sku.chars()
            .all(|ch| ch.to_uppercase().to_string() == ch.to_string()),
        TwineError::SkuNotUppercase
    );
    Ok(())
}

#[derive(Accounts)]
pub struct InitializeStore<'info> {
    #[account(init, payer = owner, space = STORE_SPACE, seeds = [b"store", owner.key().as_ref()], bump)]
    pub store: Account<'info, Store>,
    #[account(mut)]
    pub owner: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct ManageStore<'info> {
    #[account(mut, seeds = [b"store", owner.key().as_ref()], bump = store.bump, has_one = owner)]
    pub store: Account<'info, Store>,
    pub owner: Signer<'info>,
}

#[derive(Accounts)]
#[instruction(sku: String)]
pub struct CreateProduct<'info> {
    #[account(seeds = [b"store", store.owner.as_ref()], bump = store.bump, constraint = store.is_authorized(authority.key()) @ TwineError::Unauthorized)]
    pub store: Account<'info, Store>,
    #[account(init, payer = authority, space = Product::SPACE, seeds = [b"product", store.key().as_ref(), sku.as_bytes()], bump)]
    pub product: Account<'info, Product>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct AuthorizedProduct<'info> {
    #[account(seeds = [b"store", store.owner.as_ref()], bump = store.bump, constraint = store.is_authorized(authority.key()) @ TwineError::Unauthorized)]
    pub store: Account<'info, Store>,
    #[account(mut, seeds = [b"product", store.key().as_ref(), product.sku.as_bytes()], bump = product.bump, has_one = store)]
    pub product: Account<'info, Product>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct DeleteProduct<'info> {
    #[account(seeds = [b"store", store.owner.as_ref()], bump = store.bump, constraint = store.is_authorized(authority.key()) @ TwineError::Unauthorized)]
    pub store: Account<'info, Store>,
    #[account(mut, close = authority, seeds = [b"product", store.key().as_ref(), product.sku.as_bytes()], bump = product.bump, has_one = store)]
    pub product: Account<'info, Product>,
    #[account(mut)]
    pub authority: Signer<'info>,
}

#[account]
pub struct Store {
    pub owner: Pubkey,
    pub bump: u8,
    pub manager_count: u8,
    pub managers: [Pubkey; MAX_MANAGERS],
    pub reserved: [u8; 26],
}

impl Store {
    pub fn add_manager(&mut self, wallet: Pubkey) -> Result<()> {
        require_keys_neq!(wallet, self.owner, TwineError::OwnerCannotBeManager);
        let count = usize::from(self.manager_count);
        require!(count <= MAX_MANAGERS, TwineError::CorruptStore);
        require!(count < MAX_MANAGERS, TwineError::ManagerLimitReached);
        require!(
            !self.managers[..count].contains(&wallet),
            TwineError::ManagerAlreadyExists
        );
        self.managers[count] = wallet;
        self.manager_count = self
            .manager_count
            .checked_add(1)
            .ok_or(TwineError::ArithmeticOverflow)?;
        Ok(())
    }

    pub fn remove_manager(&mut self, wallet: Pubkey) -> Result<()> {
        let count = usize::from(self.manager_count);
        require!(count <= MAX_MANAGERS, TwineError::CorruptStore);
        let index = self.managers[..count]
            .iter()
            .position(|manager| manager == &wallet)
            .ok_or(TwineError::ManagerNotFound)?;
        for cursor in index..(count - 1) {
            self.managers[cursor] = self.managers[cursor + 1];
        }
        self.managers[count - 1] = Pubkey::default();
        self.manager_count = self
            .manager_count
            .checked_sub(1)
            .ok_or(TwineError::ArithmeticOverflow)?;
        Ok(())
    }

    pub fn is_authorized(&self, wallet: Pubkey) -> bool {
        wallet == self.owner
            || self
                .managers
                .get(..usize::from(self.manager_count))
                .is_some_and(|managers| managers.contains(&wallet))
    }
}

#[account]
pub struct Product {
    pub store: Pubkey,
    pub sku: String,
    pub name: String,
    pub price: u64,
    pub stock: u64,
    pub bump: u8,
}

impl Product {
    pub const SPACE: usize = 8 + 32 + 4 + MAX_SKU_BYTES + 4 + MAX_PRODUCT_NAME_BYTES + 8 + 8 + 1;
}

#[event]
pub struct StoreInitialized {
    pub store: Pubkey,
    pub owner: Pubkey,
}
#[event]
pub struct ManagerChanged {
    pub store: Pubkey,
    pub manager: Pubkey,
    pub added: bool,
}
#[event]
pub struct ProductRegistered {
    pub store: Pubkey,
    pub sku: String,
    pub price: u64,
}
#[event]
pub struct ProductUpdated {
    pub store: Pubkey,
    pub sku: String,
    pub name: String,
    pub price: u64,
}
#[event]
pub struct StockChanged {
    pub store: Pubkey,
    pub sku: String,
    pub delta: i128,
    pub new_stock: u64,
    pub buyer: Pubkey,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryMovementReason {
    LegacyUnspecified,
    Purchase,
    Sale,
    Return,
    Damage,
    TransferIn,
    TransferOut,
    Correction,
}

#[event]
pub struct InventoryMovementRecorded {
    pub schema_version: u8,
    pub store: Pubkey,
    pub sku: String,
    pub actor: Pubkey,
    pub delta: i128,
    pub resulting_stock: u64,
    pub reason: InventoryMovementReason,
    pub external_reference: Option<String>,
}

#[event]
pub struct ProductDeleted {
    pub store: Pubkey,
    pub sku: String,
}

#[error_code]
pub enum TwineError {
    #[msg("The store owner cannot also be a manager.")]
    OwnerCannotBeManager,
    #[msg("The manager already exists.")]
    ManagerAlreadyExists,
    #[msg("The store manager limit has been reached.")]
    ManagerLimitReached,
    #[msg("The manager does not exist.")]
    ManagerNotFound,
    #[msg("The signer is not authorized for this store.")]
    Unauthorized,
    #[msg("The stored manager count is invalid.")]
    CorruptStore,
    #[msg("SKU cannot be empty.")]
    EmptySku,
    #[msg("SKU exceeds 32 UTF-8 bytes.")]
    SkuTooLong,
    #[msg("SKU must already be trimmed and uppercase.")]
    SkuNotNormalized,
    #[msg("SKU contains a control character.")]
    InvalidSku,
    #[msg("SKU must be uppercase.")]
    SkuNotUppercase,
    #[msg("Product name cannot be empty.")]
    EmptyProductName,
    #[msg("Product name exceeds 64 UTF-8 bytes.")]
    ProductNameTooLong,
    #[msg("Product price must be greater than zero.")]
    InvalidPrice,
    #[msg("Quantity must be greater than zero.")]
    InvalidQuantity,
    #[msg("Insufficient stock.")]
    InsufficientStock,
    #[msg("Product cannot be deleted while stock is non-zero.")]
    ProductHasStock,
    #[msg("Arithmetic overflow.")]
    ArithmeticOverflow,
    #[msg("The movement reason does not match the stock delta direction.")]
    MovementReasonDirectionMismatch,
    #[msg("External reference cannot be empty.")]
    InvalidExternalReference,
    #[msg("External reference exceeds 64 UTF-8 bytes.")]
    ExternalReferenceTooLong,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_allocations_match_serialized_layouts() {
        let store_data_len = 8 + 32 + 1 + 1 + (32 * MAX_MANAGERS) + 26;
        assert_eq!(store_data_len, STORE_SPACE);
        assert_eq!(Product::SPACE, 161);
    }

    #[test]
    fn sku_validation_enforces_normalized_utf8_bytes() {
        assert!(validate_sku("SKU-123").is_ok());
        assert!(validate_sku("sku-123").is_err());
        assert!(validate_sku(" SKU-123").is_err());
        assert!(validate_sku("123456789012345678901234567890123").is_err());
    }

    #[test]
    fn movement_reason_must_match_delta_direction() {
        assert!(validate_movement_reason(5, InventoryMovementReason::Purchase).is_ok());
        assert!(validate_movement_reason(-5, InventoryMovementReason::Sale).is_ok());
        assert!(validate_movement_reason(-5, InventoryMovementReason::Purchase).is_err());
        assert!(validate_movement_reason(5, InventoryMovementReason::Sale).is_err());
        assert!(validate_movement_reason(-5, InventoryMovementReason::Correction).is_ok());
        assert!(validate_movement_reason(5, InventoryMovementReason::LegacyUnspecified).is_ok());
    }

    #[test]
    fn external_reference_is_optional_nonempty_and_utf8_bounded() {
        assert!(validate_external_reference(None).is_ok());
        assert!(validate_external_reference(Some(&"R".repeat(64))).is_ok());
        assert!(validate_external_reference(Some(&"R".repeat(65))).is_err());
        assert!(validate_external_reference(Some("   ")).is_err());
        assert!(validate_external_reference(Some(&"é".repeat(33))).is_err());
    }

    #[test]
    fn store_authorization_respects_owner_and_manager_set() {
        let owner = Pubkey::new_unique();
        let manager = Pubkey::new_unique();
        let stranger = Pubkey::new_unique();
        let mut managers = [Pubkey::default(); MAX_MANAGERS];
        managers[0] = manager;
        let store = Store {
            owner,
            bump: 1,
            manager_count: 1,
            managers,
            reserved: [0; 26],
        };
        assert!(store.is_authorized(owner));
        assert!(store.is_authorized(manager));
        assert!(!store.is_authorized(stranger));
    }
    #[test]
    fn manager_rules_enforce_owner_exclusion_uniqueness_and_capacity() {
        let owner = Pubkey::new_unique();
        let mut store = Store {
            owner,
            bump: 1,
            manager_count: 0,
            managers: [Pubkey::default(); MAX_MANAGERS],
            reserved: [0; 26],
        };
        assert!(store.add_manager(owner).is_err());
        let managers: Vec<Pubkey> = (0..MAX_MANAGERS).map(|_| Pubkey::new_unique()).collect();
        for manager in &managers {
            store.add_manager(*manager).unwrap();
        }
        assert_eq!(usize::from(store.manager_count), MAX_MANAGERS);
        assert!(store.add_manager(Pubkey::new_unique()).is_err());
        assert!(store.add_manager(managers[0]).is_err());
        store.remove_manager(managers[0]).unwrap();
        assert_eq!(usize::from(store.manager_count), MAX_MANAGERS - 1);
    }
}
