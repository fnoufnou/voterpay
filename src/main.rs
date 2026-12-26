//! `voterpay`: the command line. See the library's docs for what a run does.
//!
//! ```text
//! voterpay --config voterpay.json address   # the payout address, for SHARE_DECLARE
//! voterpay --config voterpay.json plan      # what is owed now; signs and sends nothing
//! voterpay --config voterpay.json run       # pay what is owed, then check
//! voterpay --config voterpay.json check     # health and findings only
//! voterpay --config voterpay.json resign    # sign a refused batch again, with the same nonces
//! voterpay --config voterpay.json abandon   # close a batch of which a part can never be included
//! voterpay --config voterpay.json acknowledge   # silence final shortfalls you know of
//! voterpay --config voterpay.json import --mnemonic-file F --expect ADDRESS
//!                                                 # seal an account's phrase into key_file
//! ```
//!
//! Every command prints a JSON report on standard output. The exit code is 0 when nothing needs
//! the operator, 1 for a warning and 2 for a critical finding or an error (a systemd unit's
//! `OnFailure=` can raise the alert).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use voterpay::api::{Api, Http};
use voterpay::chain::{Chain, PayoutKey};
use voterpay::config::Config;
use voterpay::journal::Journal;
use voterpay::run::{Context, Level, Report, root};
use voterpay::{Result, err};
use serde_json::json;

#[derive(Debug, Parser)]
#[command(name = "voterpay", about = "Pays a validator's declared reward share to its voters")]
struct Cli {
    /// The configuration file.
    #[arg(long, default_value = "/etc/voterpay/voterpay.json")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the payout key's address.
    Address,
    /// Show what is owed now; sign and send nothing.
    Plan,
    /// Pay what is owed, then check.
    Run,
    /// Check health and findings; pay nothing.
    Check,
    /// Sign the refused transfers of the batch in flight again, with the same nonces and payments.
    Resign,
    /// Close the batch in flight once the rest of it can never be included.
    Abandon,
    /// Accept the final shortfalls of closed intervals, so that they no longer raise the alarm.
    Acknowledge,
    /// Seal the account key of a 24-word phrase into the configured key_file (a new file), under
    /// the configured passphrase.
    Import {
        /// The file with the phrase, mode 0600. Delete it once the key file is written.
        #[arg(long)]
        mnemonic_file: PathBuf,
        /// The account's address: the key is written only for the index that makes it.
        #[arg(long)]
        expect: String,
        /// The highest account index of the phrase to try.
        #[arg(long, default_value_t = 20)]
        max_index: u32,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut report = Report::default();
    if let Err(error) = execute(&cli, &mut report) {
        report.add(Level::Critical, error.0);
    }
    println!("{}", serde_json::to_string_pretty(&report.to_json()).unwrap_or_default());
    if let Ok(config) = Config::load(&cli.config)
        && matches!(cli.command, Command::Run | Command::Check)
        && let Ok(journal) = Journal::open(&config.state_dir)
    {
        let _ = journal.save_report(&report.to_json());
    }
    ExitCode::from(report.level() as u8)
}

fn execute(cli: &Cli, report: &mut Report) -> Result<()> {
    let config = Config::load(&cli.config)?;
    let chain = Chain::load(&config.crypto_dir)?;
    if let Command::Import { mnemonic_file, expect, max_index } = &cli.command {
        let expect = chain.address(expect)?;
        let (index, key) = PayoutKey::import(mnemonic_file, &expect, *max_index, &config.key_file, &config.passphrase_file)?;
        report.fact("address", json!(key.address.to_text(chain.hrp())));
        report.fact("account_index", json!(index));
        report.fact("key_file", json!(config.key_file.display().to_string()));
        return Ok(());
    }
    if let Command::Address = cli.command {
        let key = PayoutKey::open(&config.key_file, &config.passphrase_file)?;
        report.fact("address", json!(key.address.to_text(chain.hrp())));
        return Ok(());
    }
    let timeout = Duration::from_secs(30);
    let relay_http = Http { address: config.relay, timeout };
    let indexer_http = Http { address: config.indexer, timeout };
    let ctx = Context {
        config: &config,
        chain: &chain,
        relay: Api::new(&relay_http, &chain.name),
        indexer: Api::new(&indexer_http, &chain.name),
    };
    let open_key = || PayoutKey::open(&config.key_file, &config.passphrase_file);
    match cli.command {
        Command::Address | Command::Import { .. } => Ok(()),
        Command::Plan => {
            // Without a key file (a trial before the setup) the plan takes the declared address.
            let our = if config.key_file.exists() {
                open_key()?.address.to_text(chain.hrp())
            } else {
                match ctx.indexer.terms(&config.validator)?.pop() {
                    Some(terms) => terms.payout_address,
                    None => return err("there is no key file and no declared payout address"),
                }
            };
            let at = ctx.health(report)?;
            let owed = ctx.owed(&our, &at, report)?;
            report.fact("payout_address", json!(our));
            report.fact("owed_total", json!(root(owed.total())));
            report.fact(
                "payments",
                json!(owed.payments.iter().map(|(a, v)| json!([a, v.to_string()])).collect::<Vec<_>>()),
            );
            ctx.verify(&owed, &BTreeMap::new(), report)?;
            ctx.check(&our, &at, Some(&owed), report)
        }
        Command::Check => {
            let our = open_key()?.address.to_text(chain.hrp());
            let at = ctx.health(report)?;
            ctx.check(&our, &at, None, report)
        }
        Command::Run => {
            let journal = Journal::open(&config.state_dir)?;
            ctx.run(&journal, &open_key()?, report)
        }
        Command::Resign => {
            let journal = Journal::open(&config.state_dir)?;
            ctx.health(report)?;
            ctx.resign(&journal, &open_key()?, report)
        }
        Command::Abandon => {
            let journal = Journal::open(&config.state_dir)?;
            ctx.health(report)?;
            ctx.abandon(&journal, &open_key()?.address.to_text(chain.hrp()), report)
        }
        Command::Acknowledge => {
            let journal = Journal::open(&config.state_dir)?;
            let at = ctx.health(report)?;
            ctx.acknowledge(&journal, &at, report)
        }
    }
}
