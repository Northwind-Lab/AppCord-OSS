use crate::config::{CustomActivityType, CustomDisplayType, CustomTimestampMode, PresenceMode, Settings};
use crate::engine::{ActiveApp, DESKTOP_PRESENCE_ID};

pub const CUSTOM_PRESENCE_ID: &str = "appcord:custom";
use crate::icons;
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Upload the AppCord mark in Discord Developer Portal > Rich Presence > Art
// Assets under this exact lowercase asset key. The desktop's bundled SVG
// cannot be passed as a local file path in Discord Rich Presence.
const APPCORD_ASSET_KEY: &str = "appcord";

fn large_image_asset<'a>(app_icon_url: Option<&'a str>) -> &'a str {
    app_icon_url.unwrap_or(APPCORD_ASSET_KEY)
}

/// Build the user-visible content separately from Discord IPC so its defaults
/// and per-application overrides can be tested without a running Discord client.
#[derive(Debug, PartialEq, Eq)]
struct PresenceText {
    details: String,
    state: String,
}

impl PresenceText {
    fn for_app(app: &ActiveApp, settings: &Settings) -> Self {
        if app.id == CUSTOM_PRESENCE_ID && settings.presence_mode == PresenceMode::Custom {
            return Self {
                details: settings.custom_presence.details.trim().to_owned(),
                state: if settings.custom_presence.state.trim().is_empty() {
                    "Active on desktop".to_owned()
                } else {
                    settings.custom_presence.state.trim().to_owned()
                },
            };
        }
        if app.id == DESKTOP_PRESENCE_ID {
            // Generic Discord-focused presence must not contain any name,
            // state, or elapsed timer from the previous foreground app.
            return Self {
                details: "Active on Desktop".to_owned(),
                state: "AppCord is running".to_owned(),
            };
        }
        let profile = settings.profile(&app.id);
        let label = profile.name.as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(&app.display_name);
        let state = profile.state.as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Active on desktop");
        Self {
            details: format!("Using {label}"),
            state: state.to_owned(),
        }
    }
}

pub struct PresenceClient {
    client: DiscordIpcClient,
    connected: bool,
    published: bool,
    last_signature: Option<String>,
    last_update: Option<Instant>,
    next_retry: Option<Instant>,
    connected_since_unix: Option<i64>,
}

impl PresenceClient {
    pub fn new(application_id: &str) -> Self {
        Self {
            client: DiscordIpcClient::new(application_id),
            connected: false,
            published: false,
            last_signature: None,
            last_update: None,
            next_retry: None,
            connected_since_unix: None,
        }
    }

    fn fail(&mut self, now: Instant, message: impl std::fmt::Display) {
        eprintln!("Discord unavailable: {message}. Retrying in 5 seconds.");
        self.connected = false;
        self.connected_since_unix = None;
        self.published = false;
        self.last_signature = None;
        let id = self.client.client_id.clone();
        self.client = DiscordIpcClient::new(&id);
        self.next_retry = Some(now + Duration::from_secs(5));
    }

    /// Existing CLI/backwards-compatible entry point.
    pub fn sync(&mut self, desired: Option<&ActiveApp>, settings: &Settings, now: Instant) {
        let resolved = desired.and_then(|app| icons::image_for(app, settings));
        self.sync_with_icon(desired, settings, now, resolved.as_deref());
    }

