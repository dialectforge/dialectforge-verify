// DialectForge Verify — Client SDK (0.2.0)
//
// Thin Rust wrapper around the Verify REST API. Add to Cargo.toml:
//   dialectforge-verify = "0.2"
//
// QUICK START
// -----------
//   use dialectforge_verify::DFVerifyClient;
//
//   #[tokio::main]
//   async fn main() -> Result<(), Box<dyn std::error::Error>> {
//       let mut client = DFVerifyClient::new("YOUR-API-KEY");
//       let init = client.init().await?;
//       println!("Context id: {}, reloaded: {}", init.context_id, init.reloaded);
//
//       client.register_module("equality").await?;
//       client.register_theorem("t1", "Nat.add_comm", "equality", vec![]).await?;
//
//       let report = client.revoke("equality", "Soundness bug").await?;
//       println!("Scarred: {}, preserved: {}", report.directly_scarred, report.preserved);
//       Ok(())
//   }
//
// WHAT'S NEW IN 0.2
// -----------------
// - context_id is derived deterministically from your API key, so it is
//   stable across server restarts. 0.1 generated a fresh random context
//   on every init(), which meant any server restart destroyed your
//   dependency graph. If you are upgrading from 0.1, no code change is
//   required; existing calls work unchanged but now survive restarts.
// - init() returns InitResult with a reloaded flag telling you whether
//   your context was recovered from disk (true) or created fresh (false).
// - Typed DFVError enum instead of String errors, so callers can pattern
//   match on fault codes (DialectFault, TerminalFault, RevokedFault) vs.
//   transport errors.
// - with_base_url() lets you point at a private/on-prem deployment.
//   Default is https://verify.dialectforge.com.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;

const DEFAULT_BASE_URL: &str = "https://verify.dialectforge.com";

/// Errors returned by the SDK.
#[derive(Debug)]
pub enum DFVError {
    /// HTTP-level error (network, TLS, timeout).
    Transport(String),
    /// HTTP status >= 400 with a body we could parse.
    Api { status: u16, message: String },
    /// Server reported a dialect fault on a cross-module call.
    /// Usually means a cross-module write that isolation blocks.
    DialectFault(String),
    /// Server reported a terminal fault on an observe-bond module.
    TerminalFault(String),
    /// Server reported a revoked module fault — the module's seed was revoked.
    RevokedFault(String),
    /// init() was not called before another method that needs a context.
    NotInitialized,
    /// Response body did not parse as expected JSON.
    BadResponse(String),
}

impl fmt::Display for DFVError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DFVError::Transport(s) => write!(f, "transport error: {}", s),
            DFVError::Api { status, message } => write!(f, "api error {}: {}", status, message),
            DFVError::DialectFault(s) => write!(f, "dialect fault: {}", s),
            DFVError::TerminalFault(s) => write!(f, "terminal fault: {}", s),
            DFVError::RevokedFault(s) => write!(f, "revoked module fault: {}", s),
            DFVError::NotInitialized => write!(f, "client not initialized; call init() first"),
            DFVError::BadResponse(s) => write!(f, "bad response: {}", s),
        }
    }
}

impl std::error::Error for DFVError {}

impl From<reqwest::Error> for DFVError {
    fn from(e: reqwest::Error) -> Self {
        DFVError::Transport(e.to_string())
    }
}

pub type DFVResult<T> = Result<T, DFVError>;

pub struct DFVerifyClient {
    base_url: String,
    api_key: String,
    context_id: Option<String>,
    http: reqwest::Client,
}

/// What init() returns.
#[derive(Debug, Clone)]
pub struct InitResult {
    pub context_id: String,
    pub master_seed_prefix: String,
    /// true if the server already had a context under this id (e.g. recovered
    /// from a restart); false if it was created fresh this call.
    pub reloaded: bool,
}

#[derive(Deserialize)]
struct InitResponse {
    context_id: String,
    master_seed_prefix: String,
    #[serde(default)]
    reloaded: bool,
}

#[derive(Deserialize)]
struct ModuleResponse {
    #[allow(dead_code)]
    module_id: String,
    seed_prefix: String,
}

