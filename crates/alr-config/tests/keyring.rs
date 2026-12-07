//! Usa o cofre real do sistema: rode com `cargo test -p alr-config -- --ignored`.
//! Pula se a chave já estiver salva, para não apagar uma chave do usuário.

use alr_config::{KeyringStore, SecretKey, SecretStore};

#[test]
#[ignore = "usa o cofre de senhas real do sistema"]
fn keyring_roundtrip() {
    let store = KeyringStore;
    let key = SecretKey::CoreApiKey;
    if store.has(key).expect("cofre disponível") {
        eprintln!("chave já salva; teste pulado");
        return;
    }
    store.set(key, "  teste-alr-123  ").expect("salva");
    assert_eq!(
        store.get(key).expect("lê").as_deref(),
        Some("teste-alr-123")
    );
    store.delete(key).expect("apaga");
    assert!(!store.has(key).expect("lê de novo"));
}
