//! BIP-39 phrases and the wallet derivation of the Heartwood SDK (`docs/spec/genesis.md`,
//! `tools/idref/idref/derive.py`):
//!
//! ```text
//! seed64   = PBKDF2-HMAC-SHA512(NFKD(phrase), "mnemonic", 2048, 64)
//! (k, c)   = HMAC-SHA512(key = "ML-DSA-65 seed", data = seed64)
//! child i  = HMAC-SHA512(key = c, data = 0x00 ‖ k ‖ u32be(2^31 + i))      hardened only
//! seed     = k of the last pair
//! ```
//!
//! For `import`, which seals the account of a wallet phrase into a key file. Phrases are the English list in ASCII, so NFKD is the identity;
//! a phrase with any other character is refused.

use heartwood_primitives::mldsa::MlDsaSeed;
use heartwood_primitives::{Address, AnySecretKey};
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroizing;

use crate::{Error, Result, err};

const WORDS: &str = include_str!("bip39-english.txt");
const HARDENED: u32 = 1 << 31;

fn words() -> Vec<&'static str> {
    WORDS.lines().collect()
}

fn hmac_sha512(key: &[u8], data: &[u8]) -> [u8; 64] {
    const BLOCK: usize = 128;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        k[..64].copy_from_slice(&Sha512::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha512::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha512::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner);
    let mut out = [0u8; 64];
    out.copy_from_slice(&outer.finalize());
    out
}

fn pbkdf2_sha512(password: &[u8], salt: &[u8], rounds: u32) -> Zeroizing<[u8; 64]> {
    let mut first = salt.to_vec();
    first.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha512(password, &first);
    let mut out = Zeroizing::new(u);
    for _ in 1..rounds {
        u = hmac_sha512(password, &u);
        for (o, x) in out.iter_mut().zip(u.iter()) {
            *o ^= x;
        }
    }
    out
}

/// A new 24-word phrase from 32 bytes of the operating system's randomness.
pub fn generate() -> Result<Zeroizing<String>> {
    let mut entropy = Zeroizing::new([0u8; 32]);
    getrandom::fill(entropy.as_mut_slice()).map_err(|_| Error("no randomness".to_owned()))?;
    Ok(phrase_of(&entropy))
}

/// The 24-word phrase of 32 bytes of entropy (the checksum is the first byte of its SHA-256).
pub fn phrase_of(entropy: &[u8; 32]) -> Zeroizing<String> {
    let list = words();
    let mut bits = Zeroizing::new(entropy.to_vec());
    bits.push(Sha256::digest(entropy)[0]);
    let mut out = Vec::with_capacity(24);
    for i in 0..24 {
        let mut index = 0usize;
        for b in 0..11 {
            let bit = i * 11 + b;
            index = (index << 1) | usize::from((bits[bit / 8] >> (7 - bit % 8)) & 1);
        }
        out.push(list[index]);
    }
    Zeroizing::new(out.join(" "))
}

/// Check a phrase: 24 (or 18, 21) words of the English list with a correct checksum.
pub fn check(phrase: &str) -> Result<()> {
    if !phrase.is_ascii() {
        return err("the phrase has a character outside the English word list");
    }
    let list = words();
    let given: Vec<&str> = phrase.split_whitespace().collect();
    if ![18, 21, 24].contains(&given.len()) {
        return err(format!("the phrase has {} words; 18, 21 or 24 are accepted", given.len()));
    }
    let mut bits: Vec<bool> = Vec::new();
    for word in &given {
        let index = list
            .iter()
            .position(|w| w == word)
            .ok_or_else(|| Error(format!("{word:?} is not a word of the English list")))?;
        for b in (0..11).rev() {
            bits.push((index >> b) & 1 == 1);
        }
    }
    let checksum_bits = given.len() * 11 / 33;
    let entropy_bits = bits.len() - checksum_bits;
    let entropy: Vec<u8> =
        bits[..entropy_bits].chunks(8).map(|c| c.iter().fold(0u8, |acc, b| (acc << 1) | u8::from(*b))).collect();
    let hash = Sha256::digest(&entropy);
    for (i, bit) in bits[entropy_bits..].iter().enumerate() {
        if ((hash[i / 8] >> (7 - i % 8)) & 1 == 1) != *bit {
            return err("the phrase's checksum is wrong (a word is mistyped)");
        }
    }
    Ok(())
}

/// The 32-byte ML-DSA-65 seed at the hardened `path` (such as `[44, 1, 0, 0, 0]`) of `phrase`.
pub fn seed_at(phrase: &str, path: &[u32]) -> Zeroizing<[u8; 32]> {
    let normal = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    let seed64 = pbkdf2_sha512(normal.as_bytes(), b"mnemonic", 2048);
    let mut i = Zeroizing::new(hmac_sha512(b"ML-DSA-65 seed", seed64.as_slice()));
    for step in path {
        let mut data = Vec::with_capacity(37);
        data.push(0);
        data.extend_from_slice(&i[..32]);
        data.extend_from_slice(&(HARDENED | step).to_be_bytes());
        *i = hmac_sha512(&i[32..], &data);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&i[..32]);
    out
}

/// The account key at `m/44'/1'/0'/0'/index'` of `phrase`, and its address.
pub fn account(phrase: &str, index: u32) -> (AnySecretKey, Address) {
    let seed = seed_at(phrase, &[44, 1, 0, 0, index]);
    let secret = AnySecretKey::MlDsa65(MlDsaSeed::from_bytes(seed));
    let address = Address::from_public_key(&heartwood_crypto::transactions::public_key_of(&secret));
    (secret, address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use heartwood_primitives::hex;

    /// The vectors W0 to W2 of `tools/idref/idref/derive.py`.
    const W0: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

    #[test]
    fn the_sdk_vectors_are_met() {
        check(W0).unwrap();
        let seed64 = pbkdf2_sha512(W0.as_bytes(), b"mnemonic", 2048);
        assert_eq!(
            hex::encode(seed64.as_slice()),
            "408b285c123836004f4b8842c89324c1f01382450c0d439af345ba7fc49acf705489c6fc77dbd4e3dc1dd8cc6bc9f043db8ada1e243c4a0eafb290d399480840"
        );
        assert_eq!(
            hex::encode(seed_at(W0, &[44, 1, 0, 0, 0]).as_slice()),
            "56e7e31d79d82ab9109f066c554eebe031b02ff11ed3f5cef42622c2ccd08e29"
        );
        assert_eq!(
            hex::encode(seed_at(W0, &[44, 1, 0, 0, 1]).as_slice()),
            "4512f6bbb5433afe3a56628ac749effed73bc097fdd8058f1b648054e4a386bb"
        );
    }

    #[test]
    fn a_mistyped_phrase_is_refused() {
        check(W0).unwrap();
        assert_eq!(&*phrase_of(&[0u8; 32]), W0);
        let new = generate().unwrap();
        check(&new).unwrap();
        assert_ne!(*new, *generate().unwrap());
        let wrong = W0.replace(" art", " abandon");
        assert!(check(&wrong).unwrap_err().0.contains("checksum"));
    }
}
