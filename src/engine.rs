use crate::detector::ForegroundApp;
use std::time::{Duration, Instant};

/// Special activity that reveals no foreground application's identity.
pub const DESKTOP_PRESENCE_ID: &str = "appcord:desktop";
/// Internal foreground identity for taskbar, tray and shell menu surfaces.
pub const SHELL_OVERLAY_ID: &str = "appcord:shell-overlay";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveApp {
    pub id: String,
    pub display_name: String,
    pub started_unix_seconds: i64,
}

/// Keep the last visible app while another *visible* app is being considered.
/// Privacy-sensitive foreground states (hidden, inaccessible, unknown) are
/// passed as None and must clear the old activity immediately.
pub struct ActivityEngine {
    pending: Option<ForegroundApp>,
    pending_since: Option<Instant>,
    pending_started_unix_seconds: Option<i64>,
    active: Option<ActiveApp>,
    debounce: Duration,
    overlay_since: Option<Instant>,
    desktop_since: Option<Instant>,
}

impl ActivityEngine {
    pub fn new(debounce: Duration) -> Self {
        Self {
            pending: None,
            pending_since: None,
            pending_started_unix_seconds: None,
            active: None,
            debounce,
            overlay_since: None,
            desktop_since: None,
        }
    }

    /// Discord is foreground: publish a generic AppCord activity immediately.
    /// The previous application's identity and timer must not be retained.
    /// When switching back to a visible app, this generic activity remains
    /// until that app has met the normal focus-delay threshold.
    /// Update the live focus delay without resetting an in-progress app
    /// transition. The next observe() uses the latest user-selected value.
    pub fn set_debounce(&mut self, delay: Duration) {
        self.debounce = delay;
    }

    pub fn show_desktop(&mut self, unix_seconds: i64) -> ActiveApp {
        self.pending = None;
        self.pending_since = None;
        self.pending_started_unix_seconds = None;
        if let Some(active) = &self.active {
            if active.id == DESKTOP_PRESENCE_ID {
                return active.clone();
            }
        }
        let desktop = ActiveApp {
            id: DESKTOP_PRESENCE_ID.to_owned(),
            display_name: "Desktop".to_owned(),
            started_unix_seconds: unix_seconds,
        };
        self.active = Some(desktop.clone());
        desktop
    }

    fn cancel_inactivity(&mut self) {
        self.overlay_since = None;
        self.desktop_since = None;
    }

    /// Keep the current app through a bounded run of Windows shell overlays.
    /// Switching between Start, Search, tray menus and similar surfaces does
    /// not restart this clock. A long-running overlay becomes neutral desktop
    /// presence instead of leaving a stale application indefinitely.
    pub fn retain_for_overlay(
        &mut self,
        now: Instant,
        unix_seconds: i64,
        retention: Duration,
    ) -> Option<ActiveApp> {
        self.pending = None;
        self.pending_since = None;
        self.pending_started_unix_seconds = None;
        self.desktop_since = None;
        let started = *self.overlay_since.get_or_insert(now);
        if now.saturating_duration_since(started) >= retention {
            Some(self.show_desktop(unix_seconds))
        } else {
            self.active.clone()
        }
    }

    /// Desktop/Win+D/no-window transitions have their own user-configurable
    /// countdown. Repeated shell events do not restart it.
    pub fn retain_for_desktop(
        &mut self,
        now: Instant,
        unix_seconds: i64,
        timeout: Duration,
    ) -> Option<ActiveApp> {
        self.pending = None;
        self.pending_since = None;
        self.pending_started_unix_seconds = None;
        self.overlay_since = None;
        let started = *self.desktop_since.get_or_insert(now);
        if now.saturating_duration_since(started) >= timeout {
            Some(self.show_desktop(unix_seconds))
        } else {
            self.active.clone()
        }
    }

    /// Privacy exclusions, secure desktops, Pause and explicit handovers may
    /// never retain the previous app.
    pub fn clear(&mut self) -> Option<ActiveApp> {
        self.pending = None;
        self.pending_since = None;
        self.pending_started_unix_seconds = None;
        self.active = None;
        self.cancel_inactivity();
        None
    }

