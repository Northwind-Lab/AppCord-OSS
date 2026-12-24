//! Optional public online icons for Discord Rich Presence.
//!
//! No local image files or application names are uploaded. When the user opts
//! in, Discord's media proxy loads the selected publicly hosted image URL.
//! Only curated, unambiguous application-to-icon matches are automatic; a
//! missing or ambiguous match must not be replaced by a random brand's icon.

use crate::config::Settings;
use crate::engine::{ActiveApp, DESKTOP_PRESENCE_ID};
use url::{Host, Url};

const ICON_CDN: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/";

// Use raster artwork in Discord's external-image pipeline. The SVG source
// previously used for Visual Studio looked fine in the WebView but appeared
// blank in Discord; this is the directly verified Visual Studio 2026 WebP.
const VISUAL_STUDIO_ICON: &str =
    "https://upload.wikimedia.org/wikipedia/commons/2/20/Visual_Studio_2026_icon.webp";
// Avoid the older green ChatGPT application tile. Use a neutral, high-contrast
// OpenAI mark from the same public icon catalogue instead.
const CHATGPT_ICON: &str =
    "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/openai-light.png";

/// Known image keys in the public dashboard-icons catalogue. Preserve the
/// distinction between browsers and individual installed web apps.
fn known_slug(app: &ActiveApp, displayed_name: &str) -> Option<&'static str> {
    let by_id = match app.id.as_str() {
        "whatsapp.root.exe" | "whatsapp.exe" => Some("whatsapp"),
        "devenv.exe" => Some("visual-studio"),
        "code.exe" => Some("visual-studio-code"),
        "chatgpt.exe" => Some("chatgpt"),
        "chrome.exe" => Some("google-chrome"),
        "msedge.exe" => Some("microsoft-edge"),
        "firefox.exe" => Some("firefox"),
        "spotify.exe" => Some("spotify"),
        "discord.exe" => Some("discord"),
        "brave.exe" => Some("brave"),
        "steam.exe" => Some("steam"),
        "telegram.exe" => Some("telegram"),
        "obs64.exe" => None, // No matching PNG in the current catalogue.
        "vlc.exe" => None,   // No matching PNG in the current catalogue.
        _ => None,
    };
    if by_id.is_some() {
        return by_id;
    }
    match displayed_name.trim().to_ascii_lowercase().as_str() {
        "whatsapp" => Some("whatsapp"),
        "visual studio" => Some("visual-studio"),
        "visual studio code" => Some("visual-studio-code"),
        "chatgpt" => Some("chatgpt"),
        "google chrome" => Some("google-chrome"),
        "microsoft edge" => Some("microsoft-edge"),
        "firefox" => Some("firefox"),
        "spotify" => Some("spotify"),
        "github" | "github desktop" => Some("github"),
        "youtube" => Some("youtube"),
        "reddit" => Some("reddit"),
        "telegram" | "telegram desktop" => Some("telegram"),
        "steam" => Some("steam"),
        "obs studio" => None,
        "vlc" | "vlc media player" => None,
        "notion" => Some("notion"),
        "figma" => Some("figma"),
        "slack" => Some("slack"),
        "discord" => Some("discord"),
        "brave" | "brave browser" => Some("brave"),
        "visual studio community" => Some("visual-studio"),
        _ => None,
    }
}

/// User-supplied URL is sent to Discord. Avoid localhost, credentials, file
/// URLs, or unencrypted URLs in the RPC payload. Do not fetch URL locally.
pub fn valid_public_image_url(input: &str) -> bool {
    let value = input.trim();
    if value.len() > 1024 || value.is_empty() || value.chars().any(char::is_control) {
        return false;
    }
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    // URLs are forwarded to Discord, not fetched by AppCord. Reject every
    // literal IP address, including URL-normalized alternative IPv4 encodings.
    match parsed.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name.contains('.')
                && !name.starts_with('.')
                && !name.ends_with(".localhost")
                && !name.ends_with(".local")
                && !name.ends_with(".internal")
                && !name.ends_with(".test")
                && !name.ends_with(".invalid")
                && !name.ends_with(".home.arpa")
        }
        _ => false,
    }
}

