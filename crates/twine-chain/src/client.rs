//! Blocking Solana RPC client bridged into async callers.

use crate::ChainError;
use solana_client::{
    rpc_client::RpcClient,
    rpc_config::RpcProgramAccountsConfig,
    rpc_filter::{Memcmp, RpcFilterType},
};
use solana_sdk::{
    account::Account,
    hash::Hash,
    instruction::Instruction,
    pubkey::Pubkey,
    signature::{Keypair, Signature, Signer},
    transaction::Transaction,
};
use std::sync::Arc;

/// Cloneable RPC adapter. Network calls run on Tokio's blocking pool.
#[derive(Clone)]
pub struct ChainClient {
    rpc: Arc<RpcClient>,
    program_id: Pubkey,
}

impl ChainClient {
    pub fn new(rpc_url: impl Into<String>, program_id: Pubkey) -> Self {
        Self {
            rpc: Arc::new(RpcClient::new(rpc_url.into())),
            program_id,
        }
    }

    pub fn program_id(&self) -> Pubkey {
        self.program_id
    }

    pub async fn get_account(&self, address: Pubkey) -> Result<Account, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        tokio::task::spawn_blocking(move || rpc.get_account(&address))
            .await
            .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
            .map_err(|error| ChainError(format!("get account {address}: {error}")))
    }

    pub async fn latest_blockhash(&self) -> Result<Hash, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        tokio::task::spawn_blocking(move || rpc.get_latest_blockhash())
            .await
            .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
            .map_err(|error| ChainError(format!("get latest blockhash: {error}")))
    }

    pub async fn send_and_confirm(
        &self,
        transaction: Transaction,
    ) -> Result<Signature, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        tokio::task::spawn_blocking(move || rpc.send_and_confirm_transaction(&transaction))
            .await
            .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
            .map_err(|error| ChainError(format!("send and confirm transaction: {error}")))
    }

    /// Fetch program accounts whose serialized Product.store field matches the
    /// supplied Store PDA. Product.store begins after the 8-byte Anchor
    /// account discriminator.
    pub async fn get_products_for_store(
        &self,
        store: Pubkey,
    ) -> Result<Vec<(Pubkey, Account)>, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        let program_id = self.program_id;
        tokio::task::spawn_blocking(move || {
            let config = RpcProgramAccountsConfig {
                filters: Some(vec![RpcFilterType::Memcmp(Memcmp::new_raw_bytes(
                    8,
                    store.to_bytes().to_vec(),
                ))]),
                ..RpcProgramAccountsConfig::default()
            };
            rpc.get_program_accounts_with_config(&program_id, config)
        })
        .await
        .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
        .map_err(|error| ChainError(format!("list products for store {store}: {error}")))
    }

    /// Build, sign, submit, and confirm one instruction using the supplied
    /// wallet as fee payer and transaction signer.
    pub async fn send_instruction(
        &self,
        instruction: Instruction,
        payer: Keypair,
    ) -> Result<Signature, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        tokio::task::spawn_blocking(move || {
            let blockhash = rpc
                .get_latest_blockhash()
                .map_err(|error| ChainError(format!("get latest blockhash: {error}")))?;
            let transaction = Transaction::new_signed_with_payer(
                &[instruction],
                Some(&payer.pubkey()),
                &[&payer],
                blockhash,
            );
            rpc.send_and_confirm_transaction(&transaction)
                .map_err(|error| ChainError(format!("send and confirm transaction: {error}")))
        })
        .await
        .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rpc_transport_errors_are_wrapped_in_chain_error() {
        let client = ChainClient::new("http://127.0.0.1:1", Pubkey::new_unique());
        let error = client.get_account(Pubkey::new_unique()).await.unwrap_err();
        assert!(error.to_string().contains("get account"));
    }
}