    /// Publishes the exact URL resolved by the shared offline/online icon
    /// catalogue. This method performs no HTTP requests or local file reads.
    pub fn sync_with_icon(
        &mut self,
        desired: Option<&ActiveApp>,
        settings: &Settings,
        now: Instant,
        icon_url: Option<&str>,
    ) {
        let Some(app) = desired else {
            self.clear();
            return;
        };
        if self.next_retry.is_some_and(|retry| now < retry) {
            return;
        }
        if !self.connected {
            if let Err(e) = self.client.connect() {
                self.fail(now, e);
                return;
            }
            self.connected = true;
            self.connected_since_unix = Some(SystemTime::now()
                .duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64);
            self.next_retry = None;
            println!("Connected to Discord.");
        }

        let text = PresenceText::for_app(app, settings);
        let timestamp = if app.id == CUSTOM_PRESENCE_ID {
            settings.custom_presence.show_timer
                || settings.custom_presence.timestamp_mode != CustomTimestampMode::Off
        } else {
            app.id != DESKTOP_PRESENCE_ID
        };
        let custom = (app.id == CUSTOM_PRESENCE_ID && settings.presence_mode == PresenceMode::Custom)
            .then_some(&settings.custom_presence);
        let timer_start = if custom.is_some_and(|c| c.timestamp_mode == CustomTimestampMode::SinceConnection) {
            self.connected_since_unix.unwrap_or(app.started_unix_seconds)
        } else {
            app.started_unix_seconds
        };
        let signature = format!(
            "{}|{}|{}|{:?}|{:?}|{}|{:?}", app.id, text.details, text.state,
            if timestamp { Some(timer_start) } else { None }, icon_url,
            timestamp, custom,
        );
        let needs_refresh = self.last_update.is_none_or(|last| {
            now.saturating_duration_since(last) >= Duration::from_secs(60)
        });
        if self.last_signature.as_deref() == Some(&signature) && !needs_refresh {
            return;
        }

        // The registered Discord application remains AppCord by default.
        // Discord may ignore a custom activity name or display layout, so the
        // preview must not promise an arbitrary rebranded application identity.
        let mut payload = activity::Activity::new()
            .name(custom.map_or("AppCord", |c| c.activity_name.as_str()))
            .details(&text.details)
            .state(&text.state);

        if let Some(c) = custom {
            let kind = match c.activity_type {
                CustomActivityType::Playing => activity::ActivityType::Playing,
                CustomActivityType::Listening => activity::ActivityType::Listening,
                CustomActivityType::Watching => activity::ActivityType::Watching,
                CustomActivityType::Competing => activity::ActivityType::Competing,
            };
            let display = match c.display_type {
                CustomDisplayType::Name => activity::StatusDisplayType::Name,
                CustomDisplayType::State => activity::StatusDisplayType::State,
                CustomDisplayType::Details => activity::StatusDisplayType::Details,
            };
            payload = payload.activity_type(kind).status_display_type(display);
            if let Some(url) = c.details_url.as_deref() {
                payload = payload.details_url(url);
            }
            if let Some(url) = c.state_url.as_deref() {
                payload = payload.state_url(url);
            }
        }

        let mut assets = activity::Assets::new()
            .large_image(large_image_asset(icon_url))
            .large_text(custom.and_then(|c| (!c.large_text.is_empty()).then_some(c.large_text.as_str()))
                .unwrap_or(if icon_url.is_some() { "Application icon" } else { "AppCord" }));
        if let Some(c) = custom {
            if let Some(url) = c.large_url.as_deref() { assets = assets.large_url(url); }
            if let Some(small) = c.small_icon.as_deref().filter(|v| *v != "off") {
                assets = assets.small_image(small)
                    .small_text(if c.small_text.is_empty() { "AppCord" } else { &c.small_text });
                if let Some(url) = c.small_url.as_deref() {
                    assets = assets.small_url(url);
                }
            }
            if let (Some(current), Some(max)) = (c.party_current, c.party_max) {
                payload = payload.party(activity::Party::new()
                    .id(format!("appcord-{}", app.started_unix_seconds))
                    .size([current as i32, max as i32]));
            }
            if !c.buttons.is_empty() {
                payload = payload.buttons(c.buttons.iter().map(|button|
                    activity::Button::new(button.label.as_str(), button.url.as_str())
                ).collect());
            }
        }
        payload = payload.assets(assets);

        let mut timestamps = activity::Timestamps::new();
        if let Some(c) = custom {
            match c.timestamp_mode {
                CustomTimestampMode::Off if !c.show_timer => {}
                CustomTimestampMode::Off | CustomTimestampMode::SinceSession
                | CustomTimestampMode::SinceConnection | CustomTimestampMode::SinceAppStart
                | CustomTimestampMode::SinceUpdate => {
                    timestamps = timestamps.start(timer_start);
                    payload = payload.timestamps(timestamps);
                }
                CustomTimestampMode::Custom => {
                    if let Some(start) = c.custom_start_at { timestamps = timestamps.start(start); }
                    if let Some(end) = c.custom_end_at { timestamps = timestamps.end(end); }
                    payload = payload.timestamps(timestamps);
                }
            }
        } else if timestamp {
            payload = payload.timestamps(timestamps.start(app.started_unix_seconds));
        }
        match self.client.set_activity(payload) {
            Ok(()) => {
                if self.last_signature.as_deref() != Some(&signature) {
                    println!("Presence: {}", text.details);
                }
                self.published = true;
                self.last_signature = Some(signature);
                self.last_update = Some(now);
            }
            Err(e) => self.fail(now, e),
        }
    }

