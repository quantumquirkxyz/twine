use clap::{Parser, Subcommand};
use comfy_table::{presets::UTF8_FULL, Table};
use solana_sdk::pubkey::Pubkey;
use std::{error::Error, str::FromStr};
use twine_chain::{derive_product_pda, derive_store_pda};
use twine_core::Sku;

const DEFAULT_PROGRAM_ID: &str = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";

#[derive(Debug, Parser)]
#[command(name = "twine", version, about = "Twine Solana inventory toolkit")]
struct Cli {
    /// Override the deployed Twine program ID.
    #[arg(long, global = true, env = "TWINE_PROGRAM_ID", default_value = DEFAULT_PROGRAM_ID)]
    program_id: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate and normalize an inventory SKU.
    Sku {
        #[command(subcommand)]
        command: SkuCommand,
    },
    /// Derive deterministic Solana program addresses.
    Pda {
        #[command(subcommand)]
        command: PdaCommand,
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

fn parse_pubkey(value: &str, label: &str) -> Result<Pubkey, Box<dyn Error>> {
    Pubkey::from_str(value).map_err(|error| format!("invalid {label} public key: {error}").into())
}

fn print_table(headers: &[&str], values: &[String]) {
    let mut table = Table::new();
    table.load_preset(UTF8_FULL);
    table.set_header(headers.to_vec());
    table.add_row(values.to_vec());
    println!("{table}");
}

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let program_id = parse_pubkey(&cli.program_id, "program")?;

    match cli.command {
        Command::Sku { command: SkuCommand::Validate { value } } => {
            let sku = Sku::parse(&value)?;
            print_table(
                &["Input", "Normalized SKU", "UTF-8 bytes"],
                &[value, sku.to_string(), sku.as_bytes().len().to_string()],
            );
        }
        Command::Pda { command: PdaCommand::Store { owner } } => {
            let owner = parse_pubkey(&owner, "owner")?;
            let (address, bump) = derive_store_pda(&owner, &program_id);
            print_table(
                &["Account", "Address", "Bump"],
                &["Store".to_owned(), address.to_string(), bump.to_string()],
            );
        }
        Command::Pda { command: PdaCommand::Product { store, sku } } => {
            let store = parse_pubkey(&store, "store")?;
            let sku = Sku::parse(sku)?;
            let (address, bump) = derive_product_pda(&store, &sku, &program_id);
            print_table(
                &["Account", "SKU", "Address", "Bump"],
                &["Product".to_owned(), sku.to_string(), address.to_string(), bump.to_string()],
            );
        }
    }

    Ok(())
}
