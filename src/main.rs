use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use dialoguer::{Confirm, Input};
use serde::Deserialize;
use std::path::PathBuf;
use subxt::{OnlineClient, PolkadotConfig};
use subxt_signer::sr25519::Keypair;
use subxt_signer::SecretUri;

#[subxt::subxt(runtime_metadata_path = "metadata.scale")]
pub mod runtime {}

#[derive(Debug, Clone, ValueEnum)]
enum Chain {
    Polkadot,
    Kusama,
}

impl Chain {
    fn asset_hub_rpc(&self) -> &'static str {
        match self {
            Chain::Polkadot => "wss://polkadot-asset-hub-rpc.polkadot.io",
            Chain::Kusama => "wss://kusama-asset-hub-rpc.polkadot.io",
        }
    }

    fn people_rpc(&self) -> &'static str {
        match self {
            Chain::Polkadot => "wss://polkadot-people-rpc.polkadot.io",
            Chain::Kusama => "wss://kusama-people-rpc.polkadot.io",
        }
    }

    fn decimals(&self) -> u8 {
        match self {
            Chain::Polkadot => 10,
            Chain::Kusama => 12,
        }
    }

    fn symbol(&self) -> &'static str {
        match self {
            Chain::Polkadot => "DOT",
            Chain::Kusama => "KSM",
        }
    }
}

#[derive(Debug, Deserialize)]
struct BatchPayment {
    address: String,
    amount: String,
    #[serde(default)]
    note: String,
}

#[derive(Parser)]
#[command(name = "polkacli")]
#[command(about = "minimalistic polkadot/kusama cli wallet", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[arg(long, env = "POLKADOT_RPC")]
    rpc: Option<String>,

    #[arg(long, short, value_enum, default_value = "kusama")]
    chain: Chain,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "send native tokens")]
    Send {
        #[arg(long)]
        to: String,

        #[arg(long)]
        amount: String,

        #[arg(long, env = "POLKADOT_SEED")]
        seed: String,
    },

    #[command(about = "check balance")]
    Balance {
        #[arg(long)]
        address: Option<String>,

        #[arg(long, env = "POLKADOT_SEED")]
        seed: Option<String>,
    },

    #[command(about = "batch send native tokens from csv file")]
    BatchSend {
        #[arg(long, short)]
        file: PathBuf,

        #[arg(long, env = "POLKADOT_SEED")]
        seed: String,

        #[arg(long, help = "execute without confirmation")]
        yes: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let rpc = cli
        .rpc
        .as_deref()
        .unwrap_or_else(|| cli.chain.asset_hub_rpc());

    let client = OnlineClient::<PolkadotConfig>::from_url(rpc)
        .await
        .context("failed to connect to rpc")?;

    match cli.command {
        Commands::Send { to, amount, seed } => {
            let amount_planck = parse_amount(&amount, cli.chain.decimals())?;
            send_native(&client, &to, amount_planck, &seed, &cli.chain).await?;
        }
        Commands::Balance { address, seed } => {
            check_balance(&client, address, seed, &cli.chain).await?;
        }
        Commands::BatchSend { file, seed, yes } => {
            batch_send(&client, &file, &seed, yes, &cli.chain).await?;
        }
    }

    Ok(())
}

async fn send_native(
    client: &OnlineClient<PolkadotConfig>,
    to: &str,
    amount: u128,
    seed: &str,
    chain: &Chain,
) -> Result<()> {
    let uri: SecretUri = seed.parse().context("invalid seed phrase")?;
    let from = Keypair::from_uri(&uri).context("failed to derive keypair")?;

    let dest = parse_address(to)?;

    let tx = runtime::tx().balances().transfer_allow_death(dest, amount);

    let hash = client
        .tx()
        .sign_and_submit_default(&tx, &from)
        .await
        .context("failed to submit transaction")?;

    println!(
        "{} transfer submitted: {}",
        chain.symbol(),
        hex::encode(hash)
    );

    Ok(())
}

async fn check_balance(
    client: &OnlineClient<PolkadotConfig>,
    address: Option<String>,
    seed: Option<String>,
    chain: &Chain,
) -> Result<()> {
    let address = match address {
        Some(addr) => addr,
        None => {
            let seed_str = seed
                .as_ref()
                .context("either --address or --seed must be provided")?;
            let uri: SecretUri = seed_str.parse().context("invalid seed phrase")?;
            let keypair = Keypair::from_uri(&uri).context("failed to derive keypair")?;
            keypair.public_key().to_account_id().to_string()
        }
    };

    let account_id: subxt::utils::AccountId32 = address.parse().context("invalid ss58 address")?;

    let balance_addr = runtime::storage().system().account(&account_id);
    let account_info = client
        .storage()
        .at_latest()
        .await?
        .fetch(&balance_addr)
        .await?;

    if let Some(info) = account_info {
        let free = info.data.free;
        let reserved = info.data.reserved;
        println!("address: {}", address);
        println!(
            "free: {}",
            format_balance(free, chain.decimals(), chain.symbol())
        );
        println!(
            "reserved: {}",
            format_balance(reserved, chain.decimals(), chain.symbol())
        );
    } else {
        println!("address: {}", address);
        println!("balance: 0 {} (account not found)", chain.symbol());
    }

    Ok(())
}

