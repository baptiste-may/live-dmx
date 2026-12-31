//! Blocking HTTP client for the GDTF-Share public API (login, catalog list and
//! `.gdtf` download).
//!
//! See `docs/contributing/fixtures.md` (HTTP client section).

use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ureq::Agent;

use super::types::{GdtfCatalogItem, GdtfCatalogMode, GdtfLoginResponse};

/// Blocking HTTP client for the GDTF-Share public API.
///
/// Wraps a cookie-keeping `ureq` agent so the login session survives across
/// requests. Shared process-wide (see `get_client` in `commands.rs`), hence the
/// interior `Mutex`es.
pub struct GdtfShareClient {
    /// Shared agent; replaced on logout to drop the session cookies.
    agent: Arc<Mutex<Agent>>,
    /// In-memory flag set by a successful login; not verified against the server.
    is_authenticated: Arc<Mutex<bool>>,
}

impl Default for GdtfShareClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds an HTTP agent that keeps cookies and uses a 15 s connect timeout
/// and a 60 s per-read timeout.
fn build_agent() -> Agent {
    Agent::new_with_config(
        Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .build(),
    )
}

impl GdtfShareClient {
    /// Creates a logged-out client with a 15 s connect and 60 s read timeout.
    pub fn new() -> Self {
        let agent = build_agent();

        Self {
            agent: Arc::new(Mutex::new(agent)),
            is_authenticated: Arc::new(Mutex::new(false)),
        }
    }

    /// Returns whether a login succeeded since creation or the last logout.
    ///
    /// Only reflects an in-memory flag: an expired server session is not detected.
    pub fn is_logged_in(&self) -> bool {
        *self
            .is_authenticated
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Logs in to GDTF-Share with the given credentials.
    ///
    /// On success the session cookie is kept by the agent and the client is
    /// marked as authenticated.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails, the response cannot be parsed,
    /// or the server rejects the credentials (its message is returned).
    pub fn login(&self, user: &str, pass: &str) -> Result<(), String> {
        let agent = self.agent.lock().map_err(|e| e.to_string())?.clone();
        let payload = serde_json::json!({
            "user": user,
            "password": pass,
        });

        let mut response = agent
            .post("https://gdtf-share.com/apis/public/login.php")
            .send_json(payload)
            .map_err(|e| format!("Login request failed: {}", e))?;

        let login_res: GdtfLoginResponse = response
            .body_mut()
            .read_json()
            .map_err(|e| format!("Failed to parse login response: {}", e))?;

        if login_res.result {
            let mut auth = self
                .is_authenticated
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *auth = true;
            Ok(())
        } else {
            Err(login_res
                .error
                .unwrap_or_else(|| "GDTF-Share login failed".to_string()))
        }
    }

    /// Clears the authenticated flag and recreates the agent, dropping the session cookies.
    pub fn logout(&self) {
        let mut auth = self
            .is_authenticated
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *auth = false;
        let mut agent_lock = self.agent.lock().unwrap_or_else(|e| e.into_inner());
        *agent_lock = build_agent();
    }

    /// Fetches the online fixture list.
    ///
    /// Entries without a fixture or manufacturer name are skipped and missing
    /// optional fields are tolerated. Returned items are never installed or
    /// generic, and their modes carry only name and footprint (no channels or
    /// bounds). The response body is capped at 100 MiB to leave room for the
    /// catalog to grow while still bounding memory use.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails, the response exceeds the size
    /// cap, or it is not JSON with a `list` array.
    pub fn fetch_catalog_list(&self) -> Result<Vec<GdtfCatalogItem>, String> {
        let agent = self.agent.lock().map_err(|e| e.to_string())?.clone();
        let mut response = agent
            .get("https://gdtf-share.com/apis/public/getList.php")
            .call()
            .map_err(|e| format!("Failed to fetch GDTF-Share catalog: {}", e))?;

        let raw_val: Value = response
            .body_mut()
            .with_config()
            .limit(100 * 1024 * 1024)
            .read_json()
            .map_err(|e| format!("Failed to parse catalog JSON: {}", e))?;

        let list_array = raw_val
            .get("list")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "GDTF-Share getList response missing 'list' array".to_string())?;

        let mut items = Vec::with_capacity(list_array.len());
        for item in list_array {
            let rid = item.get("rid").and_then(|v| v.as_u64()).map(|v| v as u32);
            let fixture = item
                .get("fixture")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let manufacturer = item
                .get("manufacturer")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            if fixture.is_empty() || manufacturer.is_empty() {
                continue;
            }

            let revision = item
                .get("revision")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let uploader = item
                .get("uploader")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let rating = item.get("rating").and_then(|v| {
                if let Some(n) = v.as_f64() {
                    Some(n as f32)
                } else if let Some(s) = v.as_str() {
                    s.parse::<f32>().ok()
                } else {
                    None
                }
            });
            let uuid = item
                .get("uuid")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let filesize = item.get("filesize").and_then(|v| v.as_u64());

            let mut modes = Vec::new();
            if let Some(modes_arr) = item.get("modes").and_then(|v| v.as_array()) {
                for m in modes_arr {
                    if let Some(mode_obj) = m.as_object() {
                        let name = mode_obj
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Default")
                            .to_string();
                        let dmxfootprint = mode_obj
                            .get("dmxfootprint")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u32)
                            .unwrap_or(1);
                        modes.push(GdtfCatalogMode {
                            name,
                            dmxfootprint,
                            channels: None,
                            pan_bounds: None,
                            tilt_bounds: None,
                        });
                    }
                }
            }

            items.push(GdtfCatalogItem {
                rid,
                fixture,
                manufacturer,
                revision,
                uploader,
                rating,
                modes,
                uuid,
                filesize,
                is_installed: false,
                is_generic: false,
                categories: None,
            });
        }

        Ok(items)
    }

    /// Downloads the raw `.gdtf` archive for the given GDTF-Share revision id.
    ///
    /// The bytes are not validated here; callers parse them afterwards.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the body cannot be read.
    pub fn download_gdtf_file(&self, rid: u32) -> Result<Vec<u8>, String> {
        let agent = self.agent.lock().map_err(|e| e.to_string())?.clone();
        let url = format!(
            "https://gdtf-share.com/apis/public/downloadFile.php?rid={}",
            rid
        );

        let mut response = agent
            .get(&url)
            .call()
            .map_err(|e| format!("Failed to download GDTF file (rid {}): {}", rid, e))?;

        let mut bytes = Vec::new();
        let mut reader = response.body_mut().as_reader();
        std::io::copy(&mut reader, &mut bytes)
            .map_err(|e| format!("Failed to read downloaded GDTF file: {}", e))?;

        Ok(bytes)
    }
}
