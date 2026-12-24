# AppCord

A privacy-first Discord Rich Presence updater based on your **foreground Windows application**, by Northwind Lab.

## Windows beta 0.5.0-beta.8

The current public Windows x64 NSIS installer is [AppCord beta.8](https://appcord.northwind-lab.com/AppCord_0.5.0-beta.8_x64-setup.exe), published November 30, 2026.

**SHA-256:** `C3D2C1BCF1440CBD4B753D9113E83989E0053BB6F2EE75F1756EFADA1621360D` · **Size:** 3,052,113 bytes. The installer is unsigned; Windows SmartScreen or Smart App Control may warn or block it. Do not disable system protections.

**Verification:** Core, desktop and installer CI passed for the shipped beta.8 revision; six website tests passed and the beta.7-to-beta.8 upgrade preserved configuration. The public download was independently rehashed and its Windows version metadata verified. Independent clean-account installation, full interactive Discord/tray acceptance, uninstall testing and reproducible builds remain unverified. [Beta.7](https://appcord.northwind-lab.com/AppCord_0.5.0-beta.7_x64-setup.exe) remains available for rollback.

**Source provenance:** The distributed beta.8 installer was built from `1843ba785dd8bcf6f33046a167066bd5f63da264`. The reconciled desktop source preserves its implementation, manifests and dependency lockfiles. Review builds are unsigned and do not replace the published installer.

The beta.9 source candidate adds MIT licensing for original code and bundled original artwork, with separate trademark protection. See [LICENSE](LICENSE), [TRADEMARKS.md](TRADEMARKS.md), [third-party notices](THIRD_PARTY_NOTICES.md), and [privacy policy](PRIVACY.md). Beta.9 is not yet an available signed installer; the public download above is beta.8.

### Launch and package the Windows desktop version

~~~powershell
git status --short --branch
cd desktop
npm ci
npm run tauri dev
~~~

For a **standalone Windows installer** (run on Windows, without another
AppCord instance open):

~~~powershell
cd desktop
npm run tauri build -- --bundles nsis -- --locked
~~~

The NSIS setup executable should appear under
`desktop/src-tauri/target/release/bundle/nsis/`. The installer must be
tested on a clean Windows account before distribution. The development build
**does not allow registering launch at sign-in**, because its target/debug
executable is temporary. Use the installed release to test that setting.
Startup registration is **off by default**; enabling it does not bypass
AppCord's separate explicit Discord activity-sharing consent.

See [Beta 0.5 release notes](BETA_0.5_RELEASE_NOTES.md) and
[Windows release checklist](desktop/RELEASE_TESTING.md) for acceptance
tests, tray shutdown, startup and uninstallation verification.

### macOS and Linux status

**Volunteer testers wanted — not available for download yet.** The shared
Rust core can compile on these platforms, but foreground-app detection
currently returns no application outside Windows. A passing macOS/Linux
core build is not a working Discord presence or an installable desktop
release. We will label future builds **Experimental / volunteer testing**
once platform-specific detection, app startup and functional smoke tests
exist. Do not advertise current macOS/Linux availability.

## Custom Presence and reusable presets (Beta 0.5)

Choose **Automatic**, **Custom**, or **Paused** directly from Overview.
Automatic remains the default on existing and new installations; activity
sharing is still disabled until the user explicitly opts in.

**Custom Presence** is an alternative AppCord Rich Presence activity, **not**
the separate Discord profile custom-status field. AppCord remains the Discord
application title. Users can edit the details, an optional state, a public HTTPS
image URL (or AppCord's own artwork), and an optional elapsed timer. Custom
text and preset names are saved in the same local AppCord settings file.
Create or replace up to 12 named presets, select one from the dashboard, or
open **Saved presets** in the system tray. Switching modes does not require a
new Discord application ID or a separate background worker.

**Custom Presence is independent of foreground-app detection.** Once selected,
the custom activity remains published across app switches, minimized windows,
Win+D, Windows shell overlays, File Explorer, games, native Rich Presence apps
such as SmoothTube, and user-hidden or Disabled applications. These foreground
rules apply only to Automatic mode. AppCord stops its custom activity only when
the user selects Pause, disables activity sharing, or exits AppCord. Its elapsed
session timestamp therefore does not restart because focus changed. Automatic
mode continues to use its existing detection, exclusion, and generic Discord-
focused presence behavior.

**Choosing a custom image URL is an intentional separate choice:** Discord
and the image host can request the artwork even when automatic online icon
discovery is disabled. URLs must be public HTTPS. The AppCord asset key remains
the default when no suitable image is supplied. Do not paste private or
short-lived signed image links.

### Advanced Rich Presence controls (Beta 0.5)

Custom Presence now has a collapsed **Advanced Rich Presence** section to keep
the ordinary automatic experience lightweight. It includes activity name,
Playing / Listening / Watching / Competing, status display field, optional
custom Discord Application ID, details/state links, large and small artwork
with hover text and click-through links, party size, configurable timestamps,
and up to two buttons. Saved presets include these fields.

Discord chooses the final visible application identity from the registered
Developer Portal application. Setting a different Name field does **not**
guarantee that Discord will replace the verified application identity. An
alternate Application ID must belong to an application the user controls; its
assets (including the optional AppCord fallback image key) must be uploaded
to that same application. AppCord disconnects and reconnects its own IPC
client when a custom Application ID is selected.

The timer supports no timestamp, elapsed since the custom session,
elapsed since the last Discord connection, elapsed since AppCord started,
elapsed since the last custom update, or explicit start/end dates entered in
local time. Discord renders timestamps as elapsed or remaining durations rather
than arbitrary live local wall-clock text, so **CustomRP's "your local time"
timestamp is not duplicated**. The current Discord IPC library exposes
Playing, Listening, Watching and Competing; it does not expose Streaming
as a public activity-type variant.

Known transient system foreground applications, including Windows Search
(`SearchHost.exe`), Start Menu and common shell hosts, are treated as transient
shell overlays in **Automatic mode** and retain the active application for up
to 8 seconds before falling back to **Active on Desktop**. Ordinary File
Explorer folder windows (`explorer.exe`) publish as normal applications,
while desktop and taskbar surfaces use the configurable desktop inactivity
timeout (default 15 seconds) before showing **Active on Desktop**. Custom
Presence does not use foreground classification or per-app rules.

Links must use public HTTPS URLs. Discord's client can ignore or render
some fields differently, and the activity's own buttons may not be clickable
from its author's profile. Test these fields on the Discord desktop client
before publishing AppCord as a stable release.

### Browse uploaded Discord artwork

Custom Presence → Advanced Rich Presence → **Large artwork** now contains
the large-image key/URL input directly. Click **Load uploaded assets** to
request the selected Discord application's existing Rich Presence art assets,
then choose **Large** or **Small** on an image. The input remains editable
so external HTTPS artwork or manually entered keys continue to work.

This is a best-effort, user-triggered read of Discord's application-assets
listing, not an account login: no user tokens, bot tokens or client secrets
are requested or stored. If Discord changes or restricts the endpoint, the
picker shows an error and manual asset keys still work. Asset thumbnails use
Discord's public asset CDN. Image assets are scoped to the selected Discord
Application ID; switching IDs requires loading that application's assets.

**Acknowledgment:** The MIT-licensed
[CustomRP](https://github.com/maximmax42/Discord-CustomRP)
inspired the user-facing artwork picker and pointed us to the application
asset-list endpoint. AppCord independently implements the workflow in
Rust/Tauri; it does not bundle CustomRP's Windows Forms interface or
incorporate its C# source. If any CustomRP source is reused verbatim in a
future version, retain its copyright notice and MIT license as required.

### Find artwork for unmatched applications

In **Applications → Find or set icon**, click **Find icon** to browse matches
from the **already downloaded** public icon catalogue. Search terms are matched
locally; AppCord does not send the typed search or installed-program list to
an internet search engine. If no suitable artwork is present, paste a public
HTTPS image address or use AppCord's own logo instead. This manual gallery
requires opting in to online icon discovery under Appearance.

> Beta note: Desktop custom-presence behavior, Windows tray preset switching
> and the installer still require actual Windows + Discord client testing
> before a public release.

## Legacy Windows command-line prototype

## Build and try on Windows

1. Install Visual Studio 2022 or newer (including Visual Studio 2026) with the **Desktop development with C++** workload (MSVC build tools). Install Rust using https://rustup.rs/ and select its MSVC host toolchain. You can build this project in Visual Studio's integrated terminal or Developer PowerShell; this Rust prototype is not a Visual Studio .sln project yet.
2. From the AppCord source root, build and test the command-line prototype:

~~~powershell
cargo build --release --locked
cargo test --locked
~~~

3. Start the **Discord desktop client** and ensure that your Discord activity privacy settings permit sharing your activity.
4. In the same terminal:

~~~powershell
.\target\release\appcord.exe init
.\target\release\appcord.exe enable
.\target\release\appcord.exe run
~~~

5. Focus ordinary desktop apps such as Notepad and Chrome. After about 3 seconds of stable focus, AppCord attempts to publish a consistent **AppCord** activity with the executable's friendly name in its details and an elapsed timer. Brief switches between visible apps keep the previous activity until the new one has remained in focus; excluded or unknown apps immediately clear it. Keep the terminal running; use **Ctrl+C** to clear the AppCord presence and exit.

To exclude an app or customize it, stop AppCord first:

~~~powershell
.\target\release\appcord.exe hide chrome.exe
.\target\release\appcord.exe name notepad.exe "Notepad"
.\target\release\appcord.exe state notepad.exe "Writing notes"
.\target\release\appcord.exe run
~~~

To allow it again, run the command with show instead of hide. Use the config command to print the local settings path.

## Switching behavior and generic Discord presence

With automatic sharing enabled, focusing the **Discord desktop app** immediately
publishes **AppCord / Active on Desktop / AppCord is running** without identifying
Discord or retaining the previous application's name or activity timer.
Unlike the earlier prototype, this generic presence remains while Discord has
focus; the old 15-second inspection-grace preference is obsolete and ignored.
No separate `inspect on` configuration is needed.

When you switch to a visible application, the generic activity remains until
that application has been in focus for your configured switching delay (five
seconds, if you previously ran `delay 5`). Focusing a hidden application
**other than Discord**, or losing the ability to identify the foreground app,
still clears AppCord's own presence immediately. Activity sharing remains
disabled until you explicitly opt in.

To change the delay, stop the running AppCord process with **Ctrl+C** and run:

~~~powershell
.\target\release\appcord.exe delay 5
.\target\release\appcord.exe run
~~~

The allowed switching delay is 1–30 seconds; changing it requires restarting
`run`. The special Discord presence does not reveal which other app you were
using and has no per-application elapsed timer.

## Installed Chrome web applications (Windows)

AppCord now attempts to distinguish **installed Chrome web-app windows** from ordinary Chrome browser windows by reading the foreground window's Windows application identity (AUMID). When Chrome exposes a per-app identity, AppCord looks up its installed display name in Windows' Start menu, and the presence can show **Using ChatGPT** rather than **Using Google Chrome**. This does not inspect Chrome tabs, URLs, documents, browser profile contents or window titles.

The installed app receives its own stable `webapp:...` identity for individual `hide`, `show`, `name` and `state` rules. Hiding `chrome.exe` also hides all installed Chrome apps. Only a known per-app identity is treated as an installed web app; ordinary Chrome windows keep showing Google Chrome.

**Windows/Chrome compatibility varies.** Some Chrome-installed shortcuts or manually created `--app` windows may not expose a distinct app identity, or Windows may not list the app in the Start menu. Such windows still appear as Google Chrome, or as Installed Chrome app when an identity was recognized but no friendly name was found. Detection does not guess from a web-page title.

If your installed app is not named correctly, use the explicit local identity diagnostic:

~~~powershell
.\target\release\appcord.exe identify
~~~

Within five seconds, focus your installed web-app window. AppCord prints its detected **application identity** and friendly name once, without publishing any activity. If it shows a `webapp:...` identity, you can override the display name:

~~~powershell
.\target\release\appcord.exe name "webapp:paste-identity-here" "My Web App"
~~~

Replace the placeholder with the complete identity printed by `identify`, excluding the already-present `webapp:` prefix in the example if copying a full ID. Restart `run` to apply. If the diagnostic reports `chrome.exe`, this browser window does not expose a per-app identity through the current detection method; renaming `chrome.exe` would rename ordinary Chrome, too.

The first detected installed web app may take a few additional seconds to resolve while AppCord loads the Windows Start-menu app-name lookup. It is only queried once per AppCord process and is kept in memory, not uploaded.

## Friendly names for native and packaged Windows applications

AppCord now uses the foreground window's Windows application identity to look up the **user-visible installed app name** in Windows' Start-menu app registry, when that identity is provided and an exact match exists. This also applies to native and packaged apps, not just installed Chrome web apps.

When Windows doesn't expose a matching name, AppCord uses a curated label for common executables and formats remaining executable stems into readable words. In particular, `whatsapp.root.exe` is displayed as **WhatsApp**, and generic internal `.root` suffixes are removed from the *display label only*. The underlying executable identity remains unchanged, so your existing per-app hide/show/name/state settings continue to work.

No OS can guarantee a friendly display name for every third-party process. If an app still displays an internal or misleading label, run `appcord.exe identify` while focusing it, and use `appcord.exe name <identity> "Preferred Name"` for an explicit override. AppCord does not read window titles or browsing content to guess names.

## AppCord logo as the universal presence fallback

When a detected application has no matching public icon, when an online image
fails to resolve, when online icons are off, or while Discord itself is
focused, AppCord uses its own logo in Rich Presence instead of an empty image.
The dashboard uses the same bundled AppCord vector mark as a local fallback.

**One-time setup for Discord:** In the
[Discord Developer Portal](https://discord.com/developers/applications),
open your **AppCord** application, select **Rich Presence → Art Assets**,
upload the AppCord PNG, and register it using the exact lowercase asset key
`appcord`. The registered Rich Presence asset key is distinct from the
application's icon under General Information; optionally set that icon too.
If `appcord` is not uploaded as an Art Asset, Discord may show an empty
or missing large image even though the in-app preview renders correctly.
The bundled local SVG/PNG cannot be passed as a local file path to Discord.

**Applications → Use AppCord icon** skips that app's online image and
selects the AppCord default. Application-specific icons still take
precedence when available; this does not modify another application's
native Rich Presence.

## Automatic application icons (Beta 0.5)

The **Appearance → Automatic online icons** setting is opt-in. When enabled,
AppCord fetches the public `tree.json` index of the
[Homarr Dashboard Icons](https://github.com/homarr-labs/dashboard-icons)
catalogue using **one shared, bounded HTTPS request in a background thread**.
It matches friendly app names locally to exact icon filenames. For example,
an installed app named `Antigravity` can match `antigravity.png` without
being manually registered in AppCord. There are no web search engine queries
and no approximate guesses that might show another product's logo.

The catalogue is cached at `%LOCALAPPDATA%\AppCord\icons-cache.json` on
Windows (or `~/.config/AppCord/icons-cache.json` where applicable), refreshed
at most once every seven days unless you choose **Refresh catalogue**.
Failed refreshes retry no sooner than 15 minutes later and reuse cached
matches while offline. A full refresh clears the per-app match cache.

For individual apps, open **Applications → Find or set icon**. You may use
**Auto**, **Use AppCord icon**, or paste a publicly accessible HTTPS image URL.
These overrides take priority over the catalogue. Selected art is sent
as Discord Rich Presence's external large image URL; Discord and its image
host may observe a request for that icon. The shared catalogue download
does **not** include application names, executable paths, browser pages,
window titles or a list of installed programs. App IDs and matched icon
URLs are cached **only locally**. Turning off online icons stops catalogue
refreshes and image URL publishing, but does not erase the local cache file.

**Limitations:** Not every Windows program is in the public catalogue, and
community artwork can be outdated. Visual Studio and ChatGPT currently retain
two curated image overrides because the catalogue lacked the correct artwork.
The resolver does not scrape arbitrary websites or upload local executable
icons; a local image file by itself cannot be used as a Discord-hosted image.
The dashboard gracefully falls back to the bundled AppCord mark when no online icon
matches. In Discord, the AppCord application artwork is the default when
no remote image is supplied. Discord may reject or cache a remote image even
if the dashboard shows it. All third-party marks belong to their owners;
the catalogue's collection license does not grant additional trademark
permissions.

To enable the equivalent behavior for the legacy command-line prototype,
stop it and run:

~~~powershell
.\target\release\appcord.exe icons on
.\target\release\appcord.exe run
~~~

Use `appcord.exe icon <app-id> <url|auto|off>` to change a per-app icon
via the CLI. The desktop UI applies icon settings without restarting.

## Presentation and updating an existing local copy

The default Discord activity is **AppCord** / **Using ChatGPT** / **Active on desktop**, with elapsed time since ChatGPT gained focus. Use `name chatgpt.exe "ChatGPT"` to customize the application label, or `state chatgpt.exe "Exploring ideas"` to replace the default state. Changes from another terminal require restarting AppCord.

If you already cloned AppCord and initialized the original prototype, stop it with **Ctrl+C**, then run:

~~~powershell
cargo test --locked
cargo build --release --locked
.\target\release\appcord.exe delay 5
.\target\release\appcord.exe run
~~~

Existing local settings created by the earlier prototype are migrated to the new **3,000ms** switching delay if they retained the original **1,500ms** default. A deliberately customized delay other than 1,500ms is preserved. The settings file is not overwritten merely by running AppCord; a later settings command saves the migrated value. Sharing opt-in and app exclusions are preserved.

## Legacy CLI privacy and limitations

The limitations in this section refer to the command-line prototype. The desktop app also has an optional local web remote; see the [remote design and security requirements](docs/local-web-remote-implementation-contract.md).

- Sharing starts **off** and requires the explicit enable command. Settings are local at %LOCALAPPDATA%\AppCord\config.json. There is no server, account or analytics.
- Ordinary Windows applications are identified by lowercase executable basename. Installed Chrome web apps are additionally identified by window-level app identity when available; other packaged apps may still appear under a host process or be undetectable.
- It never retrieves or publishes window titles, browser URLs, documents or full executable paths. Discord receives the special generic-only presence while focused. AppCord and Windows lock UI executables are hidden by default; all other hidden apps continue to clear the presence.
- A hidden, unknown or inaccessible foreground app suspends the previous AppCord presence. However, the MVP has **no real-time settings reload or OS session-lock hook**; do not use it for sensitive activity. Stop it with Ctrl+C before leaving the PC unattended.
- If you use hide, show or disable from another terminal, restart the active run process. These commands change local configuration but do not immediately signal an existing process. A live privacy kill switch belongs in the later desktop UI.
- Online logos require a separate opt-in; they are public image URLs sent to Discord, not local icon files. The RPC payload intentionally keeps the activity title **AppCord**. The current application appears in the details field as **Using {application}**, and the default state is **Active on desktop**. Discord controls the surrounding activity label (such as Playing). AppCord artwork is not configured in this prototype.
- Discord might prioritize other Rich Presence publishers. Connection failures retry after five seconds; periodic updates attempt to recover from a lost client, but reconnection is not immediate.
- The public Discord application ID is 1551866341076762774. No client secret or bot token is required for this local IPC prototype.

## Development

Run cargo test for tests covering settings and application-identity handling, automatic-sharing opt-in, focus debounce, generic Discord presence, exclusion clearing, and the default/custom presence presentation. GitHub Actions compiles and tests the Rust code on Windows, macOS and Linux; **only Windows** has a foreground detector in this version. The current Tauri 2 + Svelte Windows desktop dashboard reuses the modular Rust core; platform adapters and interactive Discord testing are still needed before announcing broader OS support.
