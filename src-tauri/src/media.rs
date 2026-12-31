use std::collections::HashMap;
use std::path::Path;

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiError, Client};

#[derive(Debug, Deserialize)]
pub struct Presigned {
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct LiveGrant {
    pub url: String,
    pub token: String,
}

#[derive(Deserialize)]
struct Created {
    id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("couldn't read {path}: {source}")]
    File {
        path: String,
        source: std::io::Error,
    },
    #[error("storage refused the upload ({0})")]
    Storage(u16),
    #[error("couldn't reach storage: {0}")]
    Network(String),
}

impl MediaError {
    /// The key was revoked or replaced, so retrying with it is pointless.
    pub fn refuses_key(&self) -> bool {
        matches!(self, MediaError::Api(e) if matches!(e.status(), Some(401 | 403)))
    }

    /// Mapache no longer has the video, as when it deleted one nothing was
    /// uploaded for.
    pub fn video_gone(&self) -> bool {
        matches!(self, MediaError::Api(e) if e.status() == Some(404))
    }

    pub fn retryable(&self) -> bool {
        match self {
            MediaError::Api(e) => e.status().is_none_or(|s| s >= 500 || s == 429),
            MediaError::Storage(s) => *s >= 500 || *s == 403,
            MediaError::Network(_) => true,
            MediaError::File { .. } => false,
        }
    }
}

async fn read(file: &Path) -> Result<Vec<u8>, MediaError> {
    tokio::fs::read(file)
        .await
        .map_err(|source| MediaError::File {
            path: file.display().to_string(),
            source,
        })
}

/// The media service's device routes, called with the connection's upload key.
#[derive(Clone)]
pub struct Media {
    client: Client,
    key: String,
}

impl Media {
    pub fn new(client: Client, key: String) -> Self {
        Self { client, key }
    }

    async fn send<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Value,
    ) -> Result<T, ApiError> {
        self.client
            .call(method, path, Some(&self.key), Some(&body))
            .await
    }

    pub async fn create_video(
        &self,
        started_at_us: i64,
        width: u32,
        height: u32,
    ) -> Result<String, MediaError> {
        let body = json!({ "started_at_us": started_at_us, "codec": "h264", "width": width, "height": height });
        let created: Created = self.send(Method::POST, "/api/media/videos", body).await?;
        Ok(created.id)
    }

    pub async fn upload_init(&self, video: &str, file: &Path) -> Result<(), MediaError> {
        let bytes = read(file).await?;
        let upload: Presigned = self
            .send(
                Method::PUT,
                &format!("/api/media/videos/{video}/init"),
                json!({ "size_bytes": bytes.len() }),
            )
            .await?;
        self.put(upload, bytes).await?;
        self.send::<Value>(
            Method::POST,
            &format!("/api/media/videos/{video}/init/complete"),
            json!({}),
        )
        .await?;
        Ok(())
    }

    pub async fn upload_segment(
        &self,
        video: &str,
        seq: u32,
        started_at_us: i64,
        duration_us: i64,
        file: &Path,
    ) -> Result<(), MediaError> {
        let bytes = read(file).await?;
        let body = json!({ "started_at_us": started_at_us, "duration_us": duration_us, "size_bytes": bytes.len() });
        let upload: Presigned = self
            .send(
                Method::PUT,
                &format!("/api/media/videos/{video}/segments/{seq}"),
                body,
            )
            .await?;
        self.put(upload, bytes).await?;
        self.send::<Value>(
            Method::POST,
            &format!("/api/media/videos/{video}/segments/{seq}/complete"),
            json!({}),
        )
        .await?;
        Ok(())
    }

    pub async fn finish(&self, video: &str, ended_at_us: i64) -> Result<(), MediaError> {
        self.send::<Value>(
            Method::POST,
            &format!("/api/media/videos/{video}/finish"),
            json!({ "ended_at_us": ended_at_us }),
        )
        .await?;
        Ok(())
    }

    pub async fn live_grant(&self) -> Result<LiveGrant, MediaError> {
        Ok(self
            .send(Method::POST, "/api/media/live/publish", json!({}))
            .await?)
    }

    /// Sends the file with exactly the headers that were signed.
    async fn put(&self, upload: Presigned, bytes: Vec<u8>) -> Result<(), MediaError> {
        let method = Method::from_bytes(upload.method.as_bytes()).unwrap_or(Method::PUT);
        let mut req = self
            .client
            .http()
            .request(method, &upload.url)
            .timeout(std::time::Duration::from_secs(300));
        for (k, v) in &upload.headers {
            req = req.header(k, v);
        }
        let resp = req
            .body(bytes)
            .send()
            .await
            .map_err(|e| MediaError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(MediaError::Storage(resp.status().as_u16()));
        }
        Ok(())
    }
}
