use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let from: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

pub const DISCORD_APPLICATION_ID: &str = "1551866341076762774";
const SETTINGS_SCHEMA_VERSION: u32 = 7;

fn legacy_schema_version() -> u32 {
    1
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppBehavior {
    #[default]
    Auto,
    Always,
    Disabled,
    Game,
    NativeRpc,
}

/// The title of the Discord activity remains AppCord in both modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceMode {
    #[default]
    Automatic,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomActivityType {
    #[default]
    Playing,
    Listening,
    Watching,
    Competing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomDisplayType {
    #[default]
    Name,
    State,
    Details,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomTimestampMode {
    #[default]
    Off,
    SinceSession,
    SinceConnection,
    SinceAppStart,
    SinceUpdate,
    Custom,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomButton {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomPresence {
    pub details: String,
    pub state: String,
    /// A public HTTPS image URL, or "off" to use the AppCord artwork.
    pub icon: Option<String>,
    pub show_timer: bool,
    pub application_id: Option<String>,
    pub activity_name: String,
    pub activity_type: CustomActivityType,
    pub display_type: CustomDisplayType,
    pub details_url: Option<String>,
    pub state_url: Option<String>,
    pub large_text: String,
    pub large_url: Option<String>,
    pub small_icon: Option<String>,
    pub small_text: String,
    pub small_url: Option<String>,
    pub party_current: Option<u32>,
    pub party_max: Option<u32>,
    pub timestamp_mode: CustomTimestampMode,
    pub custom_start_at: Option<i64>,
    pub custom_end_at: Option<i64>,
    pub buttons: Vec<CustomButton>,
}

impl Default for CustomPresence {
    fn default() -> Self {
        Self {
            details: "More of you, online.".to_owned(),
            state: "Active on desktop".to_owned(),
            icon: None,
            show_timer: false,
            application_id: None,
            activity_name: "AppCord".into(),
            activity_type: CustomActivityType::Playing,
            display_type: CustomDisplayType::Name,
            details_url: None,
            state_url: None,
            large_text: String::new(),
            large_url: None,
            small_icon: None,
            small_text: String::new(),
            small_url: None,
            party_current: None,
            party_max: None,
            timestamp_mode: CustomTimestampMode::Off,
            custom_start_at: None,
            custom_end_at: None,
            buttons: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomPreset {
    pub name: String,
    pub presence: CustomPresence,
}

impl Default for CustomPreset {
    fn default() -> Self {
        Self {
            name: String::new(),
            presence: CustomPresence::default(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppProfile {
    pub name: Option<String>,
    pub state: Option<String>,
    /// Optional HTTPS image URL or the literal string "off".
    pub icon: Option<String>,
    /// Per-app override for global game/native-RPC rules.
    pub behavior: AppBehavior,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WebRemoteSettings {
    /// The local web listener is opt-in and remains disabled after migration.
    pub enabled: bool,
    /// The loopback listener port. Remote-mode binding is implemented separately.
    pub port: u16,
    /// Bind only to a detected Tailscale interface address when explicitly enabled.
    pub remote_mode_enabled: bool,
    /// Bind only to a detected private LAN address when explicitly enabled.
    pub lan_mode_enabled: bool,
    /// Remote mode cannot start unless session authentication remains enabled.
    pub auth_enabled: bool,
    /// Optional address pin. It must still be present on the Tailscale interface.
    pub selected_tailscale_address: Option<String>,
    /// Optional private LAN address pin. It must still be present on a LAN interface.
    pub selected_lan_address: Option<String>,
}

impl Default for WebRemoteSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 37_421,
            remote_mode_enabled: false,
            lan_mode_enabled: false,
            auth_enabled: true,
            selected_tailscale_address: None,
            selected_lan_address: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "legacy_schema_version")]
    pub schema_version: u32,
    pub enabled: bool,
    pub hidden: BTreeSet<String>,
    pub profiles: BTreeMap<String, AppProfile>,
    pub debounce_ms: u64,
    /// How long Automatic mode retains the previous app after Desktop/Win+D.
    pub desktop_inactivity_ms: u64,
    pub poll_ms: u64,
    /// Online app icons must be explicitly enabled; public image requests can reveal app names.
    pub online_icons: bool,
    /// Games are suppressed by default so their own Rich Presence can take over.
    pub ignore_games: bool,
    /// Known apps with their own Rich Presence are suppressed by default.
    pub ignore_native_rpc: bool,
    /// Lower the background worker QoS when the dashboard is hidden where supported.
    pub background_efficiency: bool,
    pub presence_mode: PresenceMode,
    pub custom_presence: CustomPresence,
    pub custom_presets: Vec<CustomPreset>,
    pub discord_application_id: String,
    pub web_remote: WebRemoteSettings,
}

impl Default for Settings {
    fn default() -> Self {
        let hidden = [
            "appcord.exe",
            "discord.exe",
            "discordptb.exe",
            "discordcanary.exe",
            "lockapp.exe",
            "logonui.exe",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            enabled: false,
            hidden,
            profiles: BTreeMap::new(),
            debounce_ms: 5000,
            desktop_inactivity_ms: 15_000,
            poll_ms: 800,
            online_icons: false,
            ignore_games: true,
            ignore_native_rpc: true,
            background_efficiency: true,
            presence_mode: PresenceMode::Automatic,
            custom_presence: CustomPresence::default(),
            custom_presets: Vec::new(),
            discord_application_id: DISCORD_APPLICATION_ID.to_owned(),
            web_remote: WebRemoteSettings::default(),
        }
    }
}

impl Settings {
    pub fn path() -> io::Result<PathBuf> {
        #[cfg(windows)]
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from);
        #[cfg(not(windows))]
        let base = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"));

        let base = base.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "No user configuration directory found",
            )
        })?;
        Ok(base.join("AppCord").join("config.json"))
    }

    pub fn load() -> io::Result<Self> {
        Self::load_from(&Self::path()?)
    }

    fn load_from(path: &Path) -> io::Result<Self> {
        fn decode(path: &Path) -> io::Result<Settings> {
            let data = fs::read(path)?;
            let mut settings: Settings = serde_json::from_slice(&data)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            settings.migrate();
            Ok(settings)
        }
        match decode(path) {
            Ok(settings) => Ok(settings),
            Err(primary_error) => match decode(&path.with_extension("json.bak")) {
                Ok(recovered) => {
                    eprintln!("AppCord: recovering saved settings from backup after primary read error: {primary_error}");
                    Ok(recovered)
                }
                Err(_) if primary_error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
                Err(_) => Err(primary_error),
            },
        }
    }
    fn migrate(&mut self) {
        if self.schema_version < 4 {
            // The original 0.1 prototype wrote 1500ms as its default.
            // Move historical installations to the selected 5s default
            // without overwriting other user-configured delays.
            if self.debounce_ms == 1500 || self.debounce_ms == 3000 {
                self.debounce_ms = 5000;
            }
            if self.desktop_inactivity_ms == 0 {
                self.desktop_inactivity_ms = 15_000;
            }
        }
        if self.schema_version < SETTINGS_SCHEMA_VERSION {
            self.schema_version = SETTINGS_SCHEMA_VERSION;
        }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::path()?)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().expect("configuration has parent"))?;
        let serialized = serde_json::to_vec_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = path.with_extension(format!("json.tmp.{}.{}", std::process::id(), nonce));
        let backup = path.with_extension("json.bak");
        let result = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&serialized)?;
            file.sync_all()?;
            drop(file);
            // Never back up a corrupt primary: recovery must preserve the
            // last known good preferences, presets and consent state.
            if let Ok(previous) = fs::read(path) {
                if serde_json::from_slice::<Settings>(&previous).is_ok() {
                    let backup_temp = path.with_extension(format!("json.bak.tmp.{nonce}"));
                    let backup_result = (|| -> io::Result<()> {
                        fs::write(&backup_temp, previous)?;
                        OpenOptions::new().write(true).open(&backup_temp)?.sync_all()?;
                        replace_file(&backup_temp, &backup)
                    })();
                    if backup_result.is_err() {
                        let _ = fs::remove_file(&backup_temp);
                    }
                    backup_result?;
                }
            }
            // Same-directory rename replaces the destination atomically. A
            // failed replacement retains the previous primary and backup.
            replace_file(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
    pub fn profile(&self, id: &str) -> AppProfile {
        self.profiles.get(id).cloned().unwrap_or_default()
    }

    pub fn is_visible(&self, id: &str) -> bool {
        // If the browser itself is excluded, do not reveal its installed web
        // apps via a more specific identity. Individual PWAs can also be hidden.
        if id.starts_with("webapp:chrome.") && self.hidden.contains("chrome.exe") {
            return false;
        }
        !self.hidden.contains(id)
    }
}

/// Windows MVP identity: lowercase executable filename. No user paths are retained.
pub fn normalize_id(input: &str) -> String {
    input
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(input)
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_settings_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir()
            .join(format!(
                "appcord-settings-{label}-{}-{nonce}",
                std::process::id()
            ))
            .join("config.json")
    }

    #[test]
    fn repeated_saves_and_corruption_restore_last_good_preferences() {
        let path = temp_settings_path("recovery");
        let mut initial = Settings::default();
        initial.enabled = true;
        initial.custom_presence.details = "Saved custom details".into();
        initial.save_to(&path).unwrap();

        let mut newer = initial.clone();
        newer.enabled = false;
        newer.custom_presence.details = "Later custom details".into();
        newer.save_to(&path).unwrap();
        assert!(!Settings::load_from(&path).unwrap().enabled);

        fs::write(&path, b"{truncated json").unwrap();
        let recovered = Settings::load_from(&path).unwrap();
        assert!(recovered.enabled);
        assert_eq!(recovered.custom_presence.details, "Saved custom details");

        recovered.save_to(&path).unwrap();
        assert_eq!(
            Settings::load_from(&path).unwrap().custom_presence.details,
            "Saved custom details"
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn unrecoverable_corrupt_settings_fail_instead_of_permitting_bad_data() {
        let path = temp_settings_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{not json").unwrap();
        assert!(Settings::load_from(&path).is_err());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn sharing_requires_explicit_opt_in() {
        assert!(!Settings::default().enabled);
    }

    #[test]
    fn local_web_remote_requires_explicit_opt_in() {
        let settings = Settings::default();
        assert!(!settings.web_remote.enabled);
        assert!(!settings.web_remote.remote_mode_enabled);
        assert!(!settings.web_remote.lan_mode_enabled);
        assert!(settings.web_remote.auth_enabled);
        assert!(settings.web_remote.selected_tailscale_address.is_none());
        assert!(settings.web_remote.selected_lan_address.is_none());
        assert_eq!(settings.web_remote.port, 37_421);
    }

    #[test]
    fn discord_and_appcord_are_hidden_by_default() {
        let settings = Settings::default();
        assert!(!settings.is_visible("discord.exe"));
        assert!(!settings.is_visible("appcord.exe"));
    }

    #[test]
    fn hiding_chrome_also_hides_installed_chrome_apps() {
        let mut settings = Settings::default();
        let pwa = "webapp:chrome.userdata.default._crx_example";
        assert!(settings.is_visible(pwa));
        settings.hidden.insert("chrome.exe".to_string());
        assert!(!settings.is_visible(pwa));
        settings.hidden.remove("chrome.exe");
        settings.hidden.insert(pwa.to_string());
        assert!(!settings.is_visible(pwa));
        assert!(settings.is_visible("chrome.exe"));
    }

    #[test]
    fn windows_executable_input_is_normalized_without_storing_path() {
        assert_eq!(normalize_id(r"C:\Programs\Chrome.EXE"), "chrome.exe");
    }

    #[test]
    fn new_installations_start_with_three_second_switching_delay() {
        let settings = Settings::default();
        assert_eq!(settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.debounce_ms, 5000);
        assert_eq!(settings.desktop_inactivity_ms, 15_000);
    }

    #[test]
    fn older_settings_without_schema_version_are_migratable() {
        let legacy = r#"{"enabled":true,"debounce_ms":1500,"hidden":["discord.exe"]}"#;
        let mut settings: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.schema_version, 1);
        settings.migrate();
        assert_eq!(settings.debounce_ms, 5000);
        assert_eq!(settings.desktop_inactivity_ms, 15_000);
        assert!(settings.enabled);
        assert!(!settings.is_visible("discord.exe"));
    }

    #[test]
    fn adding_web_remote_settings_does_not_reapply_legacy_timing_migrations() {
        let mut settings = Settings::default();
        settings.schema_version = 4;
        settings.debounce_ms = 3000;

        settings.migrate();

        assert_eq!(settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.debounce_ms, 3000);
    }

    #[test]
    fn previous_inspection_preference_is_ignored_without_losing_other_settings() {
        // serde ignores the removed inspection setting in older local config
        // files. Discord now has a generic activity independent of this flag.
        let previous = r#"{"enabled":true,"schema_version":2,"debounce_ms":5000,"discord_inspection_enabled":true,"discord_inspection_ms":15000}"#;
        let restored: Settings = serde_json::from_str(previous).unwrap();
        assert!(restored.enabled);
        assert_eq!(restored.debounce_ms, 5000);
        let saved = serde_json::to_string(&restored).unwrap();
        assert!(!saved.contains("discord_inspection"));
    }

    #[test]
    fn online_icons_require_separate_opt_in_and_old_configs_migrate_safely() {
        assert!(!Settings::default().online_icons);
        let old: Settings =
            serde_json::from_str(r#"{"enabled":true,"profiles":{"notepad.exe":{"name":"Notes"}}}"#)
                .unwrap();
        assert!(!old.online_icons);
        assert!(old.profile("notepad.exe").icon.is_none());
    }

    #[test]
    fn product_defaults_ignore_games_native_rpc_and_use_background_efficiency() {
        let settings = Settings::default();
        assert!(settings.ignore_games);
        assert!(settings.ignore_native_rpc);
        assert!(settings.background_efficiency);
        assert_eq!(settings.debounce_ms, 5000);
    }

    #[test]
    fn old_configs_gain_safe_rule_defaults() {
        let old: Settings =
            serde_json::from_str(r#"{"enabled":true,"schema_version":2,"debounce_ms":5000}"#)
                .unwrap();
        assert!(old.ignore_games);
        assert!(old.ignore_native_rpc);
        assert!(old.background_efficiency);
        assert_eq!(old.profile("anything.exe").behavior, AppBehavior::Auto);
    }

    #[test]
    fn old_config_defaults_to_automatic_without_losing_existing_settings() {
        let old: Settings =
            serde_json::from_str(r#"{"enabled":true,"online_icons":true,"schema_version":3}"#)
                .unwrap();
        assert_eq!(old.presence_mode, PresenceMode::Automatic);
        assert_eq!(old.custom_presence, CustomPresence::default());
        assert!(old.custom_presets.is_empty());
        assert!(old.enabled && old.online_icons);
    }

    #[test]
    fn extended_custom_fields_default_safely_for_older_presets() {
        let old: CustomPresence = serde_json::from_str(
            r#"{"details":"Making music","state":"Working","icon":null,"showTimer":true}"#,
        )
        .unwrap();
        assert_eq!(old.activity_name, "AppCord");
        assert_eq!(old.activity_type, CustomActivityType::Playing);
        assert!(old.buttons.is_empty());
        assert!(old.show_timer);
    }

    #[test]
    fn custom_presence_and_presets_survive_settings_serialization() {
        let mut settings = Settings::default();
        settings.presence_mode = PresenceMode::Custom;
        settings.custom_presence.details = "Writing music".into();
        settings.custom_presence.show_timer = true;
        settings.custom_presets.push(CustomPreset {
            name: "Music".into(),
            presence: settings.custom_presence.clone(),
        });
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.presence_mode, PresenceMode::Custom);
        assert_eq!(restored.custom_presets[0].presence.details, "Writing music");
        assert!(restored.custom_presence.show_timer);
    }

    #[test]
    fn settings_round_trip_with_custom_app_rules() {
        let mut settings = Settings::default();
        settings.enabled = true;
        settings.hidden.insert("secret.exe".to_owned());
        settings.profiles.insert(
            "chrome.exe".into(),
            AppProfile {
                name: Some("Browser".into()),
                state: Some("Browsing the web".into()),
                icon: None,
                behavior: AppBehavior::Auto,
            },
        );
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(restored.enabled);
        assert!(!restored.is_visible("secret.exe"));
        assert_eq!(
            restored.profile("chrome.exe").name.as_deref(),
            Some("Browser")
        );
    }
}
