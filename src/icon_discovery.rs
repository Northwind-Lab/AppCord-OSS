//! Background icon discovery from a public catalogue. No foreground app name,
//! window title, file path, or per-app query is sent to the catalogue server.
//!
//! One shared, bounded HTTPS request downloads a filename index when the user
//! enables online icons. Matching and positive/negative result caching happen
//! locally; Discord subsequently fetches only the selected public image URL.
//! This cannot publish icons extracted from local executables to Discord.
use crate::config::Settings;
use crate::engine::{ActiveApp, DESKTOP_PRESENCE_ID};
use crate::icons;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const INDEX_URL: &str = "https://raw.githubusercontent.com/homarr-labs/dashboard-icons/main/tree.json";
const IMAGE_BASE: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/";
const CATALOG_TTL: u64 = 7 * 24 * 60 * 60;
const RETRY_DELAY: u64 = 15 * 60;
const MAX_CATALOG_BYTES: u64 = 512 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct DiskCache {
    version: u8,
    fetched_at: u64,
    png: Vec<String>,
    /// Identifiers stay on the user's computer, never go to the catalogue.
    results: BTreeMap<String, Option<String>>,
}

struct Shared {
    cache: DiskCache,
    refreshing: bool,
    last_attempt: u64,
    error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueStatus {
    pub ready: bool,
    pub refreshing: bool,
    pub matched_apps: usize,
    pub last_updated: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IconSuggestion {
    pub name: String,
    pub url: String,
}

pub struct IconResolver {
    shared: Arc<Mutex<Shared>>,
    refresh_tx: mpsc::Sender<()>,
}

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn cache_path() -> Option<PathBuf> {
    Some(Settings::path().ok()?.parent()?.join("icons-cache.json"))
}

fn save(path: Option<&PathBuf>, data: &DiskCache) {
    if let Some(path) = path {
        if let Some(parent) = path.parent() {
            if fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        if let Ok(json) = serde_json::to_vec(data) {
            // Failed/partial writes never replace an existing good cache.
            let temp = path.with_extension("json.tmp");
            if fs::write(&temp, json).is_ok() {
                #[cfg(windows)]
                {
                    let _ = fs::remove_file(path);
                }
                let _ = fs::rename(temp, path);
            }
        }
    }
}

fn load(path: Option<&PathBuf>) -> DiskCache {
    let Some(path) = path else {
        return DiskCache::default();
    };
    let Ok(data) = fs::read(path) else {
        return DiskCache::default();
    };
    if data.len() > 2 * 1024 * 1024 {
        return DiskCache::default();
    }
    let Ok(mut cache) = serde_json::from_slice::<DiskCache>(&data) else {
        return DiskCache::default();
    };
    if cache.version != 1 || cache.png.len() > 15_000 || cache.results.len() > 5_000 {
        return DiskCache::default();
    }
    cache.png.retain(|slug| valid_slug(slug));
    cache.png.sort_unstable();
    cache.png.dedup();
    cache
}

fn valid_slug(slug: &str) -> bool {
    slug.len() >= 2 && slug.len() <= 100
        && slug.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn fetch_catalogue() -> Result<Vec<String>, String> {
    let response = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout_read(Duration::from_secs(8))
        .timeout_write(Duration::from_secs(4))
        .build()
        .get(INDEX_URL)
        .call()
        .map_err(|e| format!("Icon catalogue unavailable ({e})"))?;
    let mut bytes = Vec::new();
    response.into_reader().take(MAX_CATALOG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read icon catalogue ({e})"))?;
    if bytes.len() as u64 > MAX_CATALOG_BYTES {
        return Err("Icon catalogue exceeded the download size limit".into());
    }

    #[derive(Deserialize)]
    struct Inventory { png: Vec<String> }
    let mut files = serde_json::from_slice::<Inventory>(&bytes)
        .map_err(|e| format!("Invalid icon catalogue ({e})"))?
        .png
        .into_iter()
        .filter_map(|filename| filename.strip_suffix(".png").map(str::to_owned))
        .filter(|slug| valid_slug(slug))
        .collect::<Vec<_>>();
    files.sort_unstable();
    files.dedup();
    if files.len() < 500 || files.len() > 15_000 {
        return Err("Icon catalogue is unexpectedly empty or too large".into());
    }
    Ok(files)
}

fn slug(raw: &str) -> String {
    let mut result = String::new();
    for character in raw.chars() {
        if character.is_ascii_alphanumeric() {
            result.push(character.to_ascii_lowercase());
        } else if !result.is_empty() && !result.ends_with('-') {
            result.push('-');
        }
    }
    result.trim_matches('-').to_owned()
}

/// Prefer exact display-name matches. We intentionally do not do fuzzy
/// Levenshtein search, which can put another company's logo on a user's app.
fn candidates(app: &ActiveApp, settings: &Settings) -> Vec<String> {
    let mut names = Vec::new();
    let preferred = settings.profile(&app.id).name.unwrap_or_else(|| app.display_name.clone());
    let name = slug(&preferred);
    if name.len() >= 3 { names.push(name.clone()); }
    for suffix in ["-desktop-app", "-desktop", "-application", "-app", "-root"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            if stripped.len() >= 3 { names.push(stripped.to_owned()); }
        }
    }
    // The stable executable filename can help with ordinary native programs,
    // but Chrome PWA IDs contain opaque profile data and must never be used.
    if !app.id.starts_with("webapp:") {
        let executable = app.id.to_ascii_lowercase();
        if let Some(stem) = executable.strip_suffix(".exe") {
            let stem = stem.strip_suffix(".root").unwrap_or(stem);
            let executable_slug = slug(stem);
            if executable_slug.len() >= 3 && executable_slug == name {
                names.push(executable_slug);
            }
        }
    }
    names.dedup();
    names
}

fn match_catalogue(
    app: &ActiveApp,
    settings: &Settings,
    names: &[String],
) -> Option<String> {
    candidates(app, settings).iter().find(|candidate| {
        names.binary_search(candidate).is_ok()
    }).map(|name| format!("{IMAGE_BASE}{name}.png"))
}

fn result_key(app: &ActiveApp, settings: &Settings) -> String {
    let display = settings.profile(&app.id).name.unwrap_or_else(|| app.display_name.clone());
    format!("{}|{}", app.id, slug(&display))
}

fn search_slugs(catalogue: &[String], query: &str) -> Vec<IconSuggestion> {
    let query = slug(query);
    if query.len() < 2 || query.len() > 64 { return Vec::new(); }
    let mut matches = catalogue.iter()
        .filter(|candidate| candidate.contains(query.as_str()))
        .collect::<Vec<_>>();
    // Prefer the exact or leading name, but only after the user explicitly
    // searches. Fuzzy guesses must never be assigned automatically.
    let rank = |candidate: &str| {
        if candidate == query { 0 } else if candidate.starts_with(&query) { 1 } else { 2 }
    };
    matches.sort_by(|a, b| rank(a).cmp(&rank(b))
        .then_with(|| a.len().cmp(&b.len()))
        .then_with(|| a.cmp(b)));
    matches.into_iter().take(12).map(|candidate| IconSuggestion {
        name: candidate.replace('-', " "),
        url: format!("{IMAGE_BASE}{candidate}.png"),
    }).collect()
}

impl IconResolver {
    /// Query an already-downloaded public icon index entirely on-device.
    /// No individual application name or typed search is transmitted.
    pub fn search(&self, query: &str) -> Vec<IconSuggestion> {
        let Ok(guard) = self.shared.lock() else { return Vec::new(); };
        search_slugs(&guard.cache.png, query)
    }

    pub fn new() -> Self {
        let path = cache_path();
        let shared = Arc::new(Mutex::new(Shared {
            cache: load(path.as_ref()),
            refreshing: false,
            last_attempt: 0,
            error: None,
        }));
        let (tx, rx) = mpsc::channel::<()>();
        let thread_shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                let response = fetch_catalogue();
                let mut guard = match thread_shared.lock() {
                    Ok(guard) => guard,
                    Err(_) => continue,
                };
                match response {
                    Ok(png) => {
                        guard.cache.version = 1;
                        guard.cache.png = png;
                        guard.cache.fetched_at = epoch();
                        guard.cache.results.clear();
                        guard.error = None;
                        save(path.as_ref(), &guard.cache);
                    }
                    Err(error) => {
                        // Retain previous catalogue and resolved entries offline.
                        eprintln!("{error}");
                        guard.error = Some("Icon catalogue could not be refreshed. Using cached icons.".into());
                    }
                }
                guard.refreshing = false;
            }
        });
        Self { shared, refresh_tx: tx }
    }

    pub fn refresh(&self, force: bool) {
        let now = epoch();
        let Ok(mut guard) = self.shared.lock() else { return; };
        if guard.refreshing { return; }
        if !force {
            if !guard.cache.png.is_empty()
                && now.saturating_sub(guard.cache.fetched_at) < CATALOG_TTL { return; }
            if now.saturating_sub(guard.last_attempt) < RETRY_DELAY { return; }
        }
        guard.last_attempt = now;
        guard.refreshing = true;
        if self.refresh_tx.send(()).is_err() {
            guard.refreshing = false;
            guard.error = Some("Icon catalogue worker is unavailable".into());
        }
    }

    pub fn status(&self) -> CatalogueStatus {
        let guard = self.shared.lock().unwrap();
        CatalogueStatus {
            ready: !guard.cache.png.is_empty(),
            refreshing: guard.refreshing,
            matched_apps: guard.cache.results.values().filter(|url| url.is_some()).count(),
            last_updated: (guard.cache.fetched_at > 0).then_some(guard.cache.fetched_at),
            error: guard.error.clone(),
        }
    }

    pub fn resolve(&self, app: &ActiveApp, settings: &Settings) -> Option<String> {
        if !settings.online_icons || app.id == DESKTOP_PRESENCE_ID { return None; }
        let profile = settings.profile(&app.id);
        if let Some(custom) = profile.icon.as_deref() {
            if custom.eq_ignore_ascii_case("off") { return None; }
            if icons::valid_public_image_url(custom) { return Some(custom.trim().to_owned()); }
        }

        // Two curated exceptions are intentionally pinned: current Visual
        // Studio artwork is not present in the generic catalogue, and the
        // ChatGPT catalogue image is outdated. A user's URL wins above.
        if app.id.eq_ignore_ascii_case("devenv.exe")
            || app.id.eq_ignore_ascii_case("chatgpt.exe")
            || app.display_name.eq_ignore_ascii_case("ChatGPT")
        {
            return icons::image_for(app, settings);
        }

        self.refresh(false); // queues one asynchronous index download at most
        let key = result_key(app, settings);
        let Ok(mut guard) = self.shared.lock() else {
            return icons::image_for(app, settings);
        };
        if guard.cache.png.is_empty() {
            // Until the index arrives, use only existing explicitly known URLs.
            return icons::image_for(app, settings);
        }
        if let Some(cached) = guard.cache.results.get(&key) {
            return cached.clone().or_else(|| {
                // No guessed matches: a known, curated fallback is acceptable
                // only when no exact online index match was discovered.
                icons::image_for(app, settings)
            });
        }
        let found = match_catalogue(app, settings, &guard.cache.png);
        guard.cache.results.insert(key, found.clone());
        // Persist each distinct result once; no filesystem traffic on normal
        // subsequent foreground polls, and never write a window title/path.
        if guard.cache.results.len() <= 5_000 {
            save(cache_path().as_ref(), &guard.cache);
        }
        found.or_else(|| icons::image_for(app, settings))
    }
}

impl Default for IconResolver {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str, name: &str) -> ActiveApp {
        ActiveApp { id: id.into(), display_name: name.into(), started_unix_seconds: 0 }
    }
    #[test]
    fn user_initiated_catalogue_search_returns_bounded_name_based_choices() {
        let catalogue = vec!["visual-studio".into(), "visual-studio-code".into(),
            "unrelated".into(), "studio-one".into()];
        let choices = search_slugs(&catalogue, "visual studio");
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].name, "visual studio");
        assert!(choices[0].url.ends_with("/visual-studio.png"));
        assert!(search_slugs(&catalogue, "x").is_empty());
    }

    #[test]
    fn resolves_unknown_app_from_downloaded_catalogue_without_manual_mapping() {
        let settings = Settings::default();
        let known = vec!["antigravity".into(), "hades".into(), "whatsapp".into()];
        let found = match_catalogue(&app("antigravity.exe", "Antigravity"), &settings, &known);
        assert_eq!(found.as_deref(), Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/antigravity.png"));
    }
    #[test]
    fn installed_web_app_matches_name_not_opaque_browser_profile_identifier() {
        let settings = Settings::default();
        let known = vec!["my-product".into()];
        let found = match_catalogue(&app("webapp:chrome.userdata.default._crx_a", "My Product"), &settings, &known);
        assert_eq!(found.as_deref(), Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/my-product.png"));
    }
    #[test]
    fn never_fuzzily_guesses_an_unrelated_app_icon() {
        let settings = Settings::default();
        assert_eq!(match_catalogue(&app("app.exe", "Antigravity Editor"), &settings, &vec!["antigravity".into()]), None);
    }
    #[test]
    fn strips_generic_suffix_only_for_an_exact_catalogue_match() {
        let settings = Settings::default();
        assert_eq!(
            match_catalogue(&app("whatsapp.root.exe", "WhatsApp Desktop App"), &settings, &vec!["whatsapp".into()]).as_deref(),
            Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/whatsapp.png")
        );
    }
    #[test]
    fn rejects_unsafe_catalogue_slugs() {
        for input in ["../secret", "UPPER", "bad%name", "", "a", "x.jpg"] {
            assert!(!valid_slug(input));
        }
        assert!(valid_slug("visual-studio-code"));
    }
    #[test]
    fn existing_custom_icon_or_off_override_does_not_require_catalogue() {
        let resolver = IconResolver::new();
        let mut settings = Settings::default();
        settings.online_icons = true;
        settings.profiles.entry("app.exe".into()).or_default().icon = Some("off".into());
        assert_eq!(resolver.resolve(&app("app.exe", "App"), &settings), None);
        settings.profiles.entry("app.exe".into()).or_default().icon = Some("https://example.com/icon.png".into());
        assert_eq!(resolver.resolve(&app("app.exe", "App"), &settings).as_deref(), Some("https://example.com/icon.png"));
    }
}
