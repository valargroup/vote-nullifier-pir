//! Build the Bonsai address list for an authenticated chain snapshot.

use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use clap::Args as ClapArgs;
use hex::FromHex;
use pir_types::ZcashNetwork;
use voting_crypto_deps::pasta_curves::group::ff::PrimeField;
use zakura_chain::block;

use crate::{
    address_list::{AddressList, Coins, BALLOT_ZATOSHIS},
    cmd_verify_root::parse_root,
    raw_block_rpc::RawBlockRpc,
    root_verifier::authenticate_block,
};

#[derive(ClapArgs)]
pub(crate) struct Args {
    /// Network belonging to the independently authenticated snapshot.
    #[arg(long)]
    zcash_network: ZcashNetwork,
    /// Exact snapshot height (at/after NU8 activation and divisible by ten).
    #[arg(long)]
    height: u64,
    /// Independently authenticated ending block hash, in RPC display hex order.
    #[arg(long)]
    trusted_block_hash: String,
    /// Root of a list to check, as canonical field hex. A different result fails.
    #[arg(long)]
    expected_root: Option<String>,
    /// Explicit raw-block JSON-RPC source; may be untrusted. No LWD env overrides.
    #[arg(long)]
    block_rpc_url: String,
    /// Optional node RPC cookie file containing user:password.
    #[arg(long)]
    block_rpc_cookie_file: Option<PathBuf>,
    /// Timeout per raw-block RPC attempt; transient failures get at most 3 attempts.
    #[arg(long, default_value_t = 30)]
    http_timeout_secs: u64,
    /// File to write the list to, replacing any file there.
    #[arg(long)]
    out: PathBuf,
}

/// Read exactly activation..=height, write the list and print one JSON result.
///
/// The caller must independently authenticate the network/height/block-hash tuple.
/// Returns an error and writes no list on any incomplete/invalid history or root
/// mismatch. A mismatch still prints both roots with `matches: false`; other
/// failures print no result.
pub(crate) async fn run(args: Args) -> Result<()> {
    nf_ingest::config::validate_address_list_height(args.height, args.zcash_network)?;
    let trusted_hash = block::Hash::from_hex(&args.trusted_block_hash)
        .context("trusted block hash must be 32 bytes of RPC display-order hex")?;
    let expected_root = args
        .expected_root
        .as_deref()
        .map(parse_root)
        .transpose()
        .context("invalid expected root")?;
    // Reading the chain can take an hour, so refuse a folder that is not there first.
    ensure!(
        std::path::absolute(&args.out)?
            .parent()
            .is_some_and(|folder| folder.is_dir()),
        "no folder to write {} in",
        args.out.display()
    );
    let rpc = RawBlockRpc::new(
        &args.block_rpc_url,
        args.block_rpc_cookie_file.as_deref(),
        args.http_timeout_secs,
    )?;
    let activation = nf_ingest::config::nu8_activation_height(args.zcash_network);
    let block_count = args.height - activation + 1;
    let mut expected_hash = trusted_hash;
    let mut coins = Coins::default();

    for height in (activation..=args.height).rev() {
        let raw = rpc
            .fetch(expected_hash)
            .await
            .with_context(|| format!("fetch block at height {height}"))?;
        let block = authenticate_block(&raw, expected_hash, height)?;
        expected_hash = block.header.previous_block_hash;
        coins
            .add_block(&block)
            .with_context(|| format!("read Bonsai coins at height {height}"))?;
        if height == activation || (args.height - height).is_multiple_of(1_000) {
            eprintln!(
                "Read {}/{} blocks; {} Bonsai coins",
                args.height - height + 1,
                block_count,
                coins.made
            );
        }
    }

    let (made, spent) = (coins.made, coins.spent);
    let balances = coins.into_balances()?;
    let list = AddressList::new(&balances)?;
    let matches = expected_root.map(|expected| expected == list.root);
    if matches != Some(false) {
        std::fs::write(&args.out, &list.text)
            .with_context(|| format!("write {}", args.out.display()))?;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "zcash_network": args.zcash_network,
            "height": args.height,
            "trusted_block_hash": trusted_hash.to_string(),
            "address_list_root": hex::encode(list.root.to_repr()),
            "address_list_size": list.size,
            "expected_root": expected_root.map(|root| hex::encode(root.to_repr())),
            "matches": matches,
            "zatoshis_per_ballot": BALLOT_ZATOSHIS,
            "total_ballots": list.total_ballots,
            "addresses_with_zec": balances.len(),
            "total_zatoshis": balances.values().sum::<u64>(),
            "bonsai_coins_made": made,
            "bonsai_coins_spent": spent,
            "verified_blocks": block_count,
        }))?
    );
    ensure!(
        matches != Some(false),
        "expected root does not match the authenticated Bonsai balances"
    );
    Ok(())
}
