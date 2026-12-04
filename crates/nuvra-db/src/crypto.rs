use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use data_encoding::{BASE64, HEXLOWER_PERMISSIVE};
use rand::rngs::OsRng;
use rand::RngCore;
use std::fs;
use std::path::Path;

use crate::{DbError, DbResult};

const ENC_PREFIX: &str = "enc:v1:";

pub struct SecretBox {
    key: [u8; 32],
}

impl SecretBox {
    pub fn load_or_create(key_dir: &Path) -> DbResult<Self> {
        if let Ok(hex_env) = std::env::var("NUVRA_ENCRYPTION_KEY") {
            let trimmed = hex_env.trim();
            if !trimmed.is_empty() {
                let bytes = HEXLOWER_PERMISSIVE
                    .decode(trimmed.as_bytes())
                    .map_err(|e| DbError::Internal(format!("Invalid NUVRA_ENCRYPTION_KEY hex: {}", e)))?;
                if bytes.len() != 32 {
                    return Err(DbError::Internal(
                        "NUVRA_ENCRYPTION_KEY must be 64 hex characters (32 bytes)".into(),
                    ));
                }
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(Self { key });
            }
        }

        let key_path = key_dir.join("master.key");
        if key_path.exists() {
            let content = fs::read_to_string(&key_path)
                .map_err(|e| DbError::Internal(format!("Failed to read master.key: {}", e)))?;
            let bytes = HEXLOWER_PERMISSIVE
                .decode(content.trim().as_bytes())
                .map_err(|e| DbError::Internal(format!("Corrupt master.key: {}", e)))?;
            if bytes.len() != 32 {
                return Err(DbError::Internal("master.key must be 32 bytes".into()));
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Ok(Self { key });
        }

        let mut key = [0u8; 32];
        OsRng.fill_bytes(&mut key);
        if let Some(parent) = key_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let hex_key = HEXLOWER_PERMISSIVE.encode(&key);
        fs::write(&key_path, format!("{}\n", hex_key))
            .map_err(|e| DbError::Internal(format!("Failed to write master.key: {}", e)))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
        }
        Ok(Self { key })
    }

    pub fn from_key(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn encrypt(&self, plaintext: &str) -> DbResult<String> {
        if plaintext.is_empty() || plaintext.starts_with(ENC_PREFIX) {
            return Ok(plaintext.to_string());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| DbError::Internal(format!("Encryption failed: {}", e)))?;

        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("{}{}", ENC_PREFIX, BASE64.encode(&combined)))
    }

    pub fn decrypt(&self, stored: &str) -> DbResult<String> {
        if stored.is_empty() || !stored.starts_with(ENC_PREFIX) {
            return Ok(stored.to_string());
        }
        let b64 = &stored[ENC_PREFIX.len()..];
        let combined = BASE64
            .decode(b64.as_bytes())
            .map_err(|e| DbError::Internal(format!("Invalid encrypted payload: {}", e)))?;
        if combined.len() < 13 {
            return Err(DbError::Internal("Encrypted payload too short".into()));
        }
        let (nonce_bytes, ciphertext) = combined.split_at(12);
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let nonce = Nonce::from_slice(nonce_bytes);
        let plain = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|e| DbError::Internal(format!("Decryption failed: {}", e)))?;
        String::from_utf8(plain)
            .map_err(|e| DbError::Internal(format!("Invalid UTF-8 in decrypted secret: {}", e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt_roundtrip() {
        let box_ = SecretBox::from_key([0x42u8; 32]);
        let enc = box_.encrypt("super_secret_pw!").unwrap();
        assert!(enc.starts_with("enc:v1:"));
        assert_ne!(enc, "super_secret_pw!");
        assert_eq!(box_.decrypt(&enc).unwrap(), "super_secret_pw!");
    }

    #[test]
    fn test_legacy_plaintext_passthrough() {
        let box_ = SecretBox::from_key([0x42u8; 32]);
        assert_eq!(box_.decrypt("legacy_plain").unwrap(), "legacy_plain");
        assert_eq!(box_.decrypt("").unwrap(), "");
    }
}
