# AppCord 0.5.0-beta.10 - Windows beta

- Switch instantly between your saved desktop presets from the local web remote.
- Applying a preset resumes Custom Presence, just like the desktop app.
- Presets remain stored on your PC; the web remote cannot create, edit or remove them.
- Improved settings persistence when switching between presets.

---

# AppCord 0.5.0-beta.9 - source release candidate

- Source and original artwork under the MIT license, with trademark rights reserved separately.
- Installer includes third-party dependency notices, corresponding MPL source and a privacy notice.
- Existing AppCord identity, functionality and privacy defaults retained.

No beta.9 installer is public or Authenticode-signed yet. The preceding public release remains beta.8.

---

# AppCord 0.5.0-beta.8 — Public Windows beta

- Public installer: https://appcord.northwind-lab.com/AppCord_0.5.0-beta.8_x64-setup.exe
- Published November 30, 2026; 3,052,113 bytes; SHA-256 `C3D2C1BCF1440CBD4B753D9113E83989E0053BB6F2EE75F1756EFADA1621360D`.
- Strengthened remote-control security: revoke pairing and reject new requests when the selected network interface disappears.
- Updated Tauri and its JavaScript API/CLI to 2.13.0, GLib to 0.22.11 and Rustls to 0.23.46, addressing known dependency advisories.
- Existing Automatic/Custom Presence and privacy controls remain available.
- The public installer is unsigned. Do not disable Windows protections.
- Core, desktop and installer CI passed for the distributed source revision `1843ba785dd8bcf6f33046a167066bd5f63da264`; the beta.7-to-beta.8 upgrade preserved configuration, six website tests passed and public download hash verification passed. Independent clean-account installation, interactive Discord/tray acceptance, uninstall testing and reproducibility remain unverified.

Historical release notes follow; their status statements refer to those versions.

---

# AppCord 0.5.0-beta.7 — Public Windows beta

**Public installer:** https://appcord.northwind-lab.com/AppCord_0.5.0-beta.7_x64-setup.exe  
**SHA-256:** `99228DF5A7BB2ECA2ABA550FB37D0833034D5D41F60352DE3058237BF806CCBB`  
**Size:** 2,915,158 bytes  
**Published website:** 2026-11-23.

## What's new in beta.7

- **More resilient settings:** Safer saving and recovery from the most recent valid configuration backup, helping protect preferences and custom presence presets.
- **Safer custom artwork:** Stricter checks for HTTPS artwork URLs and rejection of malformed or local-network addresses.
- **Same privacy controls:** Automatic and Custom Presence, per-app exclusions, user-controlled sharing, and the optional local web remote remain available.

**Verification:** Windows installer built and hash-verified, upgraded in place from beta.6 without losing existing settings/presets, and independently re-downloaded and rehashed from the public website. Core Rust 77/77, desktop Tauri 29/29, website 6/6 automated tests passed; dependency audits found zero known vulnerabilities.

**Limitations:** The installer is unsigned and may trigger Windows SmartScreen or Smart App Control. Do not disable security protections. Independent clean-account installation, full interactive Discord acceptance, CI-produced artifact reproducibility, and uninstall testing have not been verified. The source for this beta is the historical beta.7 maintenance revision; the download was released with those limitations.

