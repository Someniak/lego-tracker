//! Password hashing and session-token tests.
use lego_tracker::auth::*;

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
