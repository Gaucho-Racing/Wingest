use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{message}")]
    Status {
        status: u16,
        message: String,
        data: Value,
    },
    #[error("couldn't reach Mapache: {0}")]
    Network(String),
    #[error("Mapache sent a response Wingest couldn't read: {0}")]
    Decode(String),
}

impl ApiError {
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    pub fn data(&self) -> Option<&Value> {
        match self {
            ApiError::Status { data, .. } => Some(data),
            _ => None,
        }
    }
}

impl Serialize for ApiError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Deserialize)]
struct Envelope {
    data: Option<Value>,
}

/// Calls Mapache through its gateway, unwrapping the kerbecs envelope.
#[derive(Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("MapacheWingest/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("the HTTP client configuration is static");
        Self {
            base: base.trim_end_matches('/').to_string(),
            http,
        }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        let mut req = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(token) = bearer {
            req = req.bearer_auth(token);
        }
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let data = if bytes.is_empty() {
            Value::Null
        } else {
            match serde_json::from_slice::<Envelope>(&bytes) {
                Ok(env) => env.data.unwrap_or(Value::Null),
                Err(_) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            }
        };
        if !status.is_success() {
            return Err(ApiError::Status {
                status: status.as_u16(),
                message: message_of(status, &data),
                data,
            });
        }
        let data = if data.is_null() && status == StatusCode::NO_CONTENT {
            Value::Null
        } else {
            data
        };
        serde_json::from_value(data).map_err(|e| ApiError::Decode(e.to_string()))
    }
}

fn message_of(status: StatusCode, data: &Value) -> String {
    data.get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Mapache answered {status}"))
}
