use appcord::config::{
    normalize_id, AppBehavior, CustomPresence, CustomPreset, CustomTimestampMode, PresenceMode,
    Settings, WebRemoteSettings,
};
use appcord::detector::{self, ForegroundApp, ForegroundObservation};
use appcord::discord_assets::{self, DiscordArtAsset};
use appcord::engine::{ActivityEngine, DESKTOP_PRESENCE_ID, SHELL_OVERLAY_ID};
use appcord::icon_discovery::{CatalogueStatus, IconResolver, IconSuggestion};
use appcord::icons;
use appcord::power;
use appcord::presence::{PresenceClient, CUSTOM_PRESENCE_ID};
use appcord::rules::{self, PresenceDecision};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;

mod web_remote;
use web_remote::WebRemoteControl;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behavior {
    Auto,
    Always,
    Disabled,
    Game,
    NativeRpc,
}

impl From<AppBehavior> for Behavior {
    fn from(b: AppBehavior) -> Self {
        match b {
            AppBehavior::Auto => Behavior::Auto,
            AppBehavior::Always => Behavior::Always,
            AppBehavior::Disabled => Behavior::Disabled,
            AppBehavior::Game => Behavior::Game,
            AppBehavior::NativeRpc => Behavior::NativeRpc,
        }
    }
}