fn parse_amount(amount_str: &str, decimals: u8) -> Result<u128> {
    let parts: Vec<&str> = amount_str.split('.').collect();
    let multiplier = 10_u128.pow(decimals as u32);

    match parts.len() {
        1 => {
            let whole: u128 = parts[0].parse().context("invalid amount")?;
            Ok(whole * multiplier)
        }
        2 => {
            let whole: u128 = if parts[0].is_empty() {
                0
            } else {
                parts[0].parse().context("invalid whole part")?
            };
            let frac_str = parts[1];
            let frac_len = frac_str.len().min(decimals as usize);
            let padded_frac = format!("{:0<width$}", &frac_str[..frac_len], width = decimals as usize);
            let frac: u128 = padded_frac.parse().context("invalid fraction")?;
            Ok(whole * multiplier + frac)
        }
        _ => anyhow::bail!("invalid amount format"),
    }
}

fn format_balance(amount: u128, decimals: u8, symbol: &str) -> String {
    if decimals == 0 {
        return format!("{} {}", amount, symbol);
    }

    let divisor = 10_u128.pow(decimals as u32);
    let whole = amount / divisor;
    let fraction = amount % divisor;

    let fraction_str = format!("{:0width$}", fraction, width = decimals as usize);
    let trimmed = fraction_str.trim_end_matches('0');

    if trimmed.is_empty() {
        format!("{} {}", whole, symbol)
    } else {
        format!("{}.{} {}", whole, trimmed, symbol)
    }
}

async fn batch_send(
    client: &OnlineClient<PolkadotConfig>,
    file: &PathBuf,
    seed: &str,
    yes: bool,
    chain: &Chain,
) -> Result<()> {
    let uri: SecretUri = seed.parse().context("invalid seed phrase")?;
    let from = Keypair::from_uri(&uri).context("failed to derive keypair")?;
    let from_addr = from.public_key().to_account_id();

    // read csv
    let mut reader = csv::Reader::from_path(file).context("failed to read csv file")?;
    let mut payments: Vec<BatchPayment> = Vec::new();

    for result in reader.deserialize() {
        let payment: BatchPayment = result.context("failed to parse csv row")?;
        payments.push(payment);
    }

    if payments.is_empty() {
        anyhow::bail!("no payments in file");
    }

    // calculate total
    let mut total: u128 = 0;
    println!("\nbatch payment summary ({}):\n", chain.symbol());
    println!("{:<50} {:>15} {}", "address", "amount", "note");
    println!("{}", "-".repeat(80));

    for p in &payments {
        let amount = parse_amount(&p.amount, chain.decimals())?;
        total += amount;
        println!("{:<50} {:>15} {}", p.address, p.amount, p.note);
    }

    let total_formatted = format_balance(total, chain.decimals(), chain.symbol());
    println!("{}", "-".repeat(80));
    println!("{:<50} {:>15}", "total", total_formatted);
    println!("\nfrom: {}", from_addr);

    if !yes {
        let confirm = Confirm::new()
            .with_prompt("proceed with batch transfer?")
            .default(false)
            .interact()
            .context("failed to get confirmation")?;

        if !confirm {
            println!("cancelled");
            return Ok(());
        }
    }

    // execute transfers
    println!("\nexecuting transfers...\n");

    for (i, p) in payments.iter().enumerate() {
        let amount = parse_amount(&p.amount, chain.decimals())?;
        let dest = parse_address(&p.address)?;
        let tx = runtime::tx().balances().transfer_allow_death(dest, amount);

        match client.tx().sign_and_submit_default(&tx, &from).await {
            Ok(hash) => {
                println!(
                    "[{}/{}] {} -> {} {} ({})",
                    i + 1,
                    payments.len(),
                    &p.address[..8],
                    p.amount,
                    chain.symbol(),
                    hex::encode(hash)
                );
            }
            Err(e) => {
                println!(
                    "[{}/{}] {} -> {} {} FAILED: {}",
                    i + 1,
                    payments.len(),
                    &p.address[..8],
                    p.amount,
                    chain.symbol(),
                    e
                );
            }
        }
    }

    println!("\nbatch complete");
    Ok(())
}

fn parse_address(addr: &str) -> Result<subxt::utils::MultiAddress<subxt::utils::AccountId32, ()>> {
    let account_id: subxt::utils::AccountId32 = addr.parse().context("invalid ss58 address")?;
    Ok(subxt::utils::MultiAddress::Id(account_id))
}
