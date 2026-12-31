//! `voterpay`: the command line. See the library's docs for what a run does.
//!
//! ```text
//! voterpay --config voterpay.json address   # the payout address, for SHARE_DECLARE
//! voterpay --config voterpay.json plan      # what is owed now; signs and sends nothing
//! voterpay --config voterpay.json run       # pay what is owed, then check
//! voterpay --config voterpay.json check     # health and findings only
//! voterpay --config voterpay.json payouts   # the last payouts
//! voterpay --config voterpay.json voter A   # what the voter with address A was owed and paid
//! voterpay --config voterpay.json resign    # sign a refused batch again, with the same nonces
//! voterpay --config voterpay.json abandon   # close a batch of which a part can never be included
//! voterpay --config voterpay.json acknowledge   # silence final shortfalls you know of
//! voterpay --config voterpay.json new-wallet --mnemonic-out F
//!                                                 # make a payout wallet; F gets its 24 words
//! voterpay --config voterpay.json import --mnemonic-file F [--expect ADDRESS]
//!                                                 # seal an account's phrase into key_file
//! ```
//!
//! Every command prints a report: text on a terminal, JSON elsewhere (or choose with
//! `--text` and `--json`). The exit code is 0 when nothing needs
//! the operator, 1 for a warning and 2 for a critical finding or an error.

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use serde_json::json;
use voterpay::api::{Api, Http};
use voterpay::chain::{Chain, PayoutKey};
use voterpay::config::Config;
use voterpay::journal::Journal;
use voterpay::run::{Context, Level, Report, root};
use voterpay::{Result, err, fail};

#[derive(Debug, Parser)]
#[command(name = "voterpay", version, about = "Pays a validator's declared reward share to its voters")]
struct Cli {
    /// The configuration file.
    #[arg(long, default_value = "/etc/voterpay/voterpay.json")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
    /// Print the full report as JSON, also on a terminal.
    #[arg(long, global = true)]
    json: bool,
    /// Print text, also when the output is not a terminal.
    #[arg(long, global = true, conflicts_with = "json")]
    text: bool,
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
    /// Show the last payouts, newest first; needs no network.
    Payouts {
        /// How many.
        #[arg(default_value_t = 10)]
        count: usize,
    },
    /// Show what one voter was owed and paid in the last periods.
    Voter {
        /// The voter's address.
        address: String,
    },
    /// Accept the final shortfalls of closed intervals, so that they no longer raise the alarm.
    Acknowledge,
    /// Make a new payout wallet: a new key_file, and its 24 words in a new private file. Write the
    /// words down and delete that file.
    NewWallet {
        /// The new file for the 24 words (mode 0600).
        #[arg(long)]
        mnemonic_out: PathBuf,
    },
    /// Seal the account key of a 24-word phrase into the configured key_file (a new file), under
    /// the configured passphrase.
    Import {
        /// The file with the phrase, mode 0600. Delete it once the key file is written.
        #[arg(long)]
        mnemonic_file: PathBuf,
        /// The account's address: the key is written only for the index that makes it. Without
        /// it, the first account of the phrase is taken.
        #[arg(long)]
        expect: Option<String>,
        /// Write the key to refill_key_file instead: the validator wallet that refills the payout
        /// wallet.
        #[arg(long, requires = "expect")]
        refill: bool,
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
    if cli.text || (std::io::stdout().is_terminal() && !cli.json) {
        print!("{}", report.to_text());
    } else {
        println!("{}", serde_json::to_string_pretty(&report.to_json()).unwrap_or_default());
    }
    if let Ok(config) = Config::load(&cli.config)
        && matches!(cli.command, Command::Run | Command::Check)
        && let Ok(journal) = Journal::open(&config.state_dir)
    {
        let _ = journal.save_report(&report.to_json());
    }
    ExitCode::from(report.level() as u8)
}

/// A new phrase in the new file `path`, readable by its owner only.
fn write_new_phrase(path: &Path) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let phrase = voterpay::mnemonic::generate()?;
    let what = format!("writing {}", path.display());
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(fail(&what))?;
    file.write_all(phrase.as_bytes()).and_then(|()| file.sync_all()).map_err(fail(&what))
}