    pub fn observe(
        &mut self,
        observed: Option<ForegroundApp>,
        now: Instant,
        unix_seconds: i64,
    ) -> Option<ActiveApp> {
        let Some(app) = observed else {
            // Do not retain the old application when the new foreground app is
            // hidden or cannot be identified, regardless of the grace period.
            return self.clear();
        };
        self.cancel_inactivity();

        if self.active.as_ref().is_some_and(|active| active.id == app.id) {
            // A brief visit to another visible window ended. Keep the original
            // session's timer and cancel the pending switch.
            self.pending = None;
            self.pending_since = None;
            self.pending_started_unix_seconds = None;
            return self.active.clone();
        }

        if self.pending.as_ref().map(|pending| &pending.id) != Some(&app.id) {
            self.pending = Some(app);
            self.pending_since = Some(now);
            self.pending_started_unix_seconds = Some(unix_seconds);
            return self.active.clone();
        }

        if self.pending_since.is_some_and(|since| {
            now.saturating_duration_since(since) >= self.debounce
        }) {
            let active = ActiveApp {
                id: app.id,
                display_name: app.display_name,
                // Count time from the start of the new app's uninterrupted
                // foreground session, not the delayed Discord publication.
                started_unix_seconds: self.pending_started_unix_seconds.unwrap_or(unix_seconds),
            };
            self.active = Some(active.clone());
            self.pending = None;
            self.pending_since = None;
            self.pending_started_unix_seconds = None;
            Some(active)
        } else {
            self.active.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> ForegroundApp {
        ForegroundApp {
            id: id.into(),
            display_name: id.into(),
            likely_game: false,
        }
    }

    #[test]
    fn changing_focus_delay_takes_effect_without_restarting_worker() {
        let start = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(8));
        assert_eq!(engine.observe(Some(app("one.exe")), start, 100), None);
        engine.set_debounce(Duration::from_secs(2));
        assert_eq!(engine.observe(Some(app("one.exe")), start + Duration::from_secs(2), 102)
            .unwrap().id, "one.exe");
        engine.observe(Some(app("two.exe")), start + Duration::from_secs(3), 103);
        engine.set_debounce(Duration::from_secs(6));
        assert_eq!(engine.observe(Some(app("two.exe")), start + Duration::from_secs(5), 105)
            .unwrap().id, "one.exe");
        assert_eq!(engine.observe(Some(app("two.exe")), start + Duration::from_secs(9), 109)
            .unwrap().id, "two.exe");
    }

    #[test]
    fn waits_for_stable_focus_and_uses_actual_focus_start_for_timer() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(3));
        assert_eq!(engine.observe(Some(app("one.exe")), now, 100), None);
        assert_eq!(
            engine.observe(Some(app("one.exe")), now + Duration::from_millis(2999), 102),
            None
        );
        let started = engine
            .observe(Some(app("one.exe")), now + Duration::from_secs(3), 103)
            .unwrap();
        assert_eq!(started.started_unix_seconds, 100);
        let later = engine
            .observe(Some(app("one.exe")), now + Duration::from_secs(4), 104)
            .unwrap();
        assert_eq!(later.started_unix_seconds, 100);
    }

    #[test]
    fn short_switch_between_visible_apps_preserves_last_presence_and_timer() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(3));
        engine.observe(Some(app("one.exe")), now, 100);
        let first = engine
            .observe(Some(app("one.exe")), now + Duration::from_secs(3), 103)
            .unwrap();

        assert_eq!(
            engine.observe(Some(app("two.exe")), now + Duration::from_secs(4), 104),
            Some(first.clone())
        );
        assert_eq!(
            engine.observe(Some(app("one.exe")), now + Duration::from_secs(5), 105),
            Some(first.clone())
        );
        assert_eq!(
            engine.observe(Some(app("one.exe")), now + Duration::from_secs(6), 106),
            Some(first)
        );
    }

    #[test]
    fn stable_switch_publishes_new_app_without_intermediate_clear() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(3));
        engine.observe(Some(app("one.exe")), now, 100);
        let first = engine
            .observe(Some(app("one.exe")), now + Duration::from_secs(3), 103)
            .unwrap();

        assert_eq!(
            engine.observe(Some(app("two.exe")), now + Duration::from_secs(4), 104),
            Some(first.clone())
        );
        assert_eq!(
            engine.observe(Some(app("two.exe")), now + Duration::from_secs(6), 106),
            Some(first)
        );
        let second = engine
            .observe(Some(app("two.exe")), now + Duration::from_secs(7), 107)
            .unwrap();
        assert_eq!(second.id, "two.exe");
        assert_eq!(second.started_unix_seconds, 104);
    }

    #[test]
    fn hidden_or_unavailable_foreground_clears_presence_immediately() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(3));
        engine.observe(Some(app("one.exe")), now, 100);
        assert!(engine
            .observe(Some(app("one.exe")), now + Duration::from_secs(3), 103)
            .is_some());

        // The caller filters hidden apps to None, just as with failed detection.
        assert_eq!(engine.observe(None, now + Duration::from_millis(3001), 103), None);
        assert_eq!(
            engine.observe(Some(app("one.exe")), now + Duration::from_secs(4), 104),
            None
        );
    }

    #[test]
    fn focusing_discord_replaces_previous_app_with_generic_activity_immediately() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(5));
        engine.observe(Some(app("private.exe")), now, 100);
        engine.observe(Some(app("private.exe")), now + Duration::from_secs(5), 105);
        let desktop = engine.show_desktop(106);
        assert_eq!(desktop.id, DESKTOP_PRESENCE_ID);
        assert_eq!(desktop.display_name, "Desktop");
        assert_eq!(desktop.started_unix_seconds, 106);
        assert_eq!(engine.show_desktop(110), desktop);
    }

    #[test]
    fn generic_desktop_presence_remains_until_next_visible_app_is_stable() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(5));
        let desktop = engine.show_desktop(100);
        assert_eq!(engine.observe(Some(app("notepad.exe")), now, 101), Some(desktop.clone()));
        assert_eq!(engine.observe(Some(app("notepad.exe")), now + Duration::from_secs(4), 105), Some(desktop));
        let next = engine.observe(Some(app("notepad.exe")), now + Duration::from_secs(5), 106).unwrap();
        assert_eq!(next.id, "notepad.exe");
        assert_eq!(next.started_unix_seconds, 101);
    }

    #[test]
    fn hidden_or_inaccessible_app_clears_even_the_generic_desktop_activity() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(5));
        assert_eq!(engine.show_desktop(100).id, DESKTOP_PRESENCE_ID);
        assert_eq!(engine.observe(None, now, 101), None);
        assert_eq!(engine.observe(Some(app("notepad.exe")), now, 102), None);
    }

    #[test]
    fn rapidly_switching_between_new_apps_never_skips_the_full_delay() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::from_secs(3));
        engine.observe(Some(app("one.exe")), now, 100);
        engine.observe(Some(app("two.exe")), now + Duration::from_secs(2), 102);
        assert_eq!(
            engine.observe(Some(app("two.exe")), now + Duration::from_secs(4), 104),
            None
        );
        assert_eq!(
            engine.observe(Some(app("two.exe")), now + Duration::from_secs(5), 105)
                .unwrap()
                .id,
            "two.exe"
        );
    }

    #[test]
    fn overlay_retains_original_app_and_timestamp_but_expires_once() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::ZERO);
        engine.observe(Some(app("notes.exe")), now, 100);
        let active = engine.observe(Some(app("notes.exe")), now, 100).unwrap();
        assert_eq!(
            engine.retain_for_overlay(now + Duration::from_secs(1), 101, Duration::from_secs(8)),
            Some(active.clone())
        );
        // Moving among overlay surfaces does not restart the first deadline.
        assert_eq!(
            engine.retain_for_overlay(now + Duration::from_secs(7), 107, Duration::from_secs(8)),
            Some(active)
        );
        let fallback = engine
            .retain_for_overlay(now + Duration::from_secs(9), 109, Duration::from_secs(8))
            .unwrap();
        assert_eq!(fallback.id, DESKTOP_PRESENCE_ID);
        assert_eq!(fallback.started_unix_seconds, 109);
    }

    #[test]
    fn repeated_desktop_events_do_not_restart_inactivity_timeout() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::ZERO);
        engine.observe(Some(app("notes.exe")), now, 100);
        let active = engine.observe(Some(app("notes.exe")), now, 100).unwrap();
        assert_eq!(
            engine.retain_for_desktop(now + Duration::from_secs(1), 101, Duration::from_secs(15)),
            Some(active.clone())
        );
        assert_eq!(
            engine.retain_for_desktop(now + Duration::from_secs(14), 114, Duration::from_secs(15)),
            Some(active)
        );
        let fallback = engine
            .retain_for_desktop(now + Duration::from_secs(16), 116, Duration::from_secs(15))
            .unwrap();
        assert_eq!(fallback.id, DESKTOP_PRESENCE_ID);
    }

    #[test]
    fn eligible_app_resumption_cancels_desktop_countdown() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::ZERO);
        engine.observe(Some(app("notes.exe")), now, 100);
        let active = engine.observe(Some(app("notes.exe")), now, 100).unwrap();
        engine.retain_for_desktop(now + Duration::from_secs(1), 101, Duration::from_secs(15));
        assert_eq!(
            engine.observe(Some(app("notes.exe")), now + Duration::from_secs(10), 110),
            Some(active.clone())
        );
        assert_eq!(
            engine.retain_for_desktop(now + Duration::from_secs(20), 120, Duration::from_secs(15)),
            Some(active)
        );
    }

    #[test]
    fn explicit_clear_cancels_retention_and_stale_identity() {
        let now = Instant::now();
        let mut engine = ActivityEngine::new(Duration::ZERO);
        engine.observe(Some(app("private.exe")), now, 100);
        engine.observe(Some(app("private.exe")), now, 100);
        engine.retain_for_overlay(now + Duration::from_secs(1), 101, Duration::from_secs(8));
        assert_eq!(engine.clear(), None);
        assert_eq!(
            engine.retain_for_overlay(now + Duration::from_secs(2), 102, Duration::from_secs(8)),
            None
        );
    }
}