impl From<Behavior> for AppBehavior {
    fn from(b: Behavior) -> Self {
        match b {
            Behavior::Auto => AppBehavior::Auto,
            Behavior::Always => AppBehavior::Always,
            Behavior::Disabled => AppBehavior::Disabled,
            Behavior::Game => AppBehavior::Game,
            Behavior::NativeRpc => AppBehavior::NativeRpc,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenApp {
    pub id: String,
    pub name: String,
    pub likely_game: bool,
    pub behavior: Behavior,
    pub decision: String,
    pub icon: Option<String>,
    pub icon_setting: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendSettings {
    pub enabled: bool,
    pub online_icons: bool,
    pub ignore_games: bool,
    pub ignore_native_rpc: bool,
    pub background_efficiency: bool,
    pub delay_seconds: u64,
    pub desktop_inactivity_seconds: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub connected: bool,
    pub published: bool,
    pub paused: bool,
    pub current_name: Option<String>,
    pub current_detail: String,
    pub current_icon: Option<String>,
    pub icon_catalogue: CatalogueStatus,
    pub mode: PresenceMode,
    pub custom_presence: CustomPresence,
    pub custom_presets: Vec<CustomPreset>,
    pub settings: FrontendSettings,
    pub apps: Vec<SeenApp>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub enabled: Option<bool>,
    pub online_icons: Option<bool>,
    pub ignore_games: Option<bool>,
    pub ignore_native_rpc: Option<bool>,
    pub background_efficiency: Option<bool>,
    pub delay_seconds: Option<u64>,
    pub desktop_inactivity_seconds: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct SeenRecord {
    pub id: String,
    pub display_name: String,
    pub likely_game: bool,
}

pub struct InnerState {
    pub settings: Settings,
    pub paused: bool,
    pub connected: bool,
    pub published: bool,
    pub current_name: Option<String>,
    pub current_detail: String,
    pub current_icon: Option<String>,
    pub seen_apps: HashMap<String, SeenRecord>,
    pub dashboard_active: bool,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Mutex<InnerState>>, pub Arc<IconResolver>);

// A quit request stops the presence worker and waits for it to clear only
// AppCord's own activity before closing the desktop application.
struct WorkerControl {
    running: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StartupStatus {
    available: bool,
    enabled: bool,
}

fn startup_status(app: &tauri::AppHandle) -> Result<StartupStatus, String> {
    // A debug build lives under target/; registering that transient path as a
    // login item breaks autostart after normal development cleanup.
    if cfg!(debug_assertions) || !cfg!(windows) {
        // Foreground detection is only implemented for Windows so far.
        return Ok(StartupStatus {
            available: false,
            enabled: false,
        });
    }
    let enabled = app.autolaunch().is_enabled().map_err(|e| e.to_string())?;
    Ok(StartupStatus {
        available: true,
        enabled,
    })
}

#[tauri::command]
fn get_startup_status(app: tauri::AppHandle) -> Result<StartupStatus, String> {
    startup_status(&app)
}

#[tauri::command]
fn set_startup_enabled(enabled: bool, app: tauri::AppHandle) -> Result<StartupStatus, String> {
    if cfg!(debug_assertions) || !cfg!(windows) {
        return Err("Launch at sign-in is available in the installed Windows release only.".into());
    }
    let manager = app.autolaunch();
    if enabled {
        manager.enable()
    } else {
        manager.disable()
    }
    .map_err(|e| e.to_string())?;
    startup_status(&app)
}

fn is_appcord(id: &str) -> bool {
    matches!(
        id.to_ascii_lowercase().as_str(),
        "appcord-desktop.exe" | "appcord.exe"
    )
}

fn format_decision(app: &ForegroundApp, settings: &Settings) -> &'static str {
    if !settings.is_visible(&app.id) {
        return "Excluded";
    }
    match rules::decision(app, settings) {
        PresenceDecision::Publish => "Active",
        PresenceDecision::IgnoreGame => "Ignored (Game)",
        PresenceDecision::IgnoreNativeRpc => "Ignored (Native RPC)",
        PresenceDecision::DisabledByUser
            if rules::is_system_utility(&app.id)
                && settings.profile(&app.id).behavior == AppBehavior::Auto =>
        {
            "Ignored (System)"
        }
        PresenceDecision::DisabledByUser => "Disabled",
    }
}

impl InnerState {
    pub fn to_snapshot(&self, icon_library: &IconResolver) -> Snapshot {
        let frontend_settings = FrontendSettings {
            enabled: self.settings.enabled,
            online_icons: self.settings.online_icons,
            ignore_games: self.settings.ignore_games,
            ignore_native_rpc: self.settings.ignore_native_rpc,
            background_efficiency: self.settings.background_efficiency,
            delay_seconds: (self.settings.debounce_ms / 1000).max(1),
            desktop_inactivity_seconds: (self.settings.desktop_inactivity_ms / 1000).clamp(5, 60),
        };

        let mut all_apps: BTreeMap<String, SeenApp> = BTreeMap::new();

        for record in self.seen_apps.values() {
            if is_appcord(&record.id) {
                continue;
            }
            let fg = ForegroundApp {
                id: record.id.clone(),
                display_name: record.display_name.clone(),
                likely_game: record.likely_game,
            };
            let profile = self.settings.profile(&record.id);
            let name = profile
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| record.display_name.clone());
            let behavior = Behavior::from(profile.behavior);
            let decision = format_decision(&fg, &self.settings).to_string();
            let dummy_active = appcord::engine::ActiveApp {
                id: record.id.clone(),
                display_name: name.clone(),
                started_unix_seconds: 0,
            };
            let icon = icon_library.resolve(&dummy_active, &self.settings);
            all_apps.insert(
                record.id.clone(),
                SeenApp {
                    id: record.id.clone(),
                    name,
                    likely_game: record.likely_game,
                    behavior,
                    decision,
                    icon,
                    icon_setting: profile.icon.clone(),
                },
            );
        }

        for (id, profile) in &self.settings.profiles {
            if is_appcord(id) {
                continue;
            }
            if !all_apps.contains_key(id) {
                let name = profile
                    .name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| id.clone());
                let fg = ForegroundApp {
                    id: id.clone(),
                    display_name: name.clone(),
                    likely_game: profile.behavior == AppBehavior::Game,
                };
                let decision = format_decision(&fg, &self.settings).to_string();
                let dummy_active = appcord::engine::ActiveApp {
                    id: id.clone(),
                    display_name: name.clone(),
                    started_unix_seconds: 0,
                };
                let icon = icon_library.resolve(&dummy_active, &self.settings);
                all_apps.insert(
                    id.clone(),
                    SeenApp {
                        id: id.clone(),
                        name,
                        likely_game: fg.likely_game,
                        behavior: Behavior::from(profile.behavior),
                        decision,
                        icon,
                        icon_setting: profile.icon.clone(),
                    },
                );
            }
        }

        for hidden_id in &self.settings.hidden {
            if is_appcord(hidden_id) {
                continue;
            }
            if !all_apps.contains_key(hidden_id) {
                all_apps.insert(
                    hidden_id.clone(),
                    SeenApp {
                        id: hidden_id.clone(),
                        name: hidden_id.clone(),
                        likely_game: false,
                        behavior: Behavior::Disabled,
                        decision: "Excluded".to_string(),
                        icon: None,
                        icon_setting: Some("off".to_owned()),
                    },
                );
            }
        }

        Snapshot {
            connected: self.connected,
            published: self.published,
            paused: self.paused,
            current_name: self.current_name.clone(),
            current_detail: self.current_detail.clone(),
            current_icon: if self.settings.online_icons
                || self.settings.presence_mode == PresenceMode::Custom
            {
                self.current_icon.clone()
            } else {
                None
            },
            icon_catalogue: icon_library.status(),
            mode: self.settings.presence_mode,
            custom_presence: self.settings.custom_presence.clone(),
            custom_presets: self.settings.custom_presets.clone(),
            settings: frontend_settings,
            apps: all_apps.into_values().collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WebRemoteStatus {
    enabled: bool,
    port: u16,
    remote_mode_enabled: bool,
    lan_mode_enabled: bool,
    auth_enabled: bool,
    selected_tailscale_address: Option<String>,
    selected_lan_address: Option<String>,
    running: bool,
    url: Option<String>,
    pairing_code: Option<String>,
    error: Option<String>,
}

fn web_remote_status(settings: &WebRemoteSettings, control: &WebRemoteControl) -> WebRemoteStatus {
    let local_addr = control.local_addr();
    WebRemoteStatus {
        enabled: settings.enabled,
        port: settings.port,
        remote_mode_enabled: settings.remote_mode_enabled,
        lan_mode_enabled: settings.lan_mode_enabled,
        auth_enabled: settings.auth_enabled,
        selected_tailscale_address: settings.selected_tailscale_address.clone(),
        selected_lan_address: settings.selected_lan_address.clone(),
        running: local_addr.is_some(),
        url: local_addr.map(|addr| format!("http://{addr}/")),
        pairing_code: control.pairing_code(),
        error: control.last_error(),
    }
}

#[tauri::command]
fn get_web_remote_status(
    state: State<AppState>,
    control: State<WebRemoteControl>,
) -> Result<WebRemoteStatus, String> {
    let inner = state.0.lock().map_err(|error| error.to_string())?;
    Ok(web_remote_status(&inner.settings.web_remote, &control))
}

#[tauri::command]
fn update_web_remote_settings(
    settings: WebRemoteSettings,
    state: State<AppState>,
    control: State<WebRemoteControl>,
) -> Result<WebRemoteStatus, String> {
    if settings.port == 0 {
        return Err("Local Web Remote port must be between 1 and 65535".to_owned());
    }
    if settings.remote_mode_enabled && settings.lan_mode_enabled {
        return Err("Choose either LAN or Tailscale access, not both".to_owned());
    }
    if (settings.remote_mode_enabled || settings.lan_mode_enabled) && !settings.auth_enabled {
        return Err("LAN and Tailscale access require session authentication".to_owned());
    }

    let (previous, mut candidate) = {
        let inner = state.0.lock().map_err(|error| error.to_string())?;
        (inner.settings.web_remote.clone(), inner.settings.clone())
    };
    candidate.web_remote = settings.clone();

    let shared_state = AppState(Arc::clone(&state.0), Arc::clone(&state.1));
    control.reconfigure(&previous, &settings, shared_state.clone())?;
    if let Err(error) = candidate.save() {
        let rollback = control
            .reconfigure(&settings, &previous, shared_state)
            .err();
        return Err(match rollback {
            Some(rollback) => format!("Could not save Local Web Remote settings: {error}. Previous listener also failed to restart: {rollback}"),
            None => format!("Could not save Local Web Remote settings: {error}"),
        });
    }

    let mut inner = state.0.lock().map_err(|error| error.to_string())?;
    inner.settings.web_remote = settings;
    Ok(web_remote_status(&inner.settings.web_remote, &control))
}

pub(crate) fn snapshot_service(state: &AppState) -> Result<Snapshot, String> {
    let inner = state.0.lock().map_err(|e| e.to_string())?;
    Ok(inner.to_snapshot(&state.1))
}

pub(crate) fn set_paused_service(state: &AppState, paused: bool) -> Result<Snapshot, String> {
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    inner.paused = paused;
    Ok(inner.to_snapshot(&state.1))
}

fn set_presence_mode_service_with<P>(
    state: &AppState,
    mode: PresenceMode,
    persist: P,
) -> Result<Snapshot, String>
where
    P: FnOnce(&Settings) -> Result<(), String>,
{
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let mut candidate = inner.settings.clone();
    candidate.presence_mode = mode;
    persist(&candidate)?;
    inner.settings = candidate;
    inner.paused = false;
    Ok(inner.to_snapshot(&state.1))
}

pub(crate) fn set_presence_mode_service(
    state: &AppState,
    mode: PresenceMode,
) -> Result<Snapshot, String> {
    set_presence_mode_service_with(state, mode, |settings| {
        settings.save().map_err(|e| e.to_string())
    })
}

fn save_custom_presence_service_with<P>(
    state: &AppState,
    presence: CustomPresence,
    persist: P,
) -> Result<Snapshot, String>
where
    P: FnOnce(&Settings) -> Result<(), String>,
{
    // Validate before taking the state lock so a rejected HTTP/Tauri payload
    // cannot partially mutate the running application state.
    let validated = validated_custom(presence)?;
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let mut candidate = inner.settings.clone();
    candidate.custom_presence = validated;
    candidate.presence_mode = PresenceMode::Custom;
    persist(&candidate)?;
    inner.settings = candidate;
    inner.paused = false;
    Ok(inner.to_snapshot(&state.1))
}

pub(crate) fn save_custom_presence_service(
    state: &AppState,
    presence: CustomPresence,
) -> Result<Snapshot, String> {
    save_custom_presence_service_with(state, presence, |settings| {
        settings.save().map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn get_snapshot(state: State<AppState>) -> Result<Snapshot, String> {
    snapshot_service(&state)
}

#[tauri::command]
fn update_settings(patch: SettingsPatch, state: State<AppState>) -> Result<Snapshot, String> {
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    if let Some(enabled) = patch.enabled {
        inner.settings.enabled = enabled;
    }
    if let Some(online_icons) = patch.online_icons {
        inner.settings.online_icons = online_icons;
        if online_icons {
            // Catalogue retrieval runs on its own thread, never in this IPC call.
            state.1.refresh(false);
        }
    }
    if let Some(ignore_games) = patch.ignore_games {
        inner.settings.ignore_games = ignore_games;
    }
    if let Some(ignore_native_rpc) = patch.ignore_native_rpc {
        inner.settings.ignore_native_rpc = ignore_native_rpc;
    }
    if let Some(background_efficiency) = patch.background_efficiency {
        inner.settings.background_efficiency = background_efficiency;
        if !inner.dashboard_active {
            let _ = power::set_background_efficiency(background_efficiency);
        }
    }
    if let Some(delay_seconds) = patch.delay_seconds {
        let clamped = delay_seconds.clamp(1, 15);
        inner.settings.debounce_ms = clamped * 1000;
    }
    if let Some(desktop_inactivity_seconds) = patch.desktop_inactivity_seconds {
        inner.settings.desktop_inactivity_ms = desktop_inactivity_seconds.clamp(5, 60) * 1000;
    }
    inner.settings.save().map_err(|e| e.to_string())?;
    Ok(inner.to_snapshot(&state.1))
}

#[tauri::command]
fn set_paused(paused: bool, state: State<AppState>) -> Result<Snapshot, String> {
    set_paused_service(&state, paused)
}

#[tauri::command]
fn set_app_name(id: String, name: String, state: State<AppState>) -> Result<Snapshot, String> {
    let id = normalize_id(&id);
    let name = name.trim();
    if name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("Application name must be 80 characters or fewer.".into());
    }
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    if id.is_empty()
        || is_appcord(&id)
        || (!inner.seen_apps.contains_key(&id) && !inner.settings.profiles.contains_key(&id))
    {
        return Err("Choose an application that AppCord has detected.".into());
    }
    inner.settings.profiles.entry(id).or_default().name = if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    };
    inner.settings.save().map_err(|e| e.to_string())?;
    Ok(inner.to_snapshot(&state.1))
}

#[tauri::command]
fn set_app_behavior(
    id: String,
    behavior: Behavior,
    state: State<AppState>,
) -> Result<Snapshot, String> {
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let normalized = normalize_id(&id);
    let app_behavior = AppBehavior::from(behavior);
    if app_behavior == AppBehavior::Auto {
        if let Some(profile) = inner.settings.profiles.get_mut(&normalized) {
            profile.behavior = AppBehavior::Auto;
        }
    } else {
        inner
            .settings
            .profiles
            .entry(normalized)
            .or_default()
            .behavior = app_behavior;
    }
    let _ = inner.settings.save();
    Ok(inner.to_snapshot(&state.1))
}

#[tauri::command]
async fn list_discord_art_assets(application_id: String) -> Result<Vec<DiscordArtAsset>, String> {
    // An explicit user action only. Never block the Tauri UI, and never send
    // application ID or private local activity data to third-party services.
    discord_assets::asset_application_id(&application_id)?;
    tauri::async_runtime::spawn_blocking(move || discord_assets::list_assets(&application_id))
        .await
        .map_err(|e| format!("Asset lookup worker failed ({e})."))?
}

#[tauri::command]
fn find_icon_candidates(
    query: String,
    state: State<AppState>,
) -> Result<Vec<IconSuggestion>, String> {
    let inner = state.0.lock().map_err(|e| e.to_string())?;
    if !inner.settings.online_icons {
        return Err("Enable automatic online icons under Appearance first.".into());
    }
    drop(inner);
    Ok(state.1.search(&query))
}

#[tauri::command]
fn set_app_icon(id: String, value: String, state: State<AppState>) -> Result<Snapshot, String> {
    let id = normalize_id(&id);
    if id.is_empty() || is_appcord(&id) {
        return Err("Choose a recognized application".to_owned());
    }
    let value = value.trim();
    if value != "auto" && value != "off" && !icons::valid_public_image_url(value) {
        return Err("Use Auto, Off, or a public HTTPS image URL".to_owned());
    }
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    inner.settings.profiles.entry(id).or_default().icon = if value == "auto" {
        None
    } else {
        Some(value.to_owned())
    };
    inner.settings.save().map_err(|e| e.to_string())?;
    Ok(inner.to_snapshot(&state.1))
}

#[tauri::command]
fn refresh_icon_catalogue(state: State<AppState>) -> Result<Snapshot, String> {
    let inner = state.0.lock().map_err(|e| e.to_string())?;
    if !inner.settings.online_icons {
        return Err("Enable online icons before refreshing their catalogue".to_owned());
    }
    state.1.refresh(true);
    Ok(inner.to_snapshot(&state.1))
}

fn valid_activity_link(value: &str) -> bool {
    // Links are passed to Discord, not fetched by AppCord. Reject local URLs,
    // credentials and control characters; HTTPS is intentional for beta.
    icons::valid_public_image_url(value)
        && value.len() <= 512
        && !value.chars().any(char::is_control)
}

fn valid_art(value: &str) -> bool {
    icons::valid_public_image_url(value)
        || (value.len() >= 2
            && value.len() <= 128
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
}

fn validate_custom_presence(value: &CustomPresence) -> Result<(), String> {
    let details = value.details.trim();
    if !(2..=128).contains(&details.chars().count()) {
        return Err("Activity details must be 2–128 characters.".into());
    }
    if value.state.chars().count() > 128 {
        return Err("Activity state must be 128 characters or fewer.".into());
    }
    if !(2..=128).contains(&value.activity_name.trim().chars().count()) {
        return Err("Activity name must be 2–128 characters.".into());
    }
    if let Some(id) = value.application_id.as_deref() {
        if !(17..=20).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_digit()) {
            return Err("Discord Application ID must contain 17–20 digits.".into());
        }
    }
    for url in [
        &value.details_url,
        &value.state_url,
        &value.large_url,
        &value.small_url,
    ]
    .into_iter()
    .flatten()
    {
        if !valid_activity_link(url) {
            return Err("Activity links must be public HTTPS URLs (up to 512 characters).".into());
        }
    }
    for image in [&value.icon, &value.small_icon].into_iter().flatten() {
        if image != "off" && !valid_art(image) {
            return Err(
                "Artwork must be a public HTTPS image URL or a registered Discord asset key."
                    .into(),
            );
        }
    }
    for hover in [&value.large_text, &value.small_text] {
        if hover.chars().count() > 128 {
            return Err("Artwork hover text must not exceed 128 characters.".into());
        }
    }
    match (value.party_current, value.party_max) {
        (None, None) => {}
        (Some(current), Some(max)) if current >= 1 && max <= 999 && current <= max => {}
        _ => return Err("Party size requires current and maximum counts from 1–999; current cannot exceed maximum.".into()),
    }
    if value.buttons.len() > 2 {
        return Err("Discord supports a maximum of two activity buttons.".into());
    }
    for button in &value.buttons {
        if !(1..=32).contains(&button.label.trim().chars().count())
            || !valid_activity_link(&button.url)
        {
            return Err("Each button needs a 1–32 character label and a public HTTPS URL.".into());
        }
    }
    if value.timestamp_mode == CustomTimestampMode::Custom {
        if value.custom_start_at.is_none() && value.custom_end_at.is_none() {
            return Err("Choose a custom start, end, or both.".into());
        }
        for value in [value.custom_start_at, value.custom_end_at]
            .into_iter()
            .flatten()
        {
            if !(946684800..=4102444800).contains(&value) {
                return Err("Custom timestamps must be between 2000 and 2100.".into());
            }
        }
        if matches!((value.custom_start_at, value.custom_end_at), (Some(a), Some(b)) if b <= a) {
            return Err("End time must be later than start time.".into());
        }
    }
    Ok(())
}

fn validated_custom(mut value: CustomPresence) -> Result<CustomPresence, String> {
    validate_custom_presence(&value)?;
    value.details = value.details.trim().to_owned();
    value.state = value.state.trim().to_owned();
    value.icon = value
        .icon
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    value.small_icon = value
        .small_icon
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    value.application_id = value
        .application_id
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    value.activity_name = value.activity_name.trim().to_owned();
    for link in [
        &mut value.details_url,
        &mut value.state_url,
        &mut value.large_url,
        &mut value.small_url,
    ] {
        *link = link
            .as_ref()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
    }
    for button in &mut value.buttons {
        button.label = button.label.trim().to_owned();
        button.url = button.url.trim().to_owned();
    }
    Ok(value)
}

fn validate_preset_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 40 {
        Err("Preset names must be 1–40 characters.".into())
    } else {
        Ok(trimmed)
    }
}

fn build_tray_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(
        app,
        "open",
        "Open AppCord",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "mode:automatic",
        "Automatic Presence",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "mode:custom",
        "Custom Presence",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "toggle_pause",
        "Pause / Resume",
        true,
        None::<&str>,
    )?)?;

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(inner) = state.0.lock() {
            if !inner.settings.custom_presets.is_empty() {
                let submenu = Submenu::new(app, "Saved presets", true)?;
                for (index, preset) in inner.settings.custom_presets.iter().enumerate() {
                    submenu.append(&MenuItem::with_id(
                        app,
                        format!("preset:{index}"),
                        &preset.name,
                        true,
                        None::<&str>,
                    )?)?;
                }
                menu.append(&submenu)?;
            }
        }
    }
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "Quit AppCord",
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

fn refresh_tray_menu(app: &tauri::AppHandle) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        match build_tray_menu(app) {
            Ok(menu) => {
                if let Err(e) = tray.set_menu(Some(menu)) {
                    eprintln!("Could not refresh AppCord tray menu: {e}");
                }
            }
            Err(e) => eprintln!("Could not rebuild AppCord tray menu: {e}"),
        }
    }
}

#[tauri::command]
fn set_presence_mode(mode: PresenceMode, state: State<AppState>) -> Result<Snapshot, String> {
    set_presence_mode_service(&state, mode)
}

#[tauri::command]
fn save_custom_presence(
    presence: CustomPresence,
    state: State<AppState>,
) -> Result<Snapshot, String> {
    save_custom_presence_service(&state, presence)
}

#[tauri::command]
fn save_custom_preset(
    name: String,
    state: State<AppState>,
    app: tauri::AppHandle,
) -> Result<Snapshot, String> {
    let name = validate_preset_name(&name)?.to_owned();
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let preset = inner.settings.custom_presence.clone();
    if let Some(existing) = inner
        .settings
        .custom_presets
        .iter_mut()
        .find(|item| item.name.eq_ignore_ascii_case(&name))
    {
        existing.name = name;
        existing.presence = preset;
    } else {
        if inner.settings.custom_presets.len() >= 12 {
            return Err(
                "AppCord supports up to 12 saved presets. Remove one to add another.".into(),
            );
        }
        inner.settings.custom_presets.push(CustomPreset {
            name,
            presence: preset,
        });
    }
    inner.settings.save().map_err(|e| e.to_string())?;
    let snapshot = inner.to_snapshot(&state.1);
    drop(inner);
    refresh_tray_menu(&app);
    Ok(snapshot)
}

#[tauri::command]
fn apply_custom_preset(name: String, state: State<AppState>) -> Result<Snapshot, String> {
    apply_custom_preset_service(&state, &name)
}

fn apply_custom_preset_service(state: &AppState, name: &str) -> Result<Snapshot, String> {
    let name = validate_preset_name(name)?;
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let preset = inner
        .settings
        .custom_presets
        .iter()
        .find(|preset| preset.name.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| "Preset not found.".to_owned())?
        .presence
        .clone();
    // Persist before committing shared in-memory state: an unsuccessful write
    // must not change the active presence or pause state.
    let mut settings = inner.settings.clone();
    settings.custom_presence = validated_custom(preset)?;
    settings.presence_mode = PresenceMode::Custom;
    settings.save().map_err(|e| e.to_string())?;
    inner.settings = settings;
    inner.paused = false;
    Ok(inner.to_snapshot(&state.1))
}

#[tauri::command]
fn delete_custom_preset(
    name: String,
    state: State<AppState>,
    app: tauri::AppHandle,
) -> Result<Snapshot, String> {
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    let previous = inner.settings.custom_presets.len();
    inner
        .settings
        .custom_presets
        .retain(|preset| !preset.name.eq_ignore_ascii_case(name.trim()));
    if inner.settings.custom_presets.len() == previous {
        return Err("Preset not found.".into());
    }
    // Deleting a preset does not overwrite the current active custom presence.
    inner.settings.save().map_err(|e| e.to_string())?;
    let snapshot = inner.to_snapshot(&state.1);
    drop(inner);
    refresh_tray_menu(&app);
    Ok(snapshot)
}

fn foreground_for_mode<F>(mode: PresenceMode, detect: F) -> ForegroundObservation
where
    F: FnOnce() -> ForegroundObservation,
{
    if mode == PresenceMode::Automatic {
        detect()
    } else {
        ForegroundObservation::Unavailable
    }
}

fn custom_session_start(
    custom: &CustomPresence,
    now_unix_seconds: i64,
    app_started_unix_seconds: i64,
    last_custom: &mut Option<CustomPresence>,
    session_started: &mut i64,
    update_started: &mut i64,
) -> i64 {
    if last_custom.is_none() {
        *session_started = now_unix_seconds;
    }
    if last_custom.as_ref() != Some(custom) {
        *update_started = now_unix_seconds;
        *last_custom = Some(custom.clone());
    }
    match custom.timestamp_mode {
        CustomTimestampMode::SinceUpdate => *update_started,
        CustomTimestampMode::SinceAppStart => app_started_unix_seconds,
        _ => *session_started,
    }
}

#[tauri::command]
fn hide_dashboard(window: tauri::WebviewWindow, state: State<AppState>) -> Result<(), String> {
    if let Ok(mut inner) = state.0.lock() {
        inner.dashboard_active = false;
        if inner.settings.background_efficiency {
            let _ = power::set_background_efficiency(true);
        }
    }
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_dashboard_active(active: bool, state: State<AppState>) -> Result<(), String> {
    let mut inner = state.0.lock().map_err(|e| e.to_string())?;
    inner.dashboard_active = active;
    if inner.settings.background_efficiency {
        let _ = power::set_background_efficiency(!active);
    }
    Ok(())
}

fn run_presence_worker(
    state_arc: Arc<Mutex<InnerState>>,
    icon_library: Arc<IconResolver>,
    running: Arc<AtomicBool>,
) {
    let initial_debounce = {
        let inner = state_arc.lock().unwrap();
        Duration::from_millis(inner.settings.debounce_ms.clamp(1000, 30_000))
    };
    let mut engine = ActivityEngine::new(initial_debounce);
    let app_id = {
        let inner = state_arc.lock().unwrap();
        inner.settings.discord_application_id.clone()
    };
    let mut presence = PresenceClient::new(&app_id);
    let app_started_unix_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let mut custom_started = 0i64;
    let mut custom_update_started = 0i64;
    let mut last_custom: Option<CustomPresence> = None;
    let mut active_discord_id = app_id.clone();
    const OVERLAY_RETENTION: Duration = Duration::from_secs(8);

    while running.load(Ordering::Acquire) {
        let (settings, paused, poll_ms) = {
            let Ok(inner) = state_arc.lock() else {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            (
                inner.settings.clone(),
                inner.paused,
                inner.settings.poll_ms.clamp(250, 5000),
            )
        };

        // Follow the Behavior slider immediately; the engine used to capture
        // the initial value only, so changing the UI had no runtime effect.
        engine.set_debounce(Duration::from_millis(
            settings.debounce_ms.clamp(1000, 30_000),
        ));

        let now = Instant::now();
        let unix_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        if paused || !settings.enabled {
            last_custom = None;
            presence.clear();
            if let Ok(mut inner) = state_arc.lock() {
                inner.connected = presence.is_connected();
                inner.published = presence.is_published();
                inner.current_name = None;
                inner.current_icon = None;
                inner.current_detail = if paused {
                    "Presence paused".to_owned()
                } else {
                    "Activity sharing disabled".to_owned()
                };
            }
            std::thread::sleep(Duration::from_millis(poll_ms));
            continue;
        }

        // Custom Presence is explicitly selected content, not a description of
        // the foreground process. Do not inspect or classify foreground windows
        // in this mode: shell UI, excluded apps, games and other RPC publishers
        // must not gate, clear, or restart the custom session.
        let observation = foreground_for_mode(settings.presence_mode, detector::observe_foreground);
        let foreground = match &observation {
            ForegroundObservation::App(app) => Some(app.clone()),
            _ => None,
        };

        if let Some(ref fg) = foreground {
            if !is_appcord(&fg.id) {
                if let Ok(mut inner) = state_arc.lock() {
                    inner.seen_apps.insert(
                        fg.id.clone(),
                        SeenRecord {
                            id: fg.id.clone(),
                            display_name: fg.display_name.clone(),
                            likely_game: fg.likely_game,
                        },
                    );
                }
            }
        }

        let is_discord = foreground.as_ref().is_some_and(|app| {
            matches!(
                app.id.as_str(),
                "discord.exe" | "discordptb.exe" | "discordcanary.exe"
            )
        });

        let is_self = foreground.as_ref().is_some_and(|app| is_appcord(&app.id));
        // An alternate ID must belong to a Discord Developer Portal app the
        // user controls. Reconnect before publishing under a different ID.
        let desired_discord_id = if settings.presence_mode == PresenceMode::Custom {
            settings
                .custom_presence
                .application_id
                .as_deref()
                .unwrap_or(&settings.discord_application_id)
        } else {
            &settings.discord_application_id
        };
        if active_discord_id != desired_discord_id {
            presence.shutdown();
            presence = PresenceClient::new(desired_discord_id);
            active_discord_id = desired_discord_id.to_owned();
        }
        let (selected, selected_icon) = if settings.presence_mode == PresenceMode::Custom {
            // Cancel the automatic-mode activity and its previous application's
            // timestamp. The virtual custom activity never inherits its identity.
            engine.clear();
            let session_start = custom_session_start(
                &settings.custom_presence,
                unix_seconds,
                app_started_unix_seconds,
                &mut last_custom,
                &mut custom_started,
                &mut custom_update_started,
            );
            let virtual_app = appcord::engine::ActiveApp {
                id: CUSTOM_PRESENCE_ID.to_owned(),
                display_name: "Custom presence".to_owned(),
                started_unix_seconds: session_start,
            };
            // Discord accepts uploaded asset keys as well as public HTTPS URLs.
            // Never mistake a local path or arbitrary text for a usable key.
            let icon = settings
                .custom_presence
                .icon
                .as_deref()
                .filter(|value| *value != "off" && valid_art(value))
                .map(str::to_owned);
            (Some(virtual_app), icon)
        } else {
            last_custom = None;
            let selected = if is_discord || is_self {
                Some(engine.show_desktop(unix_seconds))
            } else {
                match observation {
                    ForegroundObservation::InteractiveNoWindow => engine.retain_for_desktop(
                        now,
                        unix_seconds,
                        Duration::from_millis(settings.desktop_inactivity_ms.clamp(5_000, 60_000)),
                    ),
                    ForegroundObservation::TransientUnreadable
                    | ForegroundObservation::Unavailable => engine.clear(),
                    ForegroundObservation::App(app) if app.id == DESKTOP_PRESENCE_ID => engine
                        .retain_for_desktop(
                            now,
                            unix_seconds,
                            Duration::from_millis(
                                settings.desktop_inactivity_ms.clamp(5_000, 60_000),
                            ),
                        ),
                    ForegroundObservation::App(app) => {
                        // Explicit exclusions are privacy boundaries and clear
                        // immediately, even when the HWND is a shell overlay.
                        if !settings.is_visible(&app.id)
                            || settings.profile(&app.id).behavior == AppBehavior::Disabled
                        {
                            engine.clear()
                        } else if app.id == SHELL_OVERLAY_ID
                            || rules::is_transient_windows_shell_overlay(&app.id)
                        {
                            engine.retain_for_overlay(now, unix_seconds, OVERLAY_RETENTION)
                        } else {
                            match rules::decision(&app, &settings) {
                                PresenceDecision::Publish => {
                                    engine.observe(Some(app), now, unix_seconds)
                                }
                                PresenceDecision::IgnoreGame
                                | PresenceDecision::IgnoreNativeRpc
                                | PresenceDecision::DisabledByUser => engine.clear(),
                            }
                        }
                    }
                }
            };
            let icon = selected
                .as_ref()
                .and_then(|app| icon_library.resolve(app, &settings));
            (selected, icon)
        };

        presence.sync_with_icon(selected.as_ref(), &settings, now, selected_icon.as_deref());

        if let Ok(mut inner) = state_arc.lock() {
            inner.connected = presence.is_connected();
            inner.published = presence.is_published();
            if let Some(ref active) = selected {
                if active.id == CUSTOM_PRESENCE_ID {
                    inner.current_name = None;
                    inner.current_icon = selected_icon.clone();
                    inner.current_detail = settings.custom_presence.details.clone();
                } else if active.id == DESKTOP_PRESENCE_ID {
                    inner.current_name = None;
                    inner.current_icon = None;
                    inner.current_detail = "Active on Desktop".to_owned();
                } else {
                    let profile = settings.profile(&active.id);
                    let label = profile
                        .name
                        .as_deref()
                        .filter(|val| !val.trim().is_empty())
                        .unwrap_or(&active.display_name);
                    inner.current_name = Some(label.to_owned());
                    inner.current_detail = format!("Using {label}");
                    inner.current_icon = selected_icon.clone();
                }
            } else {
                inner.current_name = None;
                inner.current_icon = None;
                inner.current_detail = if settings.presence_mode == PresenceMode::Custom {
                    "Not sharing for this application".to_owned()
                } else {
                    "Active on Desktop".to_owned()
                };
            }
        }

        std::thread::sleep(Duration::from_millis(poll_ms));
    }
    // Do not clear any other application's RPC; this IPC client can only
    // clear AppCord's own published activity.
    presence.shutdown();
}

pub fn run() {
    let settings = Settings::load().unwrap_or_default();
    let online_icons_enabled_at_start = settings.online_icons;
    let initial_state = InnerState {
        settings,
        paused: false,
        connected: false,
        published: false,
        current_name: None,
        current_detail: "Active on Desktop".to_owned(),
        current_icon: None,
        seen_apps: HashMap::new(),
        dashboard_active: true,
    };
    let state_arc = Arc::new(Mutex::new(initial_state));
    let icon_library = Arc::new(IconResolver::new());
    if online_icons_enabled_at_start {
        // Even a fresh dashboard with no previously seen apps downloads the
        // shared catalogue once after opting in; the worker remains responsive.
        icon_library.refresh(false);
    }
    let running = Arc::new(AtomicBool::new(true));

    tauri::Builder::default()
        // Must be registered first so a second launch cannot start a second
        // Discord IPC worker. Opening the app again restores the dashboard.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|arg| arg == "--hidden") {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .manage(WorkerControl {
            running,
            thread: Mutex::new(None),
        })
        .manage(WebRemoteControl::default())
        .manage(AppState(state_arc, icon_library))
        .setup(|app| {
            let hidden_launch = std::env::args().any(|arg| arg == "--hidden");
            // Start only after single-instance has accepted this process.
            // A duplicate must never briefly publish its own presence.
            if let (Some(state), Some(worker)) = (
                app.try_state::<AppState>(),
                app.try_state::<WorkerControl>(),
            ) {
                let worker_state = Arc::clone(&state.0);
                let worker_icons = Arc::clone(&state.1);
                let running = Arc::clone(&worker.running);
                let handle = thread::spawn(move || {
                    run_presence_worker(worker_state, worker_icons, running);
                });
                *worker.thread.lock().map_err(|e| e.to_string())? = Some(handle);
            }
            if let (Some(state), Some(web_remote)) = (
                app.try_state::<AppState>(),
                app.try_state::<WebRemoteControl>(),
            ) {
                let settings = state
                    .0
                    .lock()
                    .map_err(|error| error.to_string())?
                    .settings
                    .web_remote
                    .clone();
                if let Err(error) = web_remote.start_if_enabled(
                    &settings,
                    AppState(Arc::clone(&state.0), Arc::clone(&state.1)),
                ) {
                    // The desktop app and Discord presence remain useful when an
                    // optional persisted listener cannot bind after a network or
                    // port change. Surface the recoverable failure in status.
                    eprintln!("Local Web Remote did not start: {error}");
                }
            }
            if hidden_launch {
                if let Some(window) = app.get_webview_window("main") {
                    window.hide()?;
                }
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(mut inner) = state.0.lock() {
                        inner.dashboard_active = false;
                        if inner.settings.background_efficiency {
                            let _ = power::set_background_efficiency(true);
                        }
                    }
                }
            }
            let menu = build_tray_menu(app.handle())?;

            if let Some(icon) = app.default_window_icon() {
                let _tray = TrayIconBuilder::with_id("main-tray")
                    .icon(icon.clone())
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .tooltip("AppCord — Your desktop activity, on Discord")
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "open" => {
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.unminimize();
                                let _ = window.set_focus();
                            }
                        }
                        "toggle_pause" => {
                            if let Some(state) = app.try_state::<AppState>() {
                                if let Ok(mut inner) = state.0.lock() {
                                    if inner.settings.enabled {
                                        inner.paused = !inner.paused;
                                    }
                                }
                            }
                        }
                        "mode:automatic" | "mode:custom" => {
                            if let Some(state) = app.try_state::<AppState>() {
                                if let Ok(mut inner) = state.0.lock() {
                                    inner.settings.presence_mode =
                                        if event.id.as_ref() == "mode:custom" {
                                            PresenceMode::Custom
                                        } else {
                                            PresenceMode::Automatic
                                        };
                                    inner.paused = false;
                                    if let Err(e) = inner.settings.save() {
                                        eprintln!("Could not save AppCord mode: {e}");
                                    }
                                }
                            }
                        }
                        "quit" => {
                            if let Some(web_remote) = app.try_state::<WebRemoteControl>() {
                                web_remote.stop();
                            }
                            if let Some(worker) = app.try_state::<WorkerControl>() {
                                worker.running.store(false, Ordering::Release);
                                if let Ok(mut handle) = worker.thread.lock() {
                                    if let Some(handle) = handle.take() {
                                        let app_handle = app.clone();
                                        // Joining off the UI thread keeps the tray responsive.
                                        thread::spawn(move || {
                                            let _ = handle.join();
                                            app_handle.exit(0);
                                        });
                                        return;
                                    }
                                }
                            }
                            app.exit(0);
                        }
                        id if id.starts_with("preset:") => {
                            let index = id.trim_start_matches("preset:").parse::<usize>();
                            if let (Ok(index), Some(state)) = (index, app.try_state::<AppState>()) {
                                if let Ok(mut inner) = state.0.lock() {
                                    if let Some(preset) =
                                        inner.settings.custom_presets.get(index).cloned()
                                    {
                                        inner.settings.custom_presence = preset.presence;
                                        inner.settings.presence_mode = PresenceMode::Custom;
                                        inner.paused = false;
                                        if let Err(e) = inner.settings.save() {
                                            eprintln!(
                                                "Could not save AppCord preset selection: {e}"
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            let app = tray.app_handle();
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.unminimize();
                                let _ = window.set_focus();
                            }
                        }
                    })
                    .build(app)?;
            }

            // Window is created invisible: only an intentional manual launch
            // opens it, so Windows sign-in never flashes or steals focus.
            if !hidden_launch {
                if let Some(window) = app.get_webview_window("main") {
                    window.show()?;
                    window.set_focus()?;
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                if let Some(state) = window.try_state::<AppState>() {
                    if let Ok(mut inner) = state.0.lock() {
                        inner.dashboard_active = false;
                        if inner.settings.background_efficiency {
                            let _ = power::set_background_efficiency(true);
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            update_settings,
            set_paused,
            set_app_behavior,
            set_app_name,
            set_app_icon,
            find_icon_candidates,
            list_discord_art_assets,
            refresh_icon_catalogue,
            hide_dashboard,
            set_dashboard_active,
            get_startup_status,
            set_startup_enabled,
            get_web_remote_status,
            update_web_remote_settings,
            set_presence_mode,
            save_custom_presence,
            save_custom_preset,
            apply_custom_preset,
            delete_custom_preset,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AppCord desktop application");
}

#[cfg(test)]
mod custom_presence_tests {
    use super::*;

    fn test_state() -> AppState {
        AppState(
            Arc::new(Mutex::new(InnerState {
                settings: Settings::default(),
                paused: true,
                connected: true,
                published: false,
                current_name: Some("Visual Studio Code".to_owned()),
                current_detail: "Using Visual Studio Code".to_owned(),
                current_icon: None,
                seen_apps: HashMap::new(),
                dashboard_active: true,
            })),
            Arc::new(IconResolver::new()),
        )
    }

    fn app(id: &str, game: bool) -> ForegroundApp {
        ForegroundApp {
            id: id.to_owned(),
            display_name: id.to_owned(),
            likely_game: game,
        }
    }

    #[test]
    fn automatic_mode_keeps_its_foreground_exclusion_rules() {
        let settings = Settings::default();
        for id in ["searchhost.exe", "startmenuexperiencehost.exe"] {
            assert!(!rules::should_publish(&app(id, false), &settings), "{id}");
        }
        assert!(rules::should_publish(
            &app("explorer.exe", false),
            &settings
        ));
        assert!(!rules::should_publish(
            &app("smoothtube.exe", false),
            &settings
        ));
        assert!(!rules::should_publish(&app("game.exe", true), &settings));
    }

    #[test]
    fn custom_mode_never_calls_foreground_detection() {
        for _ in 0..120 {
            let observation = foreground_for_mode(PresenceMode::Custom, || {
                panic!("Custom Presence must not inspect the foreground window")
            });
            assert_eq!(observation, ForegroundObservation::Unavailable);
        }
    }

    #[test]
    fn automatic_mode_still_observes_foreground_apps() {
        let detected = app("notepad.exe", false);
        assert_eq!(
            foreground_for_mode(PresenceMode::Automatic, || ForegroundObservation::App(
                detected.clone()
            )),
            ForegroundObservation::App(detected)
        );
    }

    #[test]
    fn sustained_custom_polls_keep_the_session_timestamp_stable() {
        let custom = CustomPresence::default();
        let mut last_custom = None;
        let mut session_started = 0;
        let mut update_started = 0;
        for second in 0..120 {
            let timestamp = custom_session_start(
                &custom,
                1_790_000_000 + second,
                1_789_999_000,
                &mut last_custom,
                &mut session_started,
                &mut update_started,
            );
            assert_eq!(timestamp, 1_790_000_000);
        }
    }

    #[test]
    fn foreground_rules_cannot_restart_a_custom_session() {
        let mut settings = Settings::default();
        settings.hidden.insert("private.exe".into());
        settings
            .profiles
            .entry("disabled.exe".into())
            .or_default()
            .behavior = AppBehavior::Disabled;
        let foregrounds = [
            app("explorer.exe", false),
            app("private.exe", false),
            app("disabled.exe", false),
            app("game.exe", true),
            app("smoothtube.exe", false),
        ];
        let mut last_custom = None;
        let mut session_started = 0;
        let mut update_started = 0;
        for (index, foreground) in foregrounds.iter().enumerate() {
            // The foreground identity is deliberately irrelevant here. These
            // values cover system, hidden, Disabled, game, and native-RPC apps.
            let _automatic_decision = rules::decision(foreground, &settings);
            let timestamp = custom_session_start(
                &settings.custom_presence,
                1_790_000_000 + index as i64,
                1_789_999_000,
                &mut last_custom,
                &mut session_started,
                &mut update_started,
            );
            assert_eq!(timestamp, 1_790_000_000);
        }
    }

    #[test]
    fn validates_full_rpc_controls_and_limits() {
        let mut presence = CustomPresence::default();
        presence.application_id = Some("1551866341076762774".to_owned());
        presence.activity_name = "AppCord".into();
        presence.party_current = Some(2);
        presence.party_max = Some(4);
        presence.details_url = Some("https://example.com/details".into());
        presence.small_icon = Some("small_asset".into());
        presence.buttons = vec![
            appcord::config::CustomButton {
                label: "More info".into(),
                url: "https://example.com".into(),
            },
            appcord::config::CustomButton {
                label: "Join".into(),
                url: "https://example.com/join".into(),
            },
        ];
        presence.timestamp_mode = CustomTimestampMode::Custom;
        presence.custom_start_at = Some(1790000000);
        presence.custom_end_at = Some(1790003600);
        assert!(validate_custom_presence(&presence).is_ok());

        presence.party_current = Some(5);
        assert!(validate_custom_presence(&presence).is_err());
        presence.party_current = Some(2);
        presence
            .buttons
            .push(appcord::config::CustomButton::default());
        assert!(validate_custom_presence(&presence).is_err());
        presence.buttons.pop();
        presence.buttons[0].url = "http://127.0.0.1/private".into();
        assert!(validate_custom_presence(&presence).is_err());
        presence.buttons[0].url = "https://example.com".into();
        presence.custom_end_at = Some(1789999999);
        assert!(validate_custom_presence(&presence).is_err());
        presence.custom_end_at = Some(1790003600);
        presence.application_id = Some("not-a-discord-id".into());
        assert!(validate_custom_presence(&presence).is_err());
    }

    #[test]
    fn custom_text_and_artwork_are_validated_before_saving() {
        assert!(validate_custom_presence(&CustomPresence::default()).is_ok());
        let mut custom = CustomPresence::default();
        custom.details = " ".into();
        assert!(validate_custom_presence(&custom).is_err());
        custom.details = "Creating something".into();
        custom.icon = Some("file:///private/icon.png".into());
        assert!(validate_custom_presence(&custom).is_err());
        custom.icon = Some("https://example.com/icon.png".into());
        assert!(validate_custom_presence(&custom).is_ok());
        custom.icon = Some("off".into());
        assert!(validate_custom_presence(&custom).is_ok());
        assert!(validate_preset_name("  Music  ").is_ok());
        assert!(validate_preset_name("  ").is_err());
    }

    #[test]
    fn shared_snapshot_and_pause_services_use_the_running_state() {
        let state = test_state();

        let initial = snapshot_service(&state).expect("snapshot");
        assert!(initial.connected);
        assert!(initial.paused);
        assert_eq!(initial.current_name.as_deref(), Some("Visual Studio Code"));

        let resumed = set_paused_service(&state, false).expect("resume");
        assert!(!resumed.paused);
        assert!(
            !snapshot_service(&state)
                .expect("snapshot after resume")
                .paused
        );
    }

    #[test]
    fn shared_mode_service_matches_desktop_semantics() {
        let state = test_state();

        let snapshot = set_presence_mode_service_with(&state, PresenceMode::Custom, |_| Ok(()))
            .expect("switch mode");

        assert_eq!(snapshot.mode, PresenceMode::Custom);
        assert!(!snapshot.paused);
        let inner = state.0.lock().expect("state lock");
        assert_eq!(inner.settings.presence_mode, PresenceMode::Custom);
        assert!(!inner.paused);
    }

    #[test]
    fn shared_mode_service_does_not_mutate_state_when_persistence_fails() {
        let state = test_state();
        let before = snapshot_service(&state).expect("snapshot before failed save");

        let error = set_presence_mode_service_with(&state, PresenceMode::Custom, |_| {
            Err("simulated settings write failure".to_owned())
        })
        .expect_err("failed persistence must be reported");

        assert!(error.contains("simulated settings write failure"));
        let after = snapshot_service(&state).expect("snapshot after failed save");
        assert_eq!(after.mode, before.mode);
        assert_eq!(after.paused, before.paused);
    }

    #[test]
    fn shared_custom_service_validates_before_mutating_state() {
        let state = test_state();
        let before = {
            let inner = state.0.lock().expect("state lock");
            (
                inner.settings.custom_presence.clone(),
                inner.settings.presence_mode,
                inner.paused,
            )
        };
        let mut invalid = CustomPresence::default();
        invalid.details = " ".to_owned();

        let error = save_custom_presence_service_with(&state, invalid, |_| {
            panic!("invalid presence must not reach persistence")
        })
        .expect_err("invalid custom presence");

        assert!(error.contains("Activity details"));
        let inner = state.0.lock().expect("state lock");
        assert_eq!(inner.settings.custom_presence, before.0);
        assert_eq!(inner.settings.presence_mode, before.1);
        assert_eq!(inner.paused, before.2);
    }

    #[test]
    fn shared_custom_service_applies_validated_presence_atomically() {
        let state = test_state();
        let mut presence = CustomPresence::default();
        presence.details = "  Building AppCord  ".to_owned();
        presence.state = "  Local web remote  ".to_owned();

        let snapshot = save_custom_presence_service_with(&state, presence, |_| Ok(()))
            .expect("save custom presence");

        assert_eq!(snapshot.mode, PresenceMode::Custom);
        assert!(!snapshot.paused);
        assert_eq!(snapshot.custom_presence.details, "Building AppCord");
        assert_eq!(snapshot.custom_presence.state, "Local web remote");
    }

    #[test]
    fn shared_custom_service_does_not_mutate_state_when_persistence_fails() {
        let state = test_state();
        let before = snapshot_service(&state).expect("snapshot before failed save");
        let mut presence = CustomPresence::default();
        presence.details = "A valid but unsaved presence".to_owned();

        let error = save_custom_presence_service_with(&state, presence, |_| {
            Err("simulated settings write failure".to_owned())
        })
        .expect_err("failed persistence must be reported");

        assert!(error.contains("simulated settings write failure"));
        let after = snapshot_service(&state).expect("snapshot after failed save");
        assert_eq!(after.mode, before.mode);
        assert_eq!(after.paused, before.paused);
        assert_eq!(after.custom_presence, before.custom_presence);
    }
}
