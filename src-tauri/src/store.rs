use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Server;

const KEYRING_SERVICE: &str = "racing.gaucho.wingest";

/// Choices that survive restarts. Secrets never go here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub server: Server,
    pub org_id: Option<String>,
    pub vehicle_id: Option<String>,
    /// Names for the chosen org and vehicle, so the dashboard works from the
    /// device's key alone once the user's session has ended.
    #[serde(default)]
    pub scope: Option<Scope>,
    pub device_id: Option<String>,
    pub hardware_id: Option<String>,
    #[serde(default = "default_port")]
    pub udp_port: u16,
    #[serde(default)]
    pub capture_target: CaptureTarget,
}

fn default_port() -> u16 {
    crate::f1::DEFAULT_PORT
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scope {
    pub org_name: String,
    pub org_slug: String,
    pub vehicle_name: String,
    pub vehicle_slug: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CaptureTarget {
    #[default]
    Game,
    Monitor,
}

pub struct PrefsFile {
    path: PathBuf,
}

impl PrefsFile {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("prefs.json"),
        }
    }

    pub fn load(&self) -> Prefs {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Prefs {
                udp_port: default_port(),
                ..Prefs::default()
            })
    }

    pub fn save(&self, prefs: &Prefs) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(prefs)?)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the system credential store refused: {0}")]
pub struct SecretError(String);

/// Secrets live in the OS credential store (Windows Credential Manager),
/// namespaced by server so staging and local never mix.
pub fn secret_get(server: Server, name: &str) -> Result<Option<String>, SecretError> {
    match entry(server, name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(SecretError(e.to_string())),
    }
}

pub fn secret_set(server: Server, name: &str, value: &str) -> Result<(), SecretError> {
    entry(server, name)?
        .set_password(value)
        .map_err(|e| SecretError(e.to_string()))
}

pub fn secret_delete(server: Server, name: &str) -> Result<(), SecretError> {
    match entry(server, name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(SecretError(e.to_string())),
    }
}

fn entry(server: Server, name: &str) -> Result<keyring::Entry, SecretError> {
    let server = serde_json::to_value(server)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    keyring::Entry::new(KEYRING_SERVICE, &format!("{server}:{name}"))
        .map_err(|e| SecretError(e.to_string()))
}
