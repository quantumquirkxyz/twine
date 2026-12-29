//! Blocking Solana RPC client bridged into async callers.

use crate::ChainError;
use solana_client::rpc_client::RpcClient;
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
        Self { rpc: Arc::new(RpcClient::new(rpc_url.into())), program_id }
    }

    pub fn program_id(&self) -> Pubkey { self.program_id }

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

    pub async fn send_and_confirm(&self, transaction: Transaction) -> Result<Signature, ChainError> {
        let rpc = Arc::clone(&self.rpc);
        tokio::task::spawn_blocking(move || rpc.send_and_confirm_transaction(&transaction))
            .await
            .map_err(|error| ChainError(format!("RPC worker failed: {error}")))?
            .map_err(|error| ChainError(format!("send and confirm transaction: {error}")))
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
            let blockhash = rpc.get_latest_blockhash()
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
