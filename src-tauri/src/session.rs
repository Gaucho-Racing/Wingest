use chrono::{DateTime, Duration, Utc};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::api::{ApiError, Client};
use crate::config::Server;
use crate::store;

const SECRET_NAME: &str = "session";
const REFRESH_MARGIN: Duration = Duration::seconds(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    access_expires_at: DateTime<Utc>,
    refresh_token: String,
    refresh_expires_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: i64,
    refresh_token: String,
    refresh_expires_at: DateTime<Utc>,
}

impl From<TokenResponse> for Tokens {
    fn from(r: TokenResponse) -> Self {
        Tokens {
            access_token: r.access_token,
            access_expires_at: Utc::now() + Duration::seconds(r.expires_in),
            refresh_token: r.refresh_token,
            refresh_expires_at: r.refresh_expires_at,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("sign in to continue")]
    SignedOut,
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    Secret(#[from] store::SecretError),
}

impl Serialize for SessionError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// A user's Mapache session. Refresh tokens are single use, so every refresh
/// happens under one lock and the result is persisted before it is used.
pub struct Session {
    server: Server,
    client: Client,
    tokens: Mutex<Option<Tokens>>,
}

impl Session {
    pub fn restore(server: Server) -> Self {
        let tokens = store::secret_get(server, SECRET_NAME)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Tokens>(&s).ok())
            .filter(|t| t.refresh_expires_at > Utc::now());
        Self {
            server,
            client: Client::new(server.api_url()),
            tokens: Mutex::new(tokens),
        }
    }

    pub async fn signed_in(&self) -> bool {
        self.tokens
            .lock()
            .await
            .as_ref()
            .is_some_and(|t| t.refresh_expires_at > Utc::now())
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<(), SessionError> {
        let resp: TokenResponse = self
            .client
            .call(
                Method::POST,
                "/api/auth/login",
                None,
                Some(&json!({ "email": email, "password": password })),
            )
            .await?;
        self.save(Some(resp.into())).await
    }

    pub async fn logout(&self) -> Result<(), SessionError> {
        let previous = self.tokens.lock().await.take();
        store::secret_delete(self.server, SECRET_NAME)?;
        if let Some(t) = previous {
            let body = json!({ "refresh_token": t.refresh_token });
            let _ = self
                .client
                .call::<Value>(Method::POST, "/api/auth/logout", None, Some(&body))
                .await;
        }
        Ok(())
    }

    /// Calls Mapache as the user, refreshing first when the access token is
    /// about to expire and once more if it is refused anyway.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, SessionError> {
        let token = self.access(None).await?;
        match self
            .client
            .call(method.clone(), path, Some(&token), body)
            .await
        {
            Err(e) if e.status() == Some(401) => {
                let token = self.access(Some(&token)).await?;
                Ok(self.client.call(method, path, Some(&token), body).await?)
            }
            other => Ok(other?),
        }
    }

    async fn access(&self, rejected: Option<&str>) -> Result<String, SessionError> {
        let mut guard = self.tokens.lock().await;
        let Some(tokens) = guard.clone() else {
            return Err(SessionError::SignedOut);
        };
        let replaced = rejected.is_some_and(|r| r != tokens.access_token);
        if replaced
            || (rejected.is_none() && tokens.access_expires_at - REFRESH_MARGIN > Utc::now())
        {
            return Ok(tokens.access_token);
        }
        let body = json!({ "refresh_token": tokens.refresh_token });
        match self
            .client
            .call::<TokenResponse>(Method::POST, "/api/auth/refresh", None, Some(&body))
            .await
        {
            Ok(resp) => {
                let fresh: Tokens = resp.into();
                let access = fresh.access_token.clone();
                store::secret_set(
                    self.server,
                    SECRET_NAME,
                    &serde_json::to_string(&fresh).expect("tokens serialize"),
                )?;
                *guard = Some(fresh);
                Ok(access)
            }
            Err(e) if matches!(e.status(), Some(401 | 403)) => {
                *guard = None;
                store::secret_delete(self.server, SECRET_NAME)?;
                Err(SessionError::SignedOut)
            }
            Err(e) => Err(e.into()),
        }
    }

    async fn save(&self, tokens: Option<Tokens>) -> Result<(), SessionError> {
        let mut guard = self.tokens.lock().await;
        match &tokens {
            Some(t) => store::secret_set(
                self.server,
                SECRET_NAME,
                &serde_json::to_string(t).expect("tokens serialize"),
            )?,
            None => store::secret_delete(self.server, SECRET_NAME)?,
        }
        *guard = tokens;
        Ok(())
    }
}