pub fn image_for(app: &ActiveApp, settings: &Settings) -> Option<String> {
    if !settings.online_icons || app.id == DESKTOP_PRESENCE_ID {
        return None;
    }

    let profile = settings.profile(&app.id);
    if let Some(value) = profile.icon.as_deref() {
        if value == "off" {
            return None;
        }
        if valid_public_image_url(value) {
            return Some(value.trim().to_owned());
        }
    }

    let displayed_name = profile
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&app.display_name);
    // These identities are intentionally resolved before the broad catalogue:
    // otherwise Visual Studio gets an SVG that Discord cannot display, and
    // ChatGPT gets the old green tile cached by the icon catalogue.
    if app.id.eq_ignore_ascii_case("devenv.exe")
        || displayed_name.eq_ignore_ascii_case("Visual Studio")
        || displayed_name.eq_ignore_ascii_case("Visual Studio Community")
    {
        return Some(VISUAL_STUDIO_ICON.to_owned());
    }
    if app.id.eq_ignore_ascii_case("chatgpt.exe") || displayed_name.eq_ignore_ascii_case("ChatGPT")
    {
        return Some(CHATGPT_ICON.to_owned());
    }
    let slug = known_slug(app, displayed_name)?;
    Some(format!("{ICON_CDN}{slug}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppProfile;

    fn app(id: &str, name: &str) -> ActiveApp {
        ActiveApp {
            id: id.to_owned(),
            display_name: name.to_owned(),
            started_unix_seconds: 123,
        }
    }

    #[test]
    fn remote_icons_are_off_until_explicitly_enabled() {
        assert_eq!(
            image_for(&app("whatsapp.root.exe", "WhatsApp"), &Settings::default()),
            None
        );
    }

    #[test]
    fn known_windows_app_and_installed_web_app_have_distinct_matching_icons() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        assert!(image_for(&app("whatsapp.root.exe", "WhatsApp"), &settings)
            .unwrap()
            .ends_with("/whatsapp.png"));
        assert!(image_for(&app("chrome.exe", "Google Chrome"), &settings)
            .unwrap()
            .ends_with("/google-chrome.png"));
        // Installed Chrome apps must use the app's brand, not Chrome's icon.
        // ChatGPT intentionally uses the current neutral OpenAI raster artwork
        // instead of the older green ChatGPT catalogue tile.
        assert_eq!(
            image_for(
                &app("webapp:chrome.userdata.default._crx_example", "ChatGPT"),
                &settings
            )
            .as_deref(),
            Some(CHATGPT_ICON)
        );
        assert_ne!(
            image_for(
                &app("webapp:chrome.userdata.default._crx_example", "ChatGPT"),
                &settings
            ),
            image_for(&app("chrome.exe", "Google Chrome"), &settings)
        );
    }

    #[test]
    fn visual_studio_uses_its_own_logo_not_the_nonexistent_catalogue_file() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        let image = image_for(&app("devenv.exe", "Visual Studio"), &settings).unwrap();
        assert_eq!(image, VISUAL_STUDIO_ICON);
        assert!(image.ends_with(".webp"));
        assert!(!image.contains("visual-studio-code"));
        assert_eq!(image_for(&app("obs64.exe", "OBS Studio"), &settings), None);
        assert_eq!(image_for(&app("vlc.exe", "VLC"), &settings), None);
    }

    #[test]
    fn chatgpt_and_installed_chatgpt_pwa_use_neutral_raster_logo() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        for app in [
            app("chatgpt.exe", "ChatGPT"),
            app("webapp:chrome.userdata.default._crx_example", "ChatGPT"),
        ] {
            assert_eq!(image_for(&app, &settings).as_deref(), Some(CHATGPT_ICON));
        }
        assert!(CHATGPT_ICON.ends_with(".png"));
        assert_ne!(CHATGPT_ICON, format!("{ICON_CDN}chatgpt.png"));
    }

    #[test]
    fn user_selected_artwork_is_not_overwritten_by_the_default_mapping() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        settings.profiles.insert(
            "chatgpt.exe".to_owned(),
            AppProfile {
                icon: Some("https://example.com/my-icon.png".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            image_for(&app("chatgpt.exe", "ChatGPT"), &settings).as_deref(),
            Some("https://example.com/my-icon.png")
        );
    }

    #[test]
    fn unknown_apps_do_not_get_a_random_brand_image() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        assert_eq!(
            image_for(&app("unfamiliar.exe", "Unfamiliar App"), &settings),
            None
        );
    }

    #[test]
    fn generic_discord_focused_activity_never_uses_previous_app_icon() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        assert_eq!(
            image_for(&app(DESKTOP_PRESENCE_ID, "Desktop"), &settings),
            None
        );
    }

    #[test]
    fn per_app_off_and_manual_https_url_override_automatic_mapping() {
        let mut settings = Settings::default();
        settings.online_icons = true;
        settings.profiles.insert(
            "whatsapp.root.exe".into(),
            AppProfile {
                icon: Some("off".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            image_for(&app("whatsapp.root.exe", "WhatsApp"), &settings),
            None
        );
        settings.profiles.insert(
            "whatsapp.root.exe".into(),
            AppProfile {
                icon: Some("https://example.com/whatsapp.png".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            image_for(&app("whatsapp.root.exe", "WhatsApp"), &settings).as_deref(),
            Some("https://example.com/whatsapp.png")
        );
    }

    #[test]
    fn rejects_non_public_url_authorities_and_malformed_urls() {
        for value in [
            "https://192.168.1.10/image.png",
            "https://172.31.10.1/image.png",
            "https://172.20.10.1/image.png",
            "https://10.1.2.3/image.png",
            "https://127.0.0.2/image.png",
            "https://169.254.12.1/image.png",
            "https://[::1]/image.png",
            "https://[fe80::1]/image.png",
            "https://0x7f000001/image.png",
            "https://127.1/image.png",
            "https://example.localhost./image.png",
            "https://example.internal/image.png",
            "https://example.home.arpa/image.png",
            "https://example.com:badport/icon.png",
            "https://:443/image.png",
            "https://example.com/image.png\nX-Foo: yes",
            "https://user:password@example.com/image.png",
        ] {
            assert!(
                !valid_public_image_url(value),
                "accepted unsafe URL: {value}"
            );
        }
        assert!(valid_public_image_url(
            "https://cdn.example.org:8443/public/icon.png"
        ));
    }

    #[test]
    fn rejects_local_images_and_urls_containing_credentials() {
        assert!(!valid_public_image_url("http://example.com/icon.png"));
        assert!(!valid_public_image_url("file:///tmp/logo.png"));
        assert!(!valid_public_image_url("https://localhost/logo.png"));
        assert!(!valid_public_image_url("https://127.0.0.1/logo.png"));
        assert!(!valid_public_image_url(
            "https://user:secret@example.com/logo.png"
        ));
        assert!(valid_public_image_url("https://example.com/logo.png"));
    }
}