#[derive(Deserialize)]
pub struct CheckResult {
    pub allowed: bool,
    pub fault: Option<String>,
}

#[derive(Deserialize)]
pub struct TheoremResponse {
    pub theorem_id: String,
    pub status: String,
}

#[derive(Deserialize)]
pub struct RevokeReport {
    pub revoked_module: String,
    pub directly_scarred: usize,
    pub transitively_scarred: usize,
    pub preserved: usize,
    pub total_theorems: usize,
}

#[derive(Deserialize, Clone, Debug)]
pub struct HealthStatus {
    pub status: String,
    pub service: String,
    pub version: String,
}

impl DFVerifyClient {
    /// Create a new client pointing at https://verify.dialectforge.com.
    pub fn new(api_key: &str) -> Self {
        DFVerifyClient {
            base_url: DEFAULT_BASE_URL.to_string(),
            api_key: api_key.to_string(),
            context_id: None,
            http: reqwest::Client::new(),
        }
    }

    /// Point at a different deployment (on-prem, staging, etc.).
    pub fn with_base_url(mut self, url: &str) -> Self {
        self.base_url = url.trim_end_matches('/').to_string();
        self
    }

    /// The stable context id this client will use. Derived from the API key
    /// so it's the same across client restarts and server restarts.
    pub fn stable_context_id(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"dfverify-v0.2-ctx:");
        h.update(self.api_key.as_bytes());
        let d = h.finalize();
        format!("ctx_{}", hex::encode(&d[..8]))
    }

    /// Check that the server is reachable and healthy. Does not require auth.
    pub async fn health(&self) -> DFVResult<HealthStatus> {
        let resp = self
            .http
            .get(format!("{}/health", self.base_url))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(DFVError::Api {
                status: status.as_u16(),
                message: resp.text().await.unwrap_or_default(),
            });
        }
        resp.json::<HealthStatus>()
            .await
            .map_err(|e| DFVError::BadResponse(e.to_string()))
    }

    /// Initialize a verification context. Call once at startup, before any
    /// other method. Safe to call again: uses the same stable context id,
    /// so the server returns the existing context.
    pub async fn init(&mut self) -> DFVResult<InitResult> {
        let ctx_id = self.stable_context_id();
        let resp = self
            .http
            .post(format!("{}/api/v1/init", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&serde_json::json!({ "context_id": ctx_id }))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.map_err(DFVError::from)?;
        if !status.is_success() {
            return Err(DFVError::Api {
                status: status.as_u16(),
                message: body,
            });
        }
        let parsed: InitResponse = serde_json::from_str(&body)
            .map_err(|e| DFVError::BadResponse(format!("{}: {}", e, body)))?;
        self.context_id = Some(parsed.context_id.clone());
        Ok(InitResult {
            context_id: parsed.context_id,
            master_seed_prefix: parsed.master_seed_prefix,
            reloaded: parsed.reloaded,
        })
    }

    fn ctx(&self) -> DFVResult<&str> {
        self.context_id.as_deref().ok_or(DFVError::NotInitialized)
    }

    async fn post_json<R: for<'a> Deserialize<'a>>(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> DFVResult<R> {
        let resp = self
            .http
            .post(format!("{}{}", self.base_url, path))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await.map_err(DFVError::from)?;
        if !status.is_success() {
            return Err(DFVError::Api {
                status: status.as_u16(),
                message: text,
            });
        }
        serde_json::from_str(&text).map_err(|e| DFVError::BadResponse(format!("{}: {}", e, text)))
    }

    /// Register a proof checker module. Idempotent on the server: calling
    /// twice with the same module_id returns the same seed.
    pub async fn register_module(&self, module_id: &str) -> DFVResult<String> {
        let resp: ModuleResponse = self
            .post_json(
                "/api/v1/modules/register",
                serde_json::json!({
                    "context_id": self.ctx()?,
                    "module_id": module_id,
                }),
            )
            .await?;
        Ok(resp.seed_prefix)
    }

    /// Register an LLM or unverified fallback module with observe-only bond.
    /// It can read from other modules state but cannot write anywhere;
    /// any write attempt raises TerminalFault.
    pub async fn register_observer(&self, module_id: &str) -> DFVResult<String> {
        let resp: ModuleResponse = self
            .post_json(
                "/api/v1/modules/register",
                serde_json::json!({
                    "context_id": self.ctx()?,
                    "module_id": module_id,
                    "bond_type": "observe",
                }),
            )
            .await?;
        Ok(resp.seed_prefix)
    }

    /// Check a cross-module call. Returns Ok(()) if allowed, or a typed error
    /// if blocked. Call at every module boundary in your proof checker.
    pub async fn check(&self, caller: &str, target: &str, is_write: bool) -> DFVResult<()> {
        let resp: CheckResult = self
            .post_json(
                "/api/v1/verify",
                serde_json::json!({
                    "context_id": self.ctx()?,
                    "caller": caller,
                    "target": target,
                    "is_write": is_write,
                }),
            )
            .await?;
        if resp.allowed {
            return Ok(());
        }
        let fault = resp.fault.unwrap_or_else(|| "unknown fault".to_string());
        if fault.contains("DIALECT") {
            return Err(DFVError::DialectFault(fault));
        }
        if fault.contains("TERMINAL") {
            return Err(DFVError::TerminalFault(fault));
        }
        if fault.contains("REVOKED") {
            return Err(DFVError::RevokedFault(fault));
        }
        Err(DFVError::DialectFault(fault))
    }

    /// Register a verified theorem with its dependency list. Call after each
    /// successful proof check in your pipeline.
    pub async fn register_theorem(
        &self,
        theorem_id: &str,
        name: &str,
        verified_by: &str,
        dependencies: Vec<String>,
    ) -> DFVResult<String> {
        let resp: TheoremResponse = self
            .post_json(
                "/api/v1/theorems/register",
                serde_json::json!({
                    "context_id": self.ctx()?,
                    "theorem_id": theorem_id,
                    "name": name,
                    "verified_by": verified_by,
                    "dependencies": dependencies,
                }),
            )
            .await?;
        Ok(resp.status)
    }

    /// Revoke a module's seed. Returns the scar report.
    pub async fn revoke(&self, module_id: &str, reason: &str) -> DFVResult<RevokeReport> {
        self.post_json(
            "/api/v1/revoke",
            serde_json::json!({
                "context_id": self.ctx()?,
                "module_id": module_id,
                "reason": reason,
            }),
        )
        .await
    }

    /// Get current counts (verified, scarred, transitively_scarred).
    pub async fn status(&self) -> DFVResult<(usize, usize, usize)> {
        #[derive(Deserialize)]
        struct StatusResp {
            verified: usize,
            scarred: usize,
            transitively_scarred: usize,
        }
        let ctx = self.ctx()?;
        let resp = self
            .http
            .get(format!("{}/api/v1/status", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .query(&[("context_id", ctx)])
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await.map_err(DFVError::from)?;
        if !status.is_success() {
            return Err(DFVError::Api {
                status: status.as_u16(),
                message: text,
            });
        }
        let s: StatusResp = serde_json::from_str(&text)
            .map_err(|e| DFVError::BadResponse(format!("{}: {}", e, text)))?;
        Ok((s.verified, s.scarred, s.transitively_scarred))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_context_id_is_deterministic() {
        let c = DFVerifyClient::new("df-demo-slot-1-9ab78ab3");
        let id1 = c.stable_context_id();
        let id2 = c.stable_context_id();
        assert_eq!(id1, id2);
        assert!(id1.starts_with("ctx_"));
        assert_eq!(id1.len(), 4 + 16);
    }

    #[test]
    fn stable_context_id_differs_per_key() {
        let a = DFVerifyClient::new("key-a").stable_context_id();
        let b = DFVerifyClient::new("key-b").stable_context_id();
        assert_ne!(a, b);
    }

    #[test]
    fn dfverror_display() {
        let e = DFVError::DialectFault("bad write".into());
        assert!(format!("{}", e).contains("dialect fault"));
    }
}
