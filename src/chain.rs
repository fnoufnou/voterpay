//! The chain the tool pays on, and the transfers it signs.
//!
//! The chain's identity and rules come from the release's own `network.json` and
//! `milestones.json` (the files the relay loads), so the signatures are bound to the right chain
//! and the fee floor is the one the relay applies. The transfers are built with the builders of
//! `heartwood-crypto`, which write the body and read it again under the milestone's rules, and
//! signed with the payout key of an encrypted key file (`docs/keystore-format.md`).

use std::fs;
use std::path::Path;

use heartwood_crypto::Params;
use heartwood_crypto::assets::TimeLockBounds;
use heartwood_crypto::transactions::builders::Builder;
use heartwood_crypto::transactions::types::Operation;
use heartwood_crypto::transactions::{MemberKey, Transaction, TxRules, UnsignedTransaction, VoteLimits, public_key_of};
use heartwood_crypto::utils::fee_floor::minimum_fee_of;
use heartwood_crypto::{Hrp, Milestones};
use heartwood_keystore::Passphrase;
use heartwood_primitives::hex;
use heartwood_primitives::{Address, Amount, AnySecretKey, ChainIdentity, SigningContext, SigningScope};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{Error, Result, err, fail};

/// The chain: its name, what signatures are bound to, and its milestones.
pub struct Chain {
    /// The network's name (`network.json`), which every request names.
    pub name: String,
    /// The chain id, the genesis hash and the address prefix.
    pub scope: SigningScope,
    /// The milestones.
    pub milestones: Milestones,
}

impl Chain {
    /// The chain of the `network.json` and `milestones.json` in `dir` (the release's `crypto`
    /// directory of the relay's configuration).
    pub fn load(dir: &Path) -> Result<Chain> {
        let read = |name: &str| {
            let path = dir.join(name);
            fs::read_to_string(&path).map_err(fail(&format!("reading {}", path.display())))
        };
        Chain::parse(&read("network.json")?, &read("milestones.json")?)
    }

    /// The chain of the two files' texts.
    pub fn parse(network: &str, milestones: &str) -> Result<Chain> {
        let network: Value = serde_json::from_str(network).map_err(fail("network.json"))?;
        let field = |key: &str| {
            network.get(key).and_then(Value::as_str).ok_or_else(|| Error(format!("network.json has no {key}")))
        };
        let hrp = Hrp::from_text(field("hrp")?)
            .ok_or_else(|| Error("network.json: the hrp is not ice or tice".to_owned()))?;
        let chain_id = network
            .get("chainId")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error("network.json has no chainId".to_owned()))?;
        let genesis_hash =
            hex::decode_array::<32>(field("genesisHash")?).map_err(fail("network.json: the genesis hash"))?;
        let milestones = Milestones::load_seedbed(milestones, hrp, chain_id).map_err(fail("milestones.json"))?;
        Ok(Chain {
            name: field("name")?.to_owned(),
            scope: SigningScope {
                chain: ChainIdentity { chain_id, genesis_hash, hrp },
                context: SigningContext::Chain,
            },
            milestones,
        })
    }

    /// The address prefix.
    pub fn hrp(&self) -> Hrp {
        self.scope.chain.hrp
    }

    /// The chain id.
    pub fn chain_id(&self) -> u64 {
        self.scope.chain.chain_id
    }

    /// The genesis hash, as the API writes it.
    pub fn genesis_hash(&self) -> String {
        hex::encode(&self.scope.chain.genesis_hash)
    }

    /// The parameters of the block at `height`.
    pub fn params(&self, height: u32) -> &Params {
        self.milestones.at(height)
    }

    /// The address `text`, which must have this chain's prefix.
    pub fn address(&self, text: &str) -> Result<Address> {
        Address::parse(text, self.hrp()).map_err(fail(&format!("the address {text:?}")))
    }
}

/// The rules the decoder reads a transaction by at `params` (the same reading as the transaction
/// generator's: a value the milestone does not set keeps the decoder's default).
pub fn tx_rules(params: &Params) -> TxRules {
    let defaults = TxRules::default();
    TxRules {
        listed_formats: params.transaction_formats.clone().unwrap_or(defaults.listed_formats),
        max_transaction_bytes: params
            .max_transaction_bytes
            .and_then(|bytes| usize::try_from(bytes).ok())
            .unwrap_or(defaults.max_transaction_bytes),
        max_witness_entries: params.multisig_max_keys.unwrap_or(defaults.max_witness_entries),
        in_genesis: false,
        evidence_active: params.rules_from == Some(true),
        seedbed: params.seedbed_features(),
        time_locks: TimeLockBounds::in_force(params),
        votes: params.vote.map_or(defaults.votes, |vote| VoteLimits {
            min_entries: usize::from(vote.min_entries),
            max_entries: usize::from(vote.max_entries),
            max_basis_points: vote.max_basis_points_per_validator,
            max_content_bytes: usize::from(vote.max_content_bytes),
        }),
    }
}

