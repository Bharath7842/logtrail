//! AES-256-GCM for credentials kept in the database.
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct Vault {
    cipher: Aes256Gcm,
}

impl Vault {
    pub fn new(secret: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(secret.len() >= 32, "APP_SECRET_KEY must be at least 32 characters");
        let key = Sha256::digest(secret.as_bytes());
        Ok(Self {
            cipher: Aes256Gcm::new_from_slice(&key).map_err(|_| anyhow::anyhow!("bad key"))?,
        })
    }

    pub fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce_bytes: [u8; 12] = rand::random();
        let nonce = Nonce::from(nonce_bytes);
        let mut out = nonce_bytes.to_vec();
        out.extend(self.cipher.encrypt(&nonce, plain).map_err(|_| anyhow::anyhow!("encryption failed"))?);
        Ok(out)
    }

    pub fn open(&self, sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(sealed.len() > 12, "stored secret is damaged");
        let (nonce, data) = sealed.split_at(12);
        let nonce_bytes: [u8; 12] = nonce.try_into()?;
        self.cipher
            .decrypt(&Nonce::from(nonce_bytes), data)
            .map_err(|_| anyhow::anyhow!("cannot read stored secret; was APP_SECRET_KEY changed?"))
    }
}
