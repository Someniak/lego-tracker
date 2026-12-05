/** Password hashing + session tokens.
 *
 * Passwords are Argon2id. Session cookies carry a random 256-bit token; the
 * database stores only its SHA-256, so a leaked database read cannot be replayed
 * as a live session.
 */
use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::{ApiResult, ServiceError};

/// Argon2id hash of `password`. The salt is generated per call and embedded in
/// the returned string, so two hashes of the same password never match.
pub fn hash_password(password: &str) -> ApiResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|err| {
            tracing::error!(error = %err, "password hashing failed");
            ServiceError::Internal("Could not secure the password.".into())
        })
}

/// Constant-time verification of `password` against a stored hash. A malformed
/// hash reads as "wrong password" rather than as a server error: the row is
/// useless either way, and a 500 here would tell an attacker the hash shape.
pub fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(err) => {
            tracing::warn!(error = %err, "stored password hash is unreadable");
            false
        }
    }
}

/// A fresh session token (the value that goes in the cookie) plus the hash that
/// is actually persisted.
pub fn new_session_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = hex::encode(bytes);
    let hash = hash_session_token(&token);
    (token, hash)
}

pub fn hash_session_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let hash = hash_password("correct horse battery staple").unwrap();
        assert!(verify_password("correct horse battery staple", &hash));
        assert!(!verify_password("wrong password", &hash));
    }

    #[test]
    fn same_password_hashes_differently() {
        let a = hash_password("duplicate").unwrap();
        let b = hash_password("duplicate").unwrap();
        assert_ne!(a, b, "each hash must carry its own salt");
    }

    #[test]
    fn malformed_hash_reads_as_mismatch() {
        assert!(!verify_password("anything", "not-a-phc-string"));
    }

    #[test]
    fn session_tokens_are_unique_and_hashed() {
        let (t1, h1) = new_session_token();
        let (t2, h2) = new_session_token();
        assert_ne!(t1, t2);
        assert_ne!(h1, h2);
        assert_ne!(t1, h1, "the stored value must not be the cookie value");
        assert_eq!(h1, hash_session_token(&t1));
    }
}
