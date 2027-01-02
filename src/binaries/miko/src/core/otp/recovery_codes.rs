// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use rand::RngExt;
use std::collections::HashSet;
use subtle::ConstantTimeEq;

use ainari_common::functions::sha256_hash;
use ainari_common::secret::Secret;

/// Number of recovery-codes, which are created together
const NUMBER_OF_CODES: usize = 10;

/// Number of characters of a code, which gives 50 bits with the base32-alphabet
const CODE_LENGTH: usize = 10;

/// Lowercase base32-alphabet (RFC 4648), which avoids the similar looking `0`, `1` and `8`
const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// Creates new random recovery-codes.
///
/// # Returns
///
/// The codes in the form `xxxxx-xxxxx`, each together with its hash, which is stored instead of
/// the code.
pub fn generate() -> Vec<(Secret, String)> {
    let mut codes: HashSet<String> = HashSet::new();
    while codes.len() < NUMBER_OF_CODES {
        let mut bytes = [0u8; CODE_LENGTH];
        rand::rng().fill(&mut bytes);
        // 256 is a multiple of 32, so every character has the same probability
        let code: String = bytes
            .iter()
            .map(|byte| ALPHABET[(byte % 32) as usize] as char)
            .collect();
        codes.insert(code);
    }
    codes
        .into_iter()
        .map(|code| {
            let hash = hash(&code);
            let formatted = format!("{}-{}", &code[..CODE_LENGTH / 2], &code[CODE_LENGTH / 2..]);
            (Secret::from(formatted), hash)
        })
        .collect()
}

/// Removes the variations of the input of a code: dashes, whitespace and uppercase.
///
/// # Arguments
///
/// * `code` - The code like the user typed it
///
/// # Returns
///
/// The normalized code.
pub fn normalize(code: &str) -> String {
    code.chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Hashes a code. The codes are random with 50 bits, so a fast hash is enough.
///
/// # Arguments
///
/// * `code` - The code, which is normalized before
///
/// # Returns
///
/// The sha256-hash of the normalized code.
pub fn hash(code: &str) -> String {
    sha256_hash(&normalize(code))
}

/// Checks a code against a stored hash in constant time.
///
/// # Arguments
///
/// * `code` - The code like the user typed it
/// * `stored_hash` - The stored hash of a code
///
/// # Returns
///
/// True, if the code belongs to the hash.
pub fn verify(code: &str, stored_hash: &str) -> bool {
    hash(code).as_bytes().ct_eq(stored_hash.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate() {
        let codes = generate();
        assert_eq!(codes.len(), NUMBER_OF_CODES);
        let unique: HashSet<&str> = codes.iter().map(|(code, _)| code.reveal()).collect();
        assert_eq!(unique.len(), NUMBER_OF_CODES);
        for (code, code_hash) in &codes {
            let code = code.reveal();
            assert_eq!(code.len(), CODE_LENGTH + 1);
            assert_eq!(&code[5..6], "-");
            assert!(normalize(code).bytes().all(|c| ALPHABET.contains(&c)));
            assert!(verify(code, code_hash));
        }
    }

    #[test]
    fn test_normalize_and_verify() {
        assert_eq!(normalize(" AbCdE-fgh2 3 "), "abcdefgh23");
        let stored_hash = hash("abcde-fgh23");
        assert!(verify("abcdefgh23", &stored_hash));
        assert!(verify("ABCDE FGH23", &stored_hash));
        assert!(verify(" abcde-fgh23\n", &stored_hash));
        assert!(!verify("abcde-fgh24", &stored_hash));
        assert!(!verify("", &stored_hash));
    }
}