fn execute(cli: &Cli, report: &mut Report) -> Result<()> {
    let config = Config::load(&cli.config)?;
    if let Command::Payouts { count } = &cli.command {
        let all = voterpay::journal::payouts(&config.state_dir)?;
        let lines: Vec<String> = all.iter().rev().take(*count).map(voterpay::run::payout_line).collect();
        if lines.is_empty() {
            report.add(Level::Ok, "no payout has been completed yet");
        }
        report.fact("payouts", json!(lines));
        return Ok(());
    }
    let chain = Chain::load(&config.crypto_dir)?;
    if let Command::NewWallet { mnemonic_out } = &cli.command {
        if config.key_file.exists() {
            return err(format!("{} exists already; it is never replaced", config.key_file.display()));
        }
        write_new_phrase(mnemonic_out)?;
        let (_, key) = PayoutKey::import(mnemonic_out, None, 0, &config.key_file, &config.passphrase_file)?;
        report.fact("address", json!(key.address.to_text(chain.hrp())));
        return Ok(());
    }
    if let Command::Import { mnemonic_file, expect, refill, max_index } = &cli.command {
        let expect = expect.as_deref().map(|text| chain.address(text)).transpose()?;
        let key_file = match (&config.refill_key_file, refill) {
            (_, false) => &config.key_file,
            (Some(path), true) => path,
            (None, true) => return err("the configuration has no refill_key_file"),
        };
        let passphrase_file = &config.passphrase_file;
        let (index, key) = PayoutKey::import(mnemonic_file, expect.as_ref(), *max_index, key_file, passphrase_file)?;
        report.fact("address", json!(key.address.to_text(chain.hrp())));
        report.fact("account_index", json!(index));
        report.fact("key_file", json!(key_file.display().to_string()));
        return Ok(());
    }
    if let Command::Address = cli.command {
        let key = PayoutKey::open(&config.key_file, &config.passphrase_file)?;
        report.fact("address", json!(key.address.to_text(chain.hrp())));
        return Ok(());
    }
    let timeout = Duration::from_secs(30);
    let relay_http = Http { address: config.relay, timeout };
    let indexer_http = config.indexer.transport(timeout);
    // The validator wallet's key is opened only for what looks at that wallet.
    let refill = match &config.refill_key_file {
        Some(path) if matches!(cli.command, Command::Plan | Command::Check | Command::Run) => {
            Some(PayoutKey::open(path, &config.passphrase_file)?)
        }
        _ => None,
    };
    let ctx = Context {
        config: &config,
        chain: &chain,
        relay: Api::new(&relay_http, &chain.name),
        indexer: Api::new(indexer_http.as_ref(), &chain.name),
        refill: refill.as_ref(),
    };
    let open_key = || PayoutKey::open(&config.key_file, &config.passphrase_file);
    match &cli.command {
        Command::Address | Command::Import { .. } | Command::NewWallet { .. } | Command::Payouts { .. } => Ok(()),
        Command::Voter { address } => ctx.voter(address, report),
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
            let owed = ctx.owed(&our, &at, None, report)?;
            report.fact("payout_address", json!(our));
            report.fact("owed_total", json!(root(owed.total())));
            report.fact(
                "payments",
                json!(owed.payments.iter().map(|(a, v)| json!([a, v.to_string()])).collect::<Vec<_>>()),
            );
            ctx.verify(&owed, &BTreeMap::new(), report)?;
            ctx.check(&our, &at, Some(&owed), report)?;
            if config.vault_address.is_some() && config.key_file.exists() && owed.payments.is_empty() {
                ctx.to_vault(None, &open_key()?, &our, &at, &owed, report)?;
            }
            Ok(())
        }
        Command::Check => {
            let our = open_key()?.address.to_text(chain.hrp());
            let at = ctx.health(report)?;
            ctx.check(&our, &at, None, report)?;
            ctx.outlook(report)
        }
        Command::Run => {
            let journal = Journal::open(&config.state_dir)?;
            ctx.run(&journal, &open_key()?, report)
        }
        Command::Resign => {
            let journal = Journal::open(&config.state_dir)?;
            ctx.health(report)?;
            ctx.resign(&journal, &open_key()?, report).map(|_| ())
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