**Previous public version:** [beta.6](https://appcord.northwind-lab.com/AppCord_0.5.0-beta.6_x64-setup.exe) remains downloadable (2,915,301 bytes; SHA-256 `D6F7F8CAC5C22ED2AFAA67F1E8551248B120D8C9DB1BDB086AE953CA266133FB`).

---

# AppCord 0.5.0-beta.6 — Public Windows beta

**Public installer:** https://appcord.northwind-lab.com/AppCord_0.5.0-beta.6_x64-setup.exe
**SHA-256:** `D6F7F8CAC5C22ED2AFAA67F1E8551248B120D8C9DB1BDB086AE953CA266133FB`
**Size:** 2,915,301 bytes
**Published website:** 2026-10-10.

## Beta.6 release notes
- Updated the public installer from beta.4 to the founder-accepted beta.6 Windows candidate.
- Continues beta.5 local web dashboard/LAN controls and desktop integration work; exact features should be verified in the installed beta.6 build rather than inferred from unreleased branch descriptions.
- Earlier beta.4 automatic-presence and native Windows app lookup improvements remain part of the beta lineage.
- This installer is unsigned; Windows SmartScreen or Smart App Control may warn or block installation. Do not disable security protections to install it.
- Windows-built NSIS artifact: hash reconciled against the previously recorded founder-accepted beta.6 candidate and independently rechecked after downloading from production.
- **Limitations:** No independent clean-machine installation, live Discord acceptance, source-to-binary reproducibility audit, or CI build for this beta. Do not represent these as passed.

The historical beta.4 release candidate documentation follows for traceability; its older non-public release gates are not the current public status.

---

# AppCord 0.5.0-beta.7 — Windows maintenance candidate

**Candidate version:** `0.5.0-beta.7`
**Status:** Public beta.7 as of 2026-11-23. Independent clean-account install and full interactive Discord acceptance still pending.
**Platforms:** Windows 10/11 with the Discord desktop client. macOS and Linux builds are not yet available; volunteer testers will be invited when functional experimental builds exist.

**Earlier beta.6 public download:** https://appcord.northwind-lab.com/AppCord_0.5.0-beta.6_x64-setup.exe
- SHA-256 of the public unsigned beta.6 installer: D6F7F8CAC5C22ED2AFAA67F1E8551248B120D8C9DB1BDB086AE953CA266133FB (2,915,301 bytes).
- Beta.7 Windows NSIS installer (local validation only): SHA-256 99228DF5A7BB2ECA2ABA550FB37D0833034D5D41F60352DE3058237BF806CCBB (2,915,158 bytes), unsigned.
- The historical beta.7 maintenance executable reported beta.7.
- Clean Windows account, actual Discord rendering, UI/tray and remote session acceptance remain unverified. Do not publish beta.7 until checked.

## What AppCord does

AppCord runs quietly in the system tray and, after explicit opt-in, updates Discord Rich Presence to reflect the foreground Windows application. It supports Automatic, Custom and Paused modes. Users can suppress individual applications, override names and artwork, and configure custom activity text, images, links, timers, parties, buttons, and saved presets.

AppCord recognizes installed Chrome web apps, applies a focus delay, and uses a local cache for online artwork lookup. It defaults to its own logo when an image is missing. Discord's final rendering of external images and custom activity fields depends on the Discord client.

## Changes in Beta.7

- **Safer saved settings**: Writes preferences using a crash-resistant replacement and keeps the last valid settings as a recovery backup, protecting custom activity presets and sharing controls.
- **Stricter custom artwork and links**: Validates HTTPS addresses consistently and rejects internal/local network and malformed addresses.
- **Up-to-date development tooling**: Updates the bundled build workflow and checks the dependencies for known issues; no new permissions or background services.
- **Existing features preserved**: Automatic and Custom Presence, local web controls, tray behavior, application detection, and explicit activity-sharing choices remain available.

## Changes retained from Beta.6

- **Recoverable optional listener startup**: A persisted Local Web Remote bind failure no longer aborts the desktop application; the app stays usable and surfaces the listener error in Settings.
- **Transactional presence settings**: Automatic and Custom presence state is applied only after the corresponding settings write succeeds, preventing runtime state from drifting after a persistence failure.
- **Version alignment**: Version fields are aligned to `0.5.0-beta.6` across Rust, Tauri, npm, and package lockfiles.

## Changes retained from Beta.5

- **Authenticated local web remote**: Added a compact, mobile-friendly control surface that reuses AppCord's live state and validation paths for status, pause/resume, Automatic/Custom mode, and Custom Presence.
- **Explicit LAN and Tailscale access**: Added opt-in binding to one selected RFC1918 LAN address or a valid Tailscale address. Remote modes require pairing/session authentication and never fall back to a wildcard or public listener.
- **Compact artwork controls**: Added Small image URL/key alongside the existing Large image field without duplicating unrelated desktop-only settings.
- **Fail-closed listener lifecycle**: Listener enable, disable, rebind, stale-address handling, Host/origin checks, request limits, and session protections are covered by automated tests. Loopback and second-device behavior passed founder acceptance for beta.5; the beta.6 reliability repair still requires installed validation.

## Changes retained from Beta.4

- **Native Windows Application Lookup**: Replaced runtime PowerShell/subshell lookups with native Windows Shell and COM (`IShellItem`, `IShellLinkW`, `IPersistFile`) APIs, eliminating process spawning overhead and latency.
- **Automatic Presence Timeouts & Overlay Retention**:
  - Transient Windows shell surfaces (Start Menu, Search, tray context menus) retain the active application for up to 8 seconds before cleanly transitioning to neutral "Active on Desktop".
  - Desktop transitions (Win+D, minimizing all windows, clicking the desktop) retain the previous application for a configurable countdown (5–60 seconds, default 15 seconds) before showing "Active on Desktop".
  - Explicit privacy exclusions and unavailable/secure desktops clear presence immediately.
- **File Explorer Window Identification**: File Explorer folder windows (`CabinetWClass`, `ExploreWClass`) are published as normal applications in Automatic mode without being treated as an idle desktop shell.
- **Desktop Inactivity Slider**: Added a responsive slider under Settings → Behavior to configure the desktop inactivity timeout (5–60s).
- **Discord Activity Publication Reporting**: Enhanced dashboard reporting to accurately expose accepted Discord presence states.

## Privacy and expected behavior

- Activity sharing and online icon lookup start disabled on fresh installations.
- Native games and known own-RPC apps (including SmoothTube) stay silent by default.
- On Discord focus, Automatic mode publishes a generic "Active on Desktop" activity; in Custom mode the selected custom activity remains visible.
- In Custom mode, foreground applications and Windows shell state do not gate the selected activity. Pause, disabling activity sharing, and exiting AppCord clear it. Automatic mode continues to apply foreground exclusions. No private window titles or documents are read.
- Uploaded-asset browsing is initiated only when the user clicks to load assets. No Discord user token, bot token, or client secret is requested. The Application ID is sent to Discord's asset endpoint; image thumbnails load from Discord's public CDN.
- Public image URLs and custom Rich Presence links may be requested by Discord and their hosts. Avoid URLs containing private information or expiring credentials.
- AppCord cannot guarantee detection of arbitrary third-party native Rich Presence publishers. Add them to the native-RPC exclusion list manually if needed.

## Known beta limitations

- Automatic online artwork does not cover every application. Missing or inaccessible images use the AppCord logo; users can select an uploaded asset or supply a public image URL.
- Discord controls the registered activity identity and final layout. Some activity-type, status-display, button, image-link and timestamp combinations may differ between Discord desktop and mobile.
- An alternate Discord Application ID must be one the user is authorized to use. Uploaded artwork keys are specific to that application; the `appcord` fallback artwork asset must also exist under any alternate ID if the user expects it to appear.
- Launch at sign-in is deliberately disabled in `tauri dev`; test it only in the installed Windows release.
- Windows package signing, Microsoft Store submission, macOS/Linux detectors and cross-platform installers are out of scope for this candidate.

## Release gates — do not publish without all of these

1. Run root and desktop Rust tests and build the Svelte frontend from the reviewed beta.7 source worktree.
2. Build a standalone NSIS installer. Confirm it launches on a clean Windows user account **without Rust, Node.js, or Visual Studio**.
3. Run the scenarios in [desktop/RELEASE_TESTING.md](desktop/RELEASE_TESTING.md), especially explicit consent, focus exclusions, app artwork, presets, Discord client reconnect, hidden-to-tray, quit, sign-in startup and uninstall.
   Also verify Win+D / Show Desktop keeps Custom Presence without showing File Explorer, the switch-delay slider changes actual publish timing, and a Chrome PWA installed *after AppCord starts* resolves to its real app name.
4. Verify the actual Discord client using at least one other viewer account where possible. Record the outcome and any deviations in the release checklist.
5. Review application art/trademark rights, third-party license obligations, Windows package signature/reputation warnings, antivirus results, and documented uninstall behavior.
6. Have the maintainer approve the candidate before merging, tagging, creating a public GitHub release, publishing the installer, or submitting it to Microsoft Store.

**Beta.7 is now available publicly with the outstanding limitations explicitly disclosed. Do not claim clean-install, live Discord certification, or reproducibility until independently verified.**

**Build locally on Windows:**

```powershell
# From the root of your clean AppCord source checkout
git status --short --branch
cargo test --locked --all-targets
cd desktop
npm ci
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run tauri build -- --bundles nsis
```

Find the NSIS installer under `desktop/src-tauri/target/release/bundle/nsis/`. Before installing, quit all running AppCord development instances from the tray to avoid competing Discord activity. Back up `%LOCALAPPDATA%\AppCord\config.json` before testing installer upgrades; do not delete or overwrite the user's existing configuration as a cleanup step.
