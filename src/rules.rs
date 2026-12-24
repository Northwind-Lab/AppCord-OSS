use crate::config::{AppBehavior, Settings};
use crate::detector::ForegroundApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceDecision {
    Publish,
    IgnoreGame,
    IgnoreNativeRpc,
    DisabledByUser,
}

const KNOWN_NATIVE_RPC_EXECUTABLES: &[&str] = &[
    // Northwind Lab's SmoothTube has its own integrated Discord Rich Presence.
    "smoothtube.exe",
];

/// System shells, launchers and UI plumbing are not meaningful foreground
/// activities. Only exact executable identities are excluded: unfamiliar apps
/// are NOT assumed to be system software.
const SYSTEM_EXECUTABLES: &[&str] = &[
    "searchhost.exe", "searchapp.exe", "searchui.exe",
    "startmenuexperiencehost.exe", "shellexperiencehost.exe",
    "applicationframehost.exe",
    "textinputhost.exe", "runtimebroker.exe", "sihost.exe",
    "lockapp.exe", "logonui.exe", "widgets.exe", "widgetservice.exe",
    "dllhost.exe", "conhost.exe",
];

pub fn is_system_utility(id: &str) -> bool {
    SYSTEM_EXECUTABLES.iter().any(|value| id.eq_ignore_ascii_case(value))
}

/// Short-lived Windows interface surfaces may receive focus while a user
/// opens notification center, Search, Start, a taskbar popup or an input
/// method. They must not replace or clear an ongoing *Custom* activity.
/// They remain excluded from Automatic mode by SYSTEM_EXECUTABLES.
/// Explicit user-hidden/Disabled rules are checked by the caller first.
pub fn is_transient_windows_shell_overlay(id: &str) -> bool {
    id == crate::engine::SHELL_OVERLAY_ID || matches!(id,
        "searchhost.exe" | "searchapp.exe" | "searchui.exe" |
        "startmenuexperiencehost.exe" | "shellexperiencehost.exe" |
        "textinputhost.exe" | "sihost.exe" | "runtimebroker.exe" |
        "widgets.exe" | "widgetservice.exe"
    )
}

pub fn is_known_native_rpc(app: &ForegroundApp) -> bool {
    KNOWN_NATIVE_RPC_EXECUTABLES
        .iter()
        .any(|known| app.id.eq_ignore_ascii_case(known))
}

/// Classify a foreground application without probing another app's Discord IPC.
/// Discord does not expose a supported universal "who else is publishing RPC"
/// API to AppCord, so native-RPC classification is curated/user-controlled.
pub fn decision(app: &ForegroundApp, settings: &Settings) -> PresenceDecision {
    let profile = settings.profile(&app.id);
    match profile.behavior {
        AppBehavior::Always => return PresenceDecision::Publish,
        AppBehavior::Disabled => return PresenceDecision::DisabledByUser,
        AppBehavior::Game => {
            return if settings.ignore_games {
                PresenceDecision::IgnoreGame
            } else {
                PresenceDecision::Publish
            }
        }
        AppBehavior::NativeRpc => {
            return if settings.ignore_native_rpc {
                PresenceDecision::IgnoreNativeRpc
            } else {
                PresenceDecision::Publish
            }
        }
        AppBehavior::Auto => {}
    }

    if is_system_utility(&app.id) {
        return PresenceDecision::DisabledByUser;
    }
    if settings.ignore_games && app.likely_game {
        return PresenceDecision::IgnoreGame;
    }
    if settings.ignore_native_rpc && is_known_native_rpc(app) {
        return PresenceDecision::IgnoreNativeRpc;
    }
    PresenceDecision::Publish
}

pub fn should_publish(app: &ForegroundApp, settings: &Settings) -> bool {
    decision(app, settings) == PresenceDecision::Publish
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppProfile;

    fn app(id: &str, game: bool) -> ForegroundApp {
        ForegroundApp {
            id: id.into(),
            display_name: id.into(),
            likely_game: game,
        }
    }

    #[test]
    fn transient_shell_overlay_classification_is_narrow() {
        for id in ["searchhost.exe", "startmenuexperiencehost.exe",
            "shellexperiencehost.exe", "textinputhost.exe", "sihost.exe",
            "runtimebroker.exe"] {
            assert!(is_transient_windows_shell_overlay(id), "{id}");
        }
        for id in ["explorer.exe", "taskmgr.exe", "lockapp.exe",
            "logonui.exe", "smoothtube.exe", "private.exe"] {
            assert!(!is_transient_windows_shell_overlay(id), "{id}");
        }
    }

    #[test]
    fn system_shells_are_silent_unless_user_explicitly_enables_them() {
        let mut settings = Settings::default();
        for id in ["SearchHost.exe", "StartMenuExperienceHost.exe",
            "ShellExperienceHost.exe", "ApplicationFrameHost.exe"] {
            assert_eq!(decision(&app(id, false), &settings), PresenceDecision::DisabledByUser);
        }
        for id in ["explorer.exe", "systemsettings.exe", "taskmgr.exe", "winstore.app.exe", "myapp.exe"] {
            assert_eq!(decision(&app(id, false), &settings), PresenceDecision::Publish);
        }
        settings.profiles.insert("searchhost.exe".into(), AppProfile {
            behavior: AppBehavior::Always, ..Default::default()
        });
        assert_eq!(decision(&app("searchhost.exe", false), &settings), PresenceDecision::Publish);
    }

    #[test]
    fn games_and_smoothtube_are_ignored_by_default() {
        let settings = Settings::default();
        assert_eq!(decision(&app("a-game.exe", true), &settings), PresenceDecision::IgnoreGame);
        assert_eq!(
            decision(&app("SmoothTube.exe", false), &settings),
            PresenceDecision::IgnoreNativeRpc
        );
    }

    #[test]
    fn users_can_force_appcord_for_a_game_or_native_rpc_app() {
        let mut settings = Settings::default();
        settings.profiles.insert(
            "a-game.exe".into(),
            AppProfile { behavior: AppBehavior::Always, ..Default::default() },
        );
        settings.profiles.insert(
            "smoothtube.exe".into(),
            AppProfile { behavior: AppBehavior::Always, ..Default::default() },
        );
        assert!(should_publish(&app("a-game.exe", true), &settings));
        assert!(should_publish(&app("smoothtube.exe", false), &settings));
    }

    #[test]
    fn explicit_disabled_rule_wins_even_when_global_filters_are_off() {
        let mut settings = Settings::default();
        settings.ignore_games = false;
        settings.ignore_native_rpc = false;
        settings.profiles.insert(
            "notes.exe".into(),
            AppProfile { behavior: AppBehavior::Disabled, ..Default::default() },
        );
        assert_eq!(
            decision(&app("notes.exe", false), &settings),
            PresenceDecision::DisabledByUser
        );
    }

    #[test]
    fn global_game_toggle_can_allow_detected_games() {
        let mut settings = Settings::default();
        settings.ignore_games = false;
        assert!(should_publish(&app("a-game.exe", true), &settings));
    }
}
