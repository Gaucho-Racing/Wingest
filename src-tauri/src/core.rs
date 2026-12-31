use chrono::{DateTime, Utc};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::ApiError;
use crate::session::{Session, SessionError};

pub const DEVICE_KIND: &str = "wingest";
const MANAGE_DEVICES: &str = "devices.manage";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub entity_id: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Org {
    pub id: String,
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyRef {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Connection {
    pub device_id: String,
    pub vehicle_id: String,
    pub key: KeyRef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub hardware_id: Option<String>,
    pub disabled_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub connections: Vec<Connection>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectedKey {
    pub api_key: String,
}

#[derive(Deserialize)]
struct Permissions {
    #[serde(default)]
    owner: bool,
    #[serde(default)]
    permissions: Vec<String>,
}

fn org_path(org: &str) -> String {
    format!("/api/core/orgs/{org}")
}

fn connection_path(org: &str, vehicle: &str, device: &str) -> String {
    format!("/api/core/orgs/{org}/vehicles/{vehicle}/devices/{device}")
}

pub async fn me(s: &Session) -> Result<Profile, SessionError> {
    s.call(Method::GET, "/api/core/users/@me", None).await
}

pub async fn orgs(s: &Session) -> Result<Vec<Org>, SessionError> {
    s.call(Method::GET, "/api/core/orgs", None).await
}

pub async fn vehicles(s: &Session, org: &str) -> Result<Vec<Vehicle>, SessionError> {
    let all: Vec<Vehicle> = s
        .call(Method::GET, &format!("{}/vehicles", org_path(org)), None)
        .await?;
    Ok(all
        .into_iter()
        .filter(|v| v.archived_at.is_none())
        .collect())
}

pub async fn can_manage_devices(s: &Session, org: &str) -> Result<bool, SessionError> {
    let p: Permissions = s
        .call(Method::GET, &format!("{}/permissions", org_path(org)), None)
        .await?;
    Ok(p.owner || p.permissions.iter().any(|k| k == MANAGE_DEVICES))
}

/// Finds this PC's device, registering it the first time. The hardware ID is
/// unique per organization, so a second PC install adopts the existing device
/// instead of creating another.
pub async fn ensure_device(
    s: &Session,
    org: &str,
    hardware_id: &str,
    name: &str,
) -> Result<Device, SessionError> {
    let devices: Vec<Device> = s
        .call(Method::GET, &format!("{}/devices", org_path(org)), None)
        .await?;
    if let Some(d) = devices
        .into_iter()
        .find(|d| d.hardware_id.as_deref() == Some(hardware_id))
    {
        return Ok(d);
    }
    let body = json!({ "kind": DEVICE_KIND, "name": name, "hardware_id": hardware_id });
    match s
        .call::<Device>(
            Method::POST,
            &format!("{}/devices", org_path(org)),
            Some(&body),
        )
        .await
    {
        Err(SessionError::Api(e)) if e.status() == Some(409) => existing_from_conflict(e),
        other => other,
    }
}

fn existing_from_conflict(e: ApiError) -> Result<Device, SessionError> {
    e.data()
        .and_then(|d| d.get("device"))
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .ok_or(SessionError::Api(e))
}

/// Connects the device to the vehicle and returns a fresh upload key. If the
/// device is already connected its old key is replaced, since Mapache never
/// shows a key twice.
pub async fn connect(
    s: &Session,
    org: &str,
    vehicle: &str,
    device: &Device,
) -> Result<ConnectedKey, SessionError> {
    let path = connection_path(org, vehicle, &device.id);
    if device.connections.iter().any(|c| c.vehicle_id == vehicle) {
        return s.call(Method::POST, &format!("{path}/key"), None).await;
    }
    match s.call(Method::PUT, &path, None).await {
        Err(SessionError::Api(e)) if e.status() == Some(409) => {
            s.call(Method::POST, &format!("{path}/key"), None).await
        }
        other => other,
    }
}

pub fn device_name(profile: &Profile, computer: &str) -> String {
    match profile
        .first_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(first) => format!("{first}'s {computer}"),
        None => computer.to_string(),
    }
}

/// `mpk_<ulid>.<secret>` → `mpk_<ulid>`, the MQTT username and topic scope.
pub fn key_id(api_key: &str) -> Option<&str> {
    let (id, secret) = api_key.split_once('.')?;
    (id.starts_with("mpk_") && id.len() > 4 && !secret.is_empty()).then_some(id)
}
