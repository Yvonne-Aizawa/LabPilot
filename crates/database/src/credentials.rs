//! Interne opslag voor toegangsgegevens van providers.
use chacha20poly1305::{
    aead::{rand_core::RngCore, Aead, KeyInit, OsRng, Payload},
    XChaCha20Poly1305, XNonce,
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{env, fmt, fs::File, io::Read, path::Path};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("Hoofdsleutel ontbreekt of is ongeldig")]
    Key,
    #[error("Authenticatie van het toegangsgegeven mislukt")]
    Authentication,
    #[error("Opslaan van het toegangsgegeven mislukt")]
    Encryption,
    #[error("Databasebewerking voor toegangsgegevens mislukt")]
    Database,
}

impl From<sqlx::Error> for StoreError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}

pub struct CredentialStore {
    pool: SqlitePool,
    cipher: XChaCha20Poly1305,
}

impl CredentialStore {
    pub async fn from_env(pool: SqlitePool) -> Result<Self, StoreError> {
        let path = env::var_os("LABPILOT_MASTER_KEY_FILE").ok_or(StoreError::Key)?;
        Self::open(pool, Path::new(&path)).await
    }

    pub async fn open(pool: SqlitePool, path: &Path) -> Result<Self, StoreError> {
        let mut key = Zeroizing::new(Vec::new());
        File::open(path)
            .and_then(|file| file.take(33).read_to_end(&mut key))
            .map_err(|_| StoreError::Key)?;
        let cipher = XChaCha20Poly1305::new_from_slice(&key).map_err(|_| StoreError::Key)?;
        let fingerprint = Sha256::digest(&*key);
        // Ook twee gelijktijdige eerste gebruikers moeten dezelfde sleutel aanbieden.
        sqlx::query(
            "INSERT INTO credential_key (singleton, fingerprint)
             SELECT 1, ? WHERE NOT EXISTS (SELECT 1 FROM provider_credentials)
             ON CONFLICT(singleton) DO NOTHING",
        )
        .bind(fingerprint.as_slice())
        .execute(&pool)
        .await?;
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT fingerprint FROM credential_key WHERE singleton = 1")
                .fetch_optional(&pool)
                .await?
                .ok_or(StoreError::Key)?;
        if stored != fingerprint.as_slice() {
            return Err(StoreError::Key);
        }
        Ok(Self { pool, cipher })
    }

    fn encrypt(&self, id: i64, value: &[u8]) -> Result<([u8; 24], Vec<u8>), StoreError> {
        let mut nonce = [0; 24];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| StoreError::Encryption)?;
        let ciphertext = self
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: value,
                    aad: &id.to_be_bytes(),
                },
            )
            .map_err(|_| StoreError::Encryption)?;
        Ok((nonce, ciphertext))
    }

    pub async fn insert(&self, id: i64, value: &[u8]) -> Result<(), StoreError> {
        let (nonce, ciphertext) = self.encrypt(id, value)?;
        sqlx::query("INSERT INTO provider_credentials (id, nonce, ciphertext) VALUES (?, ?, ?)")
            .bind(id)
            .bind(nonce.as_slice())
            .bind(ciphertext)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get(&self, id: i64) -> Result<Option<Secret>, StoreError> {
        let row: Option<(Vec<u8>, Vec<u8>)> =
            sqlx::query_as("SELECT nonce, ciphertext FROM provider_credentials WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((nonce, ciphertext)) = row else {
            return Ok(None);
        };
        let nonce: [u8; 24] = nonce.try_into().map_err(|_| StoreError::Authentication)?;
        let plaintext = self
            .cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &ciphertext,
                    aad: &id.to_be_bytes(),
                },
            )
            .map_err(|_| StoreError::Authentication)?;
        Ok(Some(Secret(Zeroizing::new(plaintext))))
    }

    pub async fn replace(&self, id: i64, value: &[u8]) -> Result<bool, StoreError> {
        let (nonce, ciphertext) = self.encrypt(id, value)?;
        Ok(
            sqlx::query("UPDATE provider_credentials SET nonce = ?, ciphertext = ? WHERE id = ?")
                .bind(nonce.as_slice())
                .bind(ciphertext)
                .bind(id)
                .execute(&self.pool)
                .await?
                .rows_affected()
                == 1,
        )
    }

    pub async fn delete(&self, id: i64) -> Result<bool, StoreError> {
        Ok(sqlx::query("DELETE FROM provider_credentials WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected()
            == 1)
    }
}
