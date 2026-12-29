//! Buyer identity constants shared by inventory workflows.

use crate::WalletAddress;

/// Sentinel wallet used for in-person sales without a connected buyer wallet.
pub const WALK_IN_BUYER: WalletAddress = [0; 32];