/// The payout key: the secret, its account's address on this chain.
pub struct PayoutKey {
    secret: AnySecretKey,
    /// The address of the payout account.
    pub address: Address,
}

impl PayoutKey {
    /// Open the encrypted key file `key_file` with the passphrase in `passphrase_file` (the
    /// passphrase is the file's bytes, without a final line break). Both files must be private
    /// to their user, as the relay requires of its own.
    pub fn open(key_file: &Path, passphrase_file: &Path) -> Result<PayoutKey> {
        let store =
            heartwood_keystore::file::read(key_file).map_err(fail(&format!("the key file {}", key_file.display())))?;
        let raw = heartwood_keystore::file::read_private(passphrase_file, 4096)
            .map_err(fail(&format!("the passphrase file {}", passphrase_file.display())))?;
        let mut bytes: Zeroizing<Vec<u8>> = Zeroizing::new(raw.to_vec());
        while matches!(bytes.last(), Some(b'\n' | b'\r')) {
            bytes.pop();
        }
        let unlocked =
            store.open(&Passphrase::new(bytes.to_vec())).map_err(fail(&format!("opening {}", key_file.display())))?;
        let secret = unlocked.secret_key().map_err(fail("the payout key"))?;
        let address = Address::from_public_key(&public_key_of(&secret));
        Ok(PayoutKey { secret, address })
    }

    /// Seal the account key of a 24-word phrase into the new key file `key_file` under the
    /// passphrase in `passphrase_file` (Argon2id at the keystore's default cost), for an operator
    /// who pays from the validator account itself. With `expect`, the account is the first index
    /// from 0 to `max_index` with that address, and a phrase that makes no such account writes
    /// nothing. Without it, the account is index 0, the first account of a wallet.
    /// The file is read back and opened before this returns; an existing file is never replaced.
    pub fn import(
        phrase_file: &Path,
        expect: Option<&Address>,
        max_index: u32,
        key_file: &Path,
        passphrase_file: &Path,
    ) -> Result<(u32, PayoutKey)> {
        let raw = heartwood_keystore::file::read_private(phrase_file, 4096).map_err(fail(&format!(
            "the phrase file {} (it must be private to its user, mode 0600)",
            phrase_file.display()
        )))?;
        let text = Zeroizing::new(
            String::from_utf8(raw.to_vec()).map_err(|_| Error("the phrase file is not text".to_owned()))?,
        );
        let phrase = Zeroizing::new(text.split_whitespace().collect::<Vec<_>>().join(" "));
        crate::mnemonic::check(&phrase)?;
        let index = match expect {
            None => 0,
            Some(expect) => (0..=max_index).find(|index| &crate::mnemonic::account(&phrase, *index).1 == expect).ok_or_else(|| {
                Error(format!("no account of the phrase from index 0 to {max_index} has the expected address; nothing was written"))
            })?,
        };
        let address = crate::mnemonic::account(&phrase, index).1;
        let seed = crate::mnemonic::seed_at(&phrase, &[44, 1, 0, 0, index]);
        let pass = heartwood_keystore::file::read_private(passphrase_file, 4096)
            .map_err(fail(&format!("the passphrase file {}", passphrase_file.display())))?;
        let mut bytes: Zeroizing<Vec<u8>> = Zeroizing::new(pass.to_vec());
        while matches!(bytes.last(), Some(b'\n' | b'\r')) {
            bytes.pop();
        }
        let store = heartwood_keystore::Keystore::seal(
            heartwood_keystore::KeyKind::MlDsa65,
            &seed,
            &Passphrase::new(bytes.to_vec()),
            heartwood_keystore::KdfParams::DEFAULT,
        )
        .map_err(fail("sealing the key"))?;
        heartwood_keystore::file::write_new(key_file, &store)
            .map_err(fail(&format!("writing {}", key_file.display())))?;
        let key = PayoutKey::open(key_file, passphrase_file)?;
        if key.address != address {
            return err("the written key file opens to another address");
        }
        Ok((index, key))
    }

    /// A key from a seed: for tests and devnets only.
    pub fn from_secret(secret: AnySecretKey) -> PayoutKey {
        let address = Address::from_public_key(&public_key_of(&secret));
        PayoutKey { secret, address }
    }
}

