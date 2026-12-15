//! Uses the real system vault: run with `cargo test -p alr-config -- --ignored`. Skips if the key
//! is already saved, so as not to delete a user's key.

use alr_config::{KeyringStore, SecretKey, SecretStore};

#[test]
#[ignore = "uses the real system password vault"]
fn keyring_roundtrip() {
    let store = KeyringStore;
    let key = SecretKey::CoreApiKey;
    if store.has(key).expect("vault available") {
        eprintln!("key already saved; test skipped");
        return;
    }
    store.set(key, "  teste-alr-123  ").expect("salva");
    assert_eq!(
        store.get(key).expect("reads").as_deref(),
        Some("teste-alr-123")
    );
    store.delete(key).expect("deletes");
    assert!(!store.has(key).expect("reads again"));
}
