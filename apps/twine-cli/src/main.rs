use clap::{Parser, Subcommand};
use comfy_table::{presets::UTF8_FULL, Table};
use sha2::{Digest, Sha256};
use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    signature::{read_keypair_file, Keypair, Signer},
    system_program,
};
use std::{error::Error, str::FromStr};
use twine_chain::{derive_product_pda, derive_store_pda, ChainClient};
use twine_core::{Product, Sku};

const DEFAULT_PROGRAM_ID: &str = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";

#[derive(Debug, Parser)]
#[command(name = "twine", version, about = "Twine Solana inventory toolkit")]
struct Cli {
    #[arg(long, global = true, env = "TWINE_PROGRAM_ID", default_value = DEFAULT_PROGRAM_ID)]
    program_id: String,
    #[arg(
        long,
        global = true,
        env = "TWINE_RPC_URL",
        default_value = "http://127.0.0.1:8899"
    )]
    rpc_url: String,
    #[arg(long, global = true, env = "TWINE_KEYPAIR")]
    keypair: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Sku {
        #[command(subcommand)]
        command: SkuCommand,
    },
    Pda {
        #[command(subcommand)]
        command: PdaCommand,
    },
    Store {
        #[command(subcommand)]
        command: StoreCommand,
    },
    Manager {
        #[command(subcommand)]
        command: ManagerCommand,
    },
    Product {
        #[command(subcommand)]
        command: ProductCommand,
    },
    Stock {
        #[command(subcommand)]
        command: StockCommand,
    },
}

#[derive(Debug, Subcommand)]
enum SkuCommand {
    Validate { value: String },
}

#[derive(Debug, Subcommand)]
enum PdaCommand {
    Store { owner: String },
    Product { store: String, sku: String },
}

#[derive(Debug, Subcommand)]
enum StoreCommand {
    Init,
}

#[derive(Debug, Subcommand)]
enum ManagerCommand {
    Add { store: String, manager: String },
    Remove { store: String, manager: String },
}

#[derive(Debug, Subcommand)]
enum ProductCommand {
    Register {
        store: String,
        sku: String,
        name: String,
        price: u64,
    },
    Update {
        store: String,
        sku: String,
        name: String,
        price: u64,
    },
    Delete {
        store: String,
        sku: String,
    },
}

#[derive(Debug, Subcommand)]
enum StockCommand {
    Add {
        store: String,
        sku: String,
        quantity: u64,
    },
    Remove {
        store: String,
        sku: String,
        quantity: u64,
    },
    Adjust {
        store: String,
        sku: String,
        #[arg(allow_hyphen_values = true)]
        delta: i64,
        reason: String,
        external_reference: Option<String>,
    },
}

fn parse_pubkey(value: &str, label: &str) -> Result<Pubkey, Box<dyn Error>> {
    Pubkey::from_str(value).map_err(|error| format!("invalid {label} public key: {error}").into())
}

fn table(headers: &[&str], values: &[String]) {
    let mut output = Table::new();
    output.load_preset(UTF8_FULL);
    output.set_header(headers.to_vec());
    output.add_row(values.to_vec());
    println!("{output}");
}

fn anchor_instruction(
    program_id: Pubkey,
    name: &str,
    accounts: Vec<AccountMeta>,
    args: &[u8],
) -> Instruction {
    let digest = Sha256::digest(format!("global:{name}").as_bytes());
    let mut data = digest[..8].to_vec();
    data.extend_from_slice(args);
    Instruction {
        program_id,
        accounts,
        data,
    }
}

fn encode_string(value: &str, data: &mut Vec<u8>) {
    data.extend_from_slice(&(value.len() as u32).to_le_bytes());
    data.extend_from_slice(value.as_bytes());
}

fn payer(path: Option<&str>) -> Result<Keypair, Box<dyn Error>> {
    let path = path.ok_or("this command requires --keypair or TWINE_KEYPAIR")?;
    read_keypair_file(path)
        .map_err(|error| format!("failed to read keypair {path}: {error}").into())
}

