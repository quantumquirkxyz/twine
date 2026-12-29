//! Store ownership and manager authorization rules.

use std::fmt;

pub const MAX_MANAGERS: usize = 16;
pub type WalletAddress = [u8; 32];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    OwnerCannotBeManager,
    DuplicateManager,
    ManagerLimitReached,
    ManagerNotFound,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OwnerCannotBeManager => write!(f, "store owner cannot be added as a manager"),
            Self::DuplicateManager => write!(f, "wallet is already a manager"),
            Self::ManagerLimitReached => write!(f, "store manager limit reached"),
            Self::ManagerNotFound => write!(f, "wallet is not a manager"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Domain representation of a store. PDA derivation and account serialization
/// belong to the chain/program layer, not this chain-agnostic type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    owner: WalletAddress,
    managers: Vec<WalletAddress>,
}

impl Store {
    pub fn new(owner: WalletAddress) -> Self {
        Self {
            owner,
            managers: Vec::with_capacity(MAX_MANAGERS),
        }
    }

    pub fn owner(&self) -> &WalletAddress {
        &self.owner
    }
    pub fn managers(&self) -> &[WalletAddress] {
        &self.managers
    }

    pub fn is_owner(&self, wallet: &WalletAddress) -> bool {
        &self.owner == wallet
    }

    pub fn is_manager(&self, wallet: &WalletAddress) -> bool {
        self.managers.contains(wallet)
    }

    pub fn can_manage(&self, wallet: &WalletAddress) -> bool {
        self.is_owner(wallet) || self.is_manager(wallet)
    }

    pub fn add_manager(&mut self, wallet: WalletAddress) -> Result<(), StoreError> {
        if wallet == self.owner {
            return Err(StoreError::OwnerCannotBeManager);
        }
        if self.managers.contains(&wallet) {
            return Err(StoreError::DuplicateManager);
        }
        if self.managers.len() >= MAX_MANAGERS {
            return Err(StoreError::ManagerLimitReached);
        }
        self.managers.push(wallet);
        Ok(())
    }

    pub fn remove_manager(&mut self, wallet: &WalletAddress) -> Result<(), StoreError> {
        let Some(index) = self.managers.iter().position(|manager| manager == wallet) else {
            return Err(StoreError::ManagerNotFound);
        };
        self.managers.remove(index);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wallet(byte: u8) -> WalletAddress {
        [byte; 32]
    }

    #[test]
    fn owner_is_authorized_but_cannot_be_a_manager() {
        let mut store = Store::new(wallet(1));
        assert!(store.can_manage(&wallet(1)));
        assert_eq!(
            store.add_manager(wallet(1)),
            Err(StoreError::OwnerCannotBeManager)
        );
    }

    #[test]
    fn manager_cap_is_sixteen() {
        let mut store = Store::new(wallet(0));
        for id in 1..=MAX_MANAGERS {
            store.add_manager(wallet(id as u8)).unwrap();
        }
        assert_eq!(
            store.add_manager(wallet(17)),
            Err(StoreError::ManagerLimitReached)
        );
    }

    #[test]
    fn manager_can_be_removed() {
        let mut store = Store::new(wallet(1));
        store.add_manager(wallet(2)).unwrap();
        store.remove_manager(&wallet(2)).unwrap();
        assert!(!store.is_manager(&wallet(2)));
    }
}