/// What one signed transfer is: its bytes, id, nonce, fee and outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// `U ‖ W`.
    pub bytes: Vec<u8>,
    /// The transaction id (hex).
    pub id: String,
    /// The nonce.
    pub nonce: u64,
    /// The fee paid.
    pub fee: u128,
}

/// A `TRANSFER` of ROOT from the payout account with `nonce`, paying `outputs`, priced at
/// `fee_percent` percent of the floor (at least the floor) for the block at `height`, signed with
/// `key`.
pub fn signed_transfer(
    chain: &Chain,
    height: u32,
    key: &PayoutKey,
    nonce: u64,
    outputs: &[(Address, u128)],
    memo: &str,
    fee_percent: u32,
) -> Result<Signed> {
    let lines: Vec<(Address, Amount)> = outputs.iter().map(|(a, v)| (*a, Amount::new(*v))).collect();
    signed_with(chain, height, &key.secret, key.address, nonce, memo, fee_percent, &|builder| {
        builder.transfer(&lines).map_err(|e| Error(format!("the transfer is refused: {e}")))
    })
}

/// The body a builder makes, for [`signed_with`].
pub type BodyFn<'f> = dyn Fn(&Builder<'_>) -> Result<UnsignedTransaction<Operation>> + 'f;

/// Any operation of the one-key account `sender` (whose key is `secret`) with `nonce`, priced
/// at `fee_percent` percent of the floor for the block at `height`.
#[allow(clippy::too_many_arguments)]
pub fn signed_with(
    chain: &Chain,
    height: u32,
    secret: &AnySecretKey,
    sender: Address,
    nonce: u64,
    memo: &str,
    fee_percent: u32,
    body: &BodyFn<'_>,
) -> Result<Signed> {
    let params = chain.params(height);
    let rules = tx_rules(params);
    let keys = [MemberKey { member: 0, secret }];
    let build = |fee: u128| -> Result<Transaction<Operation>> {
        let builder = Builder::new(sender, nonce, Amount::new(fee), &chain.scope, &rules)
            .with_memo(memo)
            .map_err(fail("the memo"))?;
        let unsigned = body(&builder)?;
        builder.sign(&unsigned, &keys).map_err(|e| Error(format!("signing: {e}")))
    };
    // The fee is a fixed-width field: a transaction built with a fee of 0 has the length of the
    // real one, so its floor is the real one's.
    let unpriced = build(0)?;
    let floor =
        minimum_fee_of(&unpriced.unsigned().operation, unpriced.len(), unpriced.signature_count(), height, params)
            .map_err(fail("the fee floor"))?;
    let fee = floor
        .checked_mul(u128::from(fee_percent.max(100)))
        .map(|v| v.div_ceil(100))
        .ok_or_else(|| Error("the fee overflows".to_owned()))?;
    let signed = build(fee)?;
    if signed.len() > rules.max_transaction_bytes {
        return err(format!(
            "the transaction is {} bytes, above the {} a transaction may have",
            signed.len(),
            rules.max_transaction_bytes
        ));
    }
    Ok(Signed { bytes: signed.bytes().to_vec(), id: signed.id().to_hex(), nonce, fee })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const W0: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

    fn private(dir: &Path, name: &str, text: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        path
    }

    #[test]
    fn import_finds_the_index_and_seals_the_key() {
        let dir = std::env::temp_dir().join(format!("payout-import-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let phrase = private(&dir, "phrase", &format!("\n{W0}\n\n\n"));
        let pass = private(&dir, "pass", "a long enough test passphrase for the keystore\n");
        let key = dir.join("key");
        let (_, wanted) = crate::mnemonic::account(W0, 2);
        let (index, opened) = PayoutKey::import(&phrase, Some(&wanted), 5, &key, &pass).unwrap();
        assert_eq!(index, 2);
        assert_eq!(opened.address, wanted);
        // An existing key file is never replaced, and a phrase without the address writes nothing.
        assert!(PayoutKey::import(&phrase, Some(&wanted), 5, &key, &pass).is_err());
        let other = dir.join("other");
        let (_, far) = crate::mnemonic::account(W0, 9);
        assert!(PayoutKey::import(&phrase, Some(&far), 5, &other, &pass).is_err());
        assert!(!other.exists());
        // Without an address, it is the first account.
        let (index, first) = PayoutKey::import(&phrase, None, 5, &other, &pass).unwrap();
        assert_eq!((index, first.address), (0, crate::mnemonic::account(W0, 0).1));
        fs::remove_dir_all(&dir).unwrap();
    }
}