async fn submit(
    chain: &ChainClient,
    instruction: Instruction,
    payer: Keypair,
) -> Result<(), Box<dyn Error>> {
    let signature = chain.send_instruction(instruction, payer).await?;
    table(
        &["Transaction signature", "Status"],
        &[signature.to_string(), "confirmed".to_owned()],
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let program_id = parse_pubkey(&cli.program_id, "program")?;

    match cli.command {
        Command::Sku {
            command: SkuCommand::Validate { value },
        } => {
            let sku = Sku::parse(&value)?;
            table(
                &["Input", "Normalized SKU", "UTF-8 bytes"],
                &[value, sku.to_string(), sku.as_bytes().len().to_string()],
            );
        }
        Command::Pda {
            command: PdaCommand::Store { owner },
        } => {
            let owner = parse_pubkey(&owner, "owner")?;
            let (address, bump) = derive_store_pda(&owner, &program_id);
            table(
                &["Account", "Address", "Bump"],
                &["Store".to_owned(), address.to_string(), bump.to_string()],
            );
        }
        Command::Pda {
            command: PdaCommand::Product { store, sku },
        } => {
            let store = parse_pubkey(&store, "store")?;
            let sku = Sku::parse(sku)?;
            let (address, bump) = derive_product_pda(&store, &sku, &program_id);
            table(
                &["Account", "SKU", "Address", "Bump"],
                &[
                    "Product".to_owned(),
                    sku.to_string(),
                    address.to_string(),
                    bump.to_string(),
                ],
            );
        }
        Command::Store {
            command: StoreCommand::Init,
        } => {
            let signer = payer(cli.keypair.as_deref())?;
            let owner = signer.pubkey();
            let (store, _) = derive_store_pda(&owner, &program_id);
            let instruction = anchor_instruction(
                program_id,
                "initialize_store",
                vec![
                    AccountMeta::new(store, false),
                    AccountMeta::new(owner, true),
                    AccountMeta::new_readonly(system_program::ID, false),
                ],
                &[],
            );
            let chain = ChainClient::new(cli.rpc_url, program_id);
            submit(&chain, instruction, signer).await?;
            table(&["Store", "Owner"], &[store.to_string(), owner.to_string()]);
        }
        Command::Manager { command } => {
            let signer = payer(cli.keypair.as_deref())?;
            let owner = signer.pubkey();
            let (store_text, manager_text, instruction_name) = match command {
                ManagerCommand::Add { store, manager } => (store, manager, "add_manager"),
                ManagerCommand::Remove { store, manager } => (store, manager, "remove_manager"),
            };
            let store = parse_pubkey(&store_text, "store")?;
            let manager = parse_pubkey(&manager_text, "manager")?;
            let args = manager.to_bytes().to_vec();
            let instruction = anchor_instruction(
                program_id,
                instruction_name,
                vec![
                    AccountMeta::new(store, false),
                    AccountMeta::new_readonly(owner, true),
                ],
                &args,
            );
            let chain = ChainClient::new(cli.rpc_url, program_id);
            submit(&chain, instruction, signer).await?;
        }
        Command::Product { command } => {
            let signer = payer(cli.keypair.as_deref())?;
            let authority = signer.pubkey();
            let chain = ChainClient::new(cli.rpc_url, program_id);
            match command {
                ProductCommand::Register {
                    store,
                    sku,
                    name,
                    price,
                } => {
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let name = name.trim().to_owned();
                    Product::new(sku.clone(), name.clone(), price)?;
                    if name.as_bytes().len() > 64 {
                        return Err("product name exceeds 64 UTF-8 bytes".into());
                    }
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let mut args = Vec::new();
                    encode_string(sku.as_str(), &mut args);
                    encode_string(&name, &mut args);
                    args.extend_from_slice(&price.to_le_bytes());
                    let instruction = anchor_instruction(
                        program_id,
                        "create_product",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new(authority, true),
                            AccountMeta::new_readonly(system_program::ID, false),
                        ],
                        &args,
                    );
                    submit(&chain, instruction, signer).await?;
                    table(
                        &["Product PDA", "SKU"],
                        &[product.to_string(), sku.to_string()],
                    );
                }
                ProductCommand::Update {
                    store,
                    sku,
                    name,
                    price,
                } => {
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let name = name.trim().to_owned();
                    Product::new(sku.clone(), name.clone(), price)?;
                    if name.as_bytes().len() > 64 {
                        return Err("product name exceeds 64 UTF-8 bytes".into());
                    }
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let mut args = Vec::new();
                    encode_string(&name, &mut args);
                    args.extend_from_slice(&price.to_le_bytes());
                    let instruction = anchor_instruction(
                        program_id,
                        "update_product",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new_readonly(authority, true),
                        ],
                        &args,
                    );
                    submit(&chain, instruction, signer).await?;
                }
                ProductCommand::Delete { store, sku } => {
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let instruction = anchor_instruction(
                        program_id,
                        "delete_product",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new(authority, true),
                        ],
                        &[],
                    );
                    submit(&chain, instruction, signer).await?;
                }
            }
        }
        Command::Stock { command } => {
            let signer = payer(cli.keypair.as_deref())?;
            let authority = signer.pubkey();
            let chain = ChainClient::new(cli.rpc_url, program_id);
            match command {
                StockCommand::Add {
                    store,
                    sku,
                    quantity,
                } => {
                    if quantity == 0 {
                        return Err("quantity must be greater than zero".into());
                    }
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let instruction = anchor_instruction(
                        program_id,
                        "increase_stock",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new_readonly(authority, true),
                        ],
                        &quantity.to_le_bytes(),
                    );
                    submit(&chain, instruction, signer).await?;
                }
                StockCommand::Remove {
                    store,
                    sku,
                    quantity,
                } => {
                    if quantity == 0 {
                        return Err("quantity must be greater than zero".into());
                    }
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let instruction = anchor_instruction(
                        program_id,
                        "decrease_stock",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new_readonly(authority, true),
                        ],
                        &quantity.to_le_bytes(),
                    );
                    submit(&chain, instruction, signer).await?;
                }
                StockCommand::Adjust {
                    store,
                    sku,
                    delta,
                    reason,
                    external_reference,
                } => {
                    if delta == 0 {
                        return Err("stock delta must be non-zero".into());
                    }
                    let reason_code = match reason.as_str() {
                        "purchase" => 1u8,
                        "sale" => 2,
                        "return" => 3,
                        "damage" => 4,
                        "transfer-in" => 5,
                        "transfer-out" => 6,
                        "correction" => 7,
                        _ => return Err("reason must be purchase, sale, return, damage, transfer-in, transfer-out, or correction".into()),
                    };
                    if let Some(reference) = external_reference.as_ref() {
                        if reference.trim().is_empty() || reference.as_bytes().len() > 64 {
                            return Err("external reference must contain 1..=64 UTF-8 bytes".into());
                        }
                    }
                    let store = parse_pubkey(&store, "store")?;
                    let sku = Sku::parse(sku)?;
                    let (product, _) = derive_product_pda(&store, &sku, &program_id);
                    let mut args = delta.to_le_bytes().to_vec();
                    args.push(reason_code);
                    match external_reference {
                        Some(reference) => {
                            args.push(1);
                            encode_string(&reference, &mut args);
                        }
                        None => args.push(0),
                    }
                    let instruction = anchor_instruction(
                        program_id,
                        "adjust_stock",
                        vec![
                            AccountMeta::new_readonly(store, false),
                            AccountMeta::new(product, false),
                            AccountMeta::new_readonly(authority, true),
                        ],
                        &args,
                    );
                    submit(&chain, instruction, signer).await?;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_parses_sku_and_transaction_commands() {
        assert!(Cli::try_parse_from(["twine", "sku", "validate", "item-01"]).is_ok());
        assert!(Cli::try_parse_from(["twine", "store", "init"]).is_ok());
        assert!(Cli::try_parse_from([
            "twine",
            "product",
            "register",
            "Store111111111111111111111111111111111111",
            "SKU-1",
            "Widget",
            "250"
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "twine",
            "product",
            "update",
            "Store111111111111111111111111111111111111",
            "SKU-1",
            "Widget Pro",
            "375"
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "twine",
            "stock",
            "adjust",
            "Store111111111111111111111111111111111111",
            "SKU-1",
            "-3",
            "sale",
            "ORDER-42"
        ])
        .is_ok());
    }

    #[test]
    fn anchor_instruction_uses_expected_discriminator() {
        let program_id = Pubkey::new_unique();
        let instruction = anchor_instruction(program_id, "initialize_store", Vec::new(), &[]);
        let expected = Sha256::digest(b"global:initialize_store");
        assert_eq!(instruction.data, expected[..8]);
    }

    #[test]
    fn borsh_string_encoding_is_length_prefixed_utf8() {
        let mut encoded = Vec::new();
        encode_string("SKU-1", &mut encoded);
        assert_eq!(&encoded[..4], &5_u32.to_le_bytes());
        assert_eq!(&encoded[4..], b"SKU-1");
    }

    #[test]
    fn transaction_commands_require_a_keypair_path() {
        assert!(payer(None).is_err());
    }
}
