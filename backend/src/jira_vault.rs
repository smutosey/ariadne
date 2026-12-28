//! Versioned authenticated storage for a single Jira connection.
use super::Config;
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};

pub(super) const ALIAS: &str = "@encrypted";
const LOCKED: &str = "Jira credential key unavailable or credentials changed";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Credentials {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub ca: String,
}

pub(super) struct Vault(LessSafeKey);
impl Vault {
    pub fn from_env() -> Result<Self, String> {
        let raw = std::env::var("ARIADNE_JIRA_KEY").map_err(|_| LOCKED)?;
        Self::new(&raw)
    }
    fn new(raw: &str) -> Result<Self, String> {
        if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(LOCKED.into());
        }
        let mut bytes = [0u8; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).map_err(|_| LOCKED)?
        }
        Ok(Self(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| LOCKED)?,
        )))
    }
    fn context(id: &str, c: &Config) -> Aad<Vec<u8>> {
        Aad::from(
            serde_json::to_vec(&("ariadne.jira.v1", id, &c.url, &c.auth, c.custom_ca))
                .expect("serializable fields"),
        )
    }
    pub fn seal(&self, id: &str, c: &Config, credentials: &Credentials) -> Result<Vec<u8>, String> {
        let mut nonce = [0u8; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| LOCKED)?;
        let mut payload = serde_json::to_vec(credentials).map_err(|_| LOCKED)?;
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Self::context(id, c),
                &mut payload,
            )
            .map_err(|_| LOCKED)?;
        let mut result = vec![1];
        result.extend_from_slice(&nonce);
        result.append(&mut payload);
        Ok(result)
    }
    pub fn open(&self, id: &str, c: &Config, mut data: Vec<u8>) -> Result<Credentials, String> {
        if data.len() < 29 || data[0] != 1 {
            return Err(LOCKED.into());
        }
        let nonce = Nonce::try_assume_unique_for_key(&data[1..13]).map_err(|_| LOCKED)?;
        let bytes = self
            .0
            .open_in_place(nonce, Self::context(id, c), &mut data[13..])
            .map_err(|_| LOCKED)?;
        serde_json::from_slice(bytes).map_err(|_| LOCKED.into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_account_is_bound_to_the_connection_and_destination() {
        let vault = Vault::new(&"af".repeat(32)).unwrap();
        let mut c:Config=serde_json::from_value(serde_json::json!({"url":"https://jira.invalid","credential":ALIAS,"auth":"basic","custom_ca":false,"mode":"read","kind":"dc","name":"Demo","timeout":10,"retries":0})).unwrap();
        let input = Credentials {
            username: "fictional".into(),
            secret: "sample token".into(),
            ca: String::new(),
        };
        let data = vault.seal("a", &c, &input).unwrap();
        assert_ne!(data, vault.seal("a", &c, &input).unwrap());
        assert_eq!(
            vault.open("a", &c, data.clone()).unwrap().secret,
            input.secret
        );
        assert!(
            Vault::new(&"ba".repeat(32))
                .unwrap()
                .open("a", &c, data.clone())
                .is_err()
        );
        assert!(vault.open("b", &c, data.clone()).is_err());
        let mut modified = data.clone();
        modified[17] ^= 1;
        assert!(vault.open("a", &c, modified).is_err());
        c.auth = "bearer".into();
        assert!(vault.open("a", &c, data.clone()).is_err());
        c.auth = "basic".into();
        c.url.push_str("/other");
        assert!(vault.open("a", &c, data).is_err());
    }
}
