# AppCord Windows Beta 0.5 — release acceptance checklist

**Candidate:** the reviewed Windows beta source in a clean checkout. Back up
`%LOCALAPPDATA%\AppCord\config.json` before any upgrade test; do not delete
the user's settings to resolve a failed build.

**Release sign-off:** maintainers should record the Windows version, installer
filename, build commit, test date, tester, pass/fail results, and any known
regressions before distributing a binary. Do not publish or merge until the
user authorizes the tested candidate.

This document describes **manual tests that must pass before any public release**.
Passing Rust tests or a headless GitHub Actions Windows build does **not** establish
that the Discord desktop client displays the correct presence or icon.

## Build without changing the working prototype

1. Stop the legacy `appcord.exe run` terminal process and quit the Tauri
   dev build from the system tray. Do not run two Discord publishers.
2. From the root of a clean candidate checkout on Windows, run:
   ```powershell
   git status --short
   cargo test --locked --all-targets
   cd desktop
   npm ci
   npm run tauri build -- --bundles nsis -- --locked
   ```
3. Check for an `.exe` installer under
   `desktop\src-tauri\target\release\bundle\nsis\`.
4. Install using the NSIS setup executable in a normal user account; launch
   the **installed** AppCord shortcut, not `npm run tauri dev`.
5. Verify that the installed app's icon, tray icon, shortcut and identity are
   correct and that there is only one AppCord desktop process.

## Consent and first launch

- On a new Windows user profile, activity sharing is **off** by default.
  Focusing applications must not publish a Discord activity before you opt in.
- From Overview, click **Enable sharing**. Verify that detected applications
  appear and update Discord after the configured focus delay.
- Disable **Share my desktop activity** in Behavior. Presence clears promptly
  and does not resume without consent.
- Online icon downloads are separately opt-in.

## Custom Presence and icon-discovery acceptance

- Confirm an existing AppCord installation opens in **Automatic** unless the
  user already selected Custom; no user's existing configuration is erased.
- In Overview, switch Automatic → Custom → Paused → Automatic. Verify that
  Discord shows only the selected activity, that Paused clears AppCord's
  activity, and that an explicit sharing opt-in is still required.
- Edit custom details, optional state, HTTPS image and elapsed timer. Verify
  that the live preview and Discord activity agree, and that an empty optional
  state uses the default. Ensure the AppCord fallback asset appears when no
  custom artwork is supplied.
- Create two named presets, apply each in the dashboard and the **Saved
  presets** tray submenu. Restart AppCord and confirm the presets and custom
  mode survive. Delete a preset and confirm the tray menu refreshes without
  changing the currently published custom text.
- While Custom mode is selected, focus a recognized game, SmoothTube, File
  Explorer, and a manually hidden or Disabled app. AppCord's custom activity
  and elapsed timestamp must remain uninterrupted. Repeat for longer than the
  configured polling interval. Then switch to Automatic and confirm those
  mode-specific exclusion rules still apply.
- Enable online icons, open a recognized app's icon editor, and use **Find
  icon** to browse *locally indexed* catalogue matches. Choose one, then
  restart to confirm it is remembered. Verify that a missing result gracefully
  uses AppCord's own mark, and no internet search is performed per app.
- Measure hidden-dashboard CPU usage in Automatic, Custom and Paused modes.
  Only one Discord IPC worker should exist in each mode.

## Beta.2 regression checks — desktop, timing and Chrome app names

- In Custom Presence, minimize **AppCord itself**, then minimize an ordinary
  window individually (Chrome, ChatGPT or Notepad). Repeat with several
  windows, including when another window remains open and when no foreground
  window exists momentarily. Presence and the elapsed session timer must
  remain uninterrupted in all normal interactive-desktop transitions.
- Press **Win+D** or minimize all application windows. The selected custom
  text and elapsed timestamp must remain published while the Windows desktop,
  taskbar, or a File Explorer folder is foreground.
- Leave an unreadable foreground transition or Windows shell overlay active
  for at least 30 seconds. Custom activity must not use a finite grace period
  and must remain published. Verify Automatic mode still respects its existing
  hidden-app and system-app behavior.
- In Automatic mode, move the Behavior **Switch delay** slider while AppCord
  runs. Verify the value follows the pointer without snapping back, remains
  saved after reopening, and changes the actual Discord app-switch wait
  without restarting AppCord. Check both a shorter and longer delay.
- In Automatic mode, test the **Desktop inactivity timeout** slider (5–60s, default 15s).
  After pressing Win+D, minimizing all windows, or clicking the desktop background,
  verify the previous app remains active for the configured timeout, then
  transitions cleanly to "Active on Desktop".
- Open Windows Start Menu, Search, or tray context menus while in Automatic mode.
  Verify the current app is retained for up to 8s during shell overlay interactions,
  transitioning to "Active on Desktop" only if the overlay remains active past the
  retention window.
- Open File Explorer folder windows. Verify File Explorer is published as an ordinary
  application in Automatic mode without being treated as an idle desktop shell.
- Install a **new** Chrome web app while AppCord is already running. Launch it
  from its installed shortcut, leave it focused, and allow the Windows
  Start-menu/shortcut lookup to refresh. Verify it appears under its real
  shortcut/app name rather than "Installed Chrome app" (a brief initial
  generic label during background lookup is acceptable). Verify it remains
  separate from ordinary Chrome tabs, and a configured per-app rule survives
  the name refresh. Test a non-English app name if practical.
- If Windows exposes no named Start-menu entry or shortcut for a PWA, confirm
  the user can edit its name locally without reading browser page titles,
  history or web content. Record the affected app/AUMID for a follow-up.

## Beta.3 regression — custom activity must survive shell overlays

- Select Custom Presence with a visible elapsed timer and record its timestamp
  in Discord. Leave AppCord running in the tray, open Windows Action Center,
  the notification panel, quick settings, Start, Search, taskbar context menu,
  and a **desktop right-click context menu**. Leave each menu open for at least
  ten seconds, then dismiss it. Custom Presence must remain continuously
  visible and the timer must not reset.
- Switch repeatedly between ordinary apps and minimize them individually;
  also minimize AppCord itself and use Win+D. There must be no disappearance
  or timer restart during normal interactive-desktop transitions.
- Keep each overlay or unreadable foreground transition active for at least 30
  seconds. Custom Presence must have no focus grace deadline and its timer must
  remain continuous.
- Opening a known game, SmoothTube, an explicitly hidden or Disabled app, or a
  File Explorer folder must not suppress Custom Presence. Automatic mode must
  continue suppressing Search, shell components, configured exclusions, games,
  native-RPC apps and File Explorer according to its existing rules.
- Pause from the dashboard and tray, disable activity sharing, and quit AppCord;
  each action must clear promptly. Resume/re-enable and confirm a new custom
  session begins. These are the intentional Custom Presence stop controls.
- Record which interaction, exact duration and Discord desktop/mobile client
  still reproduces any disappearance before approving an installer.

## Discord uploaded-asset regression

- Select a named uploaded image asset under **Custom Presence → Advanced →
  Large artwork**. Confirm the key is saved and appears as the actual large
  Discord image (not just in the local preview). Repeat with Small artwork.
- Restart AppCord and verify both keys persist. Switch to a different Discord
  Application ID with different uploaded assets; confirm the picker refreshes
  and does not reuse the previous application's keys.
- Check fallback `appcord` artwork when no custom image is selected, and
  verify a valid external HTTPS image still works.
- Use an invalid/unavailable asset endpoint. Confirm the picker displays
  a recoverable error without blocking the presence worker or requiring a
  Discord account token.
- Verify the Overview first-load consent indicator does not briefly claim
  sharing is enabled on a fresh Windows profile.

## Tray, startup, and lifecycle

- In an installed release, enable **Launch when I sign in** from Behavior.
  Verify the setting persists after exit and restart. On sign-in, AppCord
  launches **hidden in the tray**; its dashboard should not steal focus.
- Disable launch at sign-in. Verify no AppCord process launches on the
  next sign-in. This setting is intentionally unavailable from a debug build
  because developer binaries are transient.
- Close the dashboard with X. The process remains in the tray, and Discord
  presence updates when you focus another allowed app.
- Open the dashboard by left-clicking the tray. Start/reopen AppCord from its
  shortcut while it is already running; it must restore the **existing**
  dashboard instead of starting a duplicate IPC worker.
- Pause/Resume from the tray, and confirm the corresponding Discord activity.
- Choose **Quit AppCord** in the tray. The worker must stop, clear its own
  Discord presence, and exit without leaving a background process.
- After quitting, relaunch and confirm reconnect and icon behavior. Restart
  Discord while AppCord is active; verify it reconnects after Discord starts.
- In Automatic mode, confirm AppCord stays out of the way when SmoothTube
  publishes its own Rich Presence and when a recognized game receives focus.
  In Custom mode, confirm AppCord deliberately keeps its selected activity.

## Windows packaging and resource checks

- Test on a clean Windows account **without Rust, npm or Visual Studio** to
  verify a truly standalone installer (WebView2 runtime may be a Windows
  prerequisite supplied by the OS / Tauri setup).
- With the dashboard hidden for 10 minutes, inspect Task Manager CPU,
  memory, and Efficiency Mode; compare to the visible dashboard. Ensure the
  background worker still updates presence at the configured delay.
- Check the app's Start Menu entry, uninstall, and absence of orphaned
  processes or **stale start-at-sign-in entries after uninstall**.
- Windows code-signing and Microsoft Store packaging are separate release
  milestones. An unsigned private beta may show Windows reputation warnings.
  Do not call the current NSIS build Store-ready.

## macOS and Linux volunteer program

**No currently functional builds to distribute.** The shared Rust code may
compile, but `src/detector.rs` implements foreground detection **only on
Windows**; macOS/Linux return `None`. Advertise only an interest list for
volunteers until per-OS detectors and installable experimental binaries exist.

Suggested future website text:

> macOS & Linux: We're looking for volunteer testers. Experimental builds
> will be offered once platform-specific application detection is ready.
> Windows is the only currently testable platform.

For an eventual experimental build, obtain explicit consent, publish supported
desktop/session types and limitations (including Linux Wayland versus X11),
and ask volunteers for app-detection and Discord-connection results without
collecting application histories or private window titles.