    pub fn clear(&mut self) {
        if self.connected && self.published {
            if let Err(e) = self.client.clear_activity() {
                eprintln!("Could not clear AppCord presence: {e}");
                self.connected = false;
            } else {
                println!("AppCord presence cleared.");
            }
        }
        self.published = false;
        self.last_signature = None;
        self.last_update = None;
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Whether this client has successfully published an activity since its
    /// most recent connect, clear, or IPC failure. A live IPC connection alone
    /// does not prove that Discord accepted the current activity payload.
    pub fn is_published(&self) -> bool {
        self.published
    }

    pub fn shutdown(&mut self) {
        self.clear();
        if self.connected {
            let _ = self.client.close();
            self.connected = false;
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppProfile;

    fn active() -> ActiveApp {
        ActiveApp {
            id: "chatgpt.exe".into(),
            display_name: "ChatGPT".into(),
            started_unix_seconds: 100,
        }
    }

    #[test]
    fn missing_icon_and_generic_desktop_use_the_appcord_asset() {
        assert_eq!(large_image_asset(None), "appcord");
        assert_eq!(large_image_asset(Some("https://example.com/icon.png")), "https://example.com/icon.png");
    }

    #[test]
    fn discord_focus_is_generic_even_with_a_customized_discord_profile() {
        let mut settings = Settings::default();
        settings.profiles.insert(
            DESKTOP_PRESENCE_ID.to_owned(),
            AppProfile {
                name: Some("A secret application".to_owned()),
                state: Some("Private document".to_owned()),
                icon: None,
                behavior: crate::config::AppBehavior::Auto,
            },
        );
        let active = ActiveApp {
            id: DESKTOP_PRESENCE_ID.to_owned(),
            display_name: "Desktop".to_owned(),
            started_unix_seconds: 123,
        };
        let text = PresenceText::for_app(&active, &settings);
        assert_eq!(text.details, "Active on Desktop");
        assert_eq!(text.state, "AppCord is running");
        assert!(!text.details.contains("secret"));
        assert!(!text.state.contains("Private"));
    }

    #[test]
    fn custom_mode_uses_custom_text_without_leaking_foreground_identity() {
        let mut settings = Settings::default();
        settings.presence_mode = PresenceMode::Custom;
        settings.custom_presence.details = "Lost in music".into();
        settings.custom_presence.state = "Building something new".into();
        let virtual_app = ActiveApp {
            id: CUSTOM_PRESENCE_ID.into(),
            display_name: "Private foreground app".into(),
            started_unix_seconds: 123,
        };
        let text = PresenceText::for_app(&virtual_app, &settings);
        assert_eq!(text.details, "Lost in music");
        assert_eq!(text.state, "Building something new");
        assert!(!text.details.contains("Private"));
    }

    #[test]
    fn empty_optional_custom_state_uses_discord_safe_fallback() {
        let mut settings = Settings::default();
        settings.presence_mode = PresenceMode::Custom;
        settings.custom_presence.state.clear();
        let virtual_app = ActiveApp {
            id: CUSTOM_PRESENCE_ID.into(),
            display_name: "Custom".into(),
            started_unix_seconds: 123,
        };
        assert_eq!(PresenceText::for_app(&virtual_app, &settings).state, "Active on desktop");
    }

    #[test]
    fn default_presentation_keeps_appcord_as_title_and_names_current_app() {
        let text = PresenceText::for_app(&active(), &Settings::default());
        assert_eq!(text.details, "Using ChatGPT");
        assert_eq!(text.state, "Active on desktop");
    }

    #[test]
    fn custom_application_label_and_state_are_preserved() {
        let mut settings = Settings::default();
        settings.profiles.insert(
            "chatgpt.exe".into(),
            AppProfile {
                name: Some("ChatGPT Desktop".into()),
                state: Some("Exploring ideas".into()),
                icon: None,
                behavior: crate::config::AppBehavior::Auto,
            },
        );
        let text = PresenceText::for_app(&active(), &settings);
        assert_eq!(text.details, "Using ChatGPT Desktop");
        assert_eq!(text.state, "Exploring ideas");
    }

    #[test]
    fn empty_overrides_fall_back_to_default_presentation() {
        let mut settings = Settings::default();
        settings.profiles.insert(
            "chatgpt.exe".into(),
            AppProfile {
                name: Some("  ".into()),
                state: Some("  ".into()),
                icon: None,
                behavior: crate::config::AppBehavior::Auto,
            },
        );
        let text = PresenceText::for_app(&active(), &settings);
        assert_eq!(text.details, "Using ChatGPT");
        assert_eq!(text.state, "Active on desktop");
    }
}
