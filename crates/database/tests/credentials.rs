use labpilot_database::{
    credentials::{CredentialStore, StoreError},
    open,
};
use std::{
    fs,
    io::{Read, Seek},
    sync::Mutex,
};

#[tokio::test]
async fn credentials_survive_reopen_and_fail_closed() {
    // Capture SQLx events from worker threads as well as this test's diagnostics.
    let mut log = tempfile::tempfile().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(Mutex::new(log.try_clone().unwrap()))
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("store.db").display());
    let pool = open(&url).await.unwrap();
    let key = dir.path().join("master.key");
    for invalid in [None, Some(vec![1; 31]), Some(vec![1; 33])] {
        if let Some(bytes) = invalid {
            fs::write(&key, bytes).unwrap();
        }
        assert!(matches!(
            CredentialStore::open(pool.clone(), &key).await,
            Err(StoreError::Key)
        ));
    }
    let key_bytes = b"fictional-master-key-for-testing";
    let token = b"fictional-provider-token";
    fs::write(&key, key_bytes).unwrap();
    let store = CredentialStore::open(pool.clone(), &key).await.unwrap();
    store.insert(7, token).await.unwrap();
    assert!(store.insert(7, b"duplicate").await.is_err());
    let query = "SELECT nonce,ciphertext FROM provider_credentials WHERE id=7";
    let first: (Vec<u8>, Vec<u8>) = sqlx::query_as(query).fetch_one(&pool).await.unwrap();
    for field in [&first.0, &first.1] {
        assert!(!field.windows(token.len()).any(|w| w == token));
    }
    drop(store);
    pool.close().await;
    let pool = open(&url).await.unwrap();
    fs::write(&key, [2; 32]).unwrap();
    assert!(matches!(
        CredentialStore::open(pool.clone(), &key).await,
        Err(StoreError::Key)
    ));
    fs::write(&key, key_bytes).unwrap();
    let store = CredentialStore::open(pool.clone(), &key).await.unwrap();
    let secret = store.get(7).await.unwrap().unwrap();
    assert_eq!(secret.expose(), token);
    tracing::info!(?secret);
    assert!(store.replace(7, token).await.unwrap());
    let second: (Vec<u8>, Vec<u8>) = sqlx::query_as(query).fetch_one(&pool).await.unwrap();
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    assert!(store.replace(7, b"new token").await.unwrap());
    assert_eq!(store.get(7).await.unwrap().unwrap().expose(), b"new token");
    sqlx::query("UPDATE provider_credentials SET id=8 WHERE id=7")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        store.get(8).await,
        Err(StoreError::Authentication)
    ));
    let mut damaged = second.1;
    damaged[0] ^= 1;
    sqlx::query("UPDATE provider_credentials SET id=7, nonce=?, ciphertext=? WHERE id=8")
        .bind(second.0)
        .bind(damaged)
        .execute(&pool)
        .await
        .unwrap();
    let err = store.get(7).await.unwrap_err();
    assert!(matches!(err, StoreError::Authentication));
    tracing::info!(?err, message=%err);
    assert!(store.delete(7).await.unwrap());
    assert!(!store.delete(7).await.unwrap());
    assert!(!store.replace(7, token).await.unwrap());
    assert!(store.get(7).await.unwrap().is_none());

    log.rewind().unwrap();
    let mut output = String::new();
    log.read_to_string(&mut output).unwrap();
    assert!(output.contains("REDACTED"));
    for marker in [key_bytes.as_slice(), token.as_slice(), b"new token"] {
        assert!(!output.contains(std::str::from_utf8(marker).unwrap()));
        assert!(!output.contains(&format!("{marker:?}")));
    }
}

#[tokio::test]
async fn populated_store_refuses_to_initialize_missing_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("store.db").display());
    let pool = open(&url).await.unwrap();
    let key = dir.path().join("master.key");
    fs::write(&key, [1; 32]).unwrap();
    let store = CredentialStore::open(pool.clone(), &key).await.unwrap();
    store.insert(7, b"fictional-token").await.unwrap();
    drop(store);
    sqlx::query("DELETE FROM credential_key")
        .execute(&pool)
        .await
        .unwrap();

    for bytes in [[2; 32], [1; 32]] {
        fs::write(&key, bytes).unwrap();
        assert!(matches!(
            CredentialStore::open(pool.clone(), &key).await,
            Err(StoreError::Key)
        ));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM credential_key")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
}
