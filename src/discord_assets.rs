//! User-triggered listing of existing Discord Rich Presence art assets.
//!
//! The endpoint is used by the MIT-licensed CustomRP project. Treat it as a
//! best-effort integration: Discord may change or restrict access. No Discord
//! user token, bot token, password, or client secret is necessary or accepted.
//! Never call this from the foreground detection or presence update worker.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::Duration;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DiscordArtAsset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub r#type: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawAsset {
    id: String,
    name: String,
    #[serde(default)]
    r#type: Option<serde_json::Value>,
}

pub fn asset_application_id(id: &str) -> Result<&str, String> {
    let id = id.trim();
    if !(17..=20).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Enter a valid Discord Application ID (17–20 digits).".into());
    }
    Ok(id)
}

pub fn list_assets(application_id: &str) -> Result<Vec<DiscordArtAsset>, String> {
    let id = asset_application_id(application_id)?;
    let url = format!("https://discord.com/api/v10/oauth2/applications/{id}/assets");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout_read(Duration::from_secs(8))
        .timeout_write(Duration::from_secs(4))
        .build();
    let response = agent.get(&url)
        .set("Accept", "application/json")
        .set("User-Agent", "AppCord/0.3")
        .call()
        .map_err(|e| format!("Discord asset listing is unavailable ({e}). Enter an asset key or public image URL manually."))?;
    let mut body = Vec::new();
    response.into_reader()
        .take(256 * 1024 + 1)
        .read_to_end(&mut body)
        .map_err(|e| format!("Could not read Discord assets ({e})."))?;
    if body.len() > 256 * 1024 {
        return Err("Discord returned an unexpectedly large asset list.".into());
    }
    let raw: Vec<RawAsset> = serde_json::from_slice(&body)
        .map_err(|_| "Discord returned an unexpected asset response. Enter an asset key manually.".to_owned())?;
    if raw.len() > 500 { return Err("Discord returned too many assets.".into()); }
    Ok(raw.into_iter()
        .filter(|asset| asset.id.bytes().all(|c| c.is_ascii_digit())
            && asset.name.len() <= 128
            && !asset.name.is_empty())
        .map(|asset| DiscordArtAsset { id: asset.id, name: asset.name, r#type: asset.r#type })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_application_ids_not_urls_or_credentials() {
        assert_eq!(asset_application_id("1551866341076762774").unwrap(), "1551866341076762774");
        for id in ["", "123", "https://discord.com", "1551866341076762774/token", "abc123456789012345"] {
            assert!(asset_application_id(id).is_err());
        }
    }
}
