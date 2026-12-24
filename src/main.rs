use appcord::config::{normalize_id, AppBehavior, Settings};
use appcord::detector;
use appcord::engine::ActivityEngine;
use appcord::icons;
use appcord::icon_discovery::IconResolver;
use appcord::presence::PresenceClient;
use appcord::rules;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn usage() {
    println!(
        "AppCord — foreground application Discord presence (0.1 Windows prototype)\n\
         \n\
         appcord init                    Create local configuration (sharing OFF)\n\
         appcord enable                  Explicitly opt in to activity sharing\n\
         appcord disable                 Disable future sharing (stop running process with Ctrl+C)\n\
         appcord run                     Start detection and Discord updates\n\
         appcord hide <executable>       Exclude an executable, e.g. chrome.exe\n\
         appcord show <executable>       Remove an exclusion\n\
         appcord name <exe> <label>      Set a friendly application name\n\
         appcord state <exe> <text>      Set the activity description\n\
         appcord icons on|off            Enable or disable online app logos\n\
         appcord icon <exe> <url|off|auto>  Configure a public HTTPS icon URL\n\
         appcord delay <seconds>         Set visible-application switch delay (1–30s)\n\
         appcord ignore-games on|off     Suppress detected games by default\n\
         appcord ignore-native on|off    Suppress known native-RPC apps by default\n\
         appcord behavior <exe> <mode>   auto|always|disabled|game|native_rpc\n\
         appcord identify                Identify foreground app after five seconds\n\
         appcord config                  Print configuration location\n\
         \n\
         Changes from another terminal require restarting 'run'.\n\
         This prototype has no tray or GUI yet."
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut settings = Settings::load()?;
    match args.as_slice() {
        [cmd] if cmd == "init" => {
            settings.save()?;
            println!("Configuration: {}", Settings::path()?.display());
            println!("Sharing: {}.", if settings.enabled { "enabled" } else { "disabled" });
        }
        [cmd] if cmd == "enable" => {
            settings.enabled = true;
            settings.save()?;
            println!("Automatic presence enabled. Run 'appcord run' to start.");
        }
        [cmd] if cmd == "disable" => {
            settings.enabled = false;
            settings.save()?;
            println!("Automatic presence disabled for future runs. Stop any existing run with Ctrl+C.");
        }
        [cmd, action] if cmd == "icons" && (action == "on" || action == "off") => {
            settings.online_icons = action == "on";
            settings.save()?;
            println!("Online application icons: {action}. Restart 'run' to apply.");
        }
        [cmd, id, url] if cmd == "icon" => {
            let id = normalize_id(id);
            if id.is_empty() {
                return Err("Application identity cannot be empty".into());
            }
            if url != "off" && url != "auto" && !icons::valid_public_image_url(url) {
                return Err("Icon must be 'off', 'auto', or a public HTTPS image URL".into());
            }
            let profile = settings.profiles.entry(id.clone()).or_default();
            profile.icon = if url == "auto" { None } else { Some(url.clone()) };
            settings.save()?;
            println!("Updated icon for {id}. Restart 'run' to apply.");
        }
        [cmd, action] if cmd == "ignore-games" && (action == "on" || action == "off") => {
            settings.ignore_games = action == "on";
            settings.save()?;
            println!("Ignore detected games: {action}. Restart 'run' to apply.");
        }
        [cmd, action] if cmd == "ignore-native" && (action == "on" || action == "off") => {
            settings.ignore_native_rpc = action == "on";
            settings.save()?;
            println!("Ignore known native-RPC apps: {action}. Restart 'run' to apply.");
        }
        [cmd, id, mode] if cmd == "behavior" => {
            let id = normalize_id(id);
            let behavior = match mode.as_str() {
                "auto" => AppBehavior::Auto,
                "always" => AppBehavior::Always,
                "disabled" => AppBehavior::Disabled,
                "game" => AppBehavior::Game,
                "native_rpc" => AppBehavior::NativeRpc,
                _ => return Err("Behavior must be auto, always, disabled, game, or native_rpc".into()),
            };
            settings.profiles.entry(id.clone()).or_default().behavior = behavior;
            settings.save()?;
            println!("Updated behavior for {id}. Restart 'run' to apply.");
        }
        [cmd, seconds] if cmd == "delay" => {
            let seconds: u64 = seconds.parse().map_err(|_| "Delay must be a whole number of seconds from 1 to 30")?;
            if !(1..=30).contains(&seconds) {
                return Err("Delay must be from 1 to 30 seconds".into());
            }
            settings.debounce_ms = seconds * 1000;
            settings.save()?;
            println!("Switch delay: {seconds}s. Restart 'run' to apply.");
        }
        [cmd] if cmd == "identify" => {
            #[cfg(windows)]
            {
                println!("Switch to the app you want to identify within five seconds...");
                std::thread::sleep(Duration::from_secs(5));
                if let Some(app) = detector::foreground() {
                    println!("Application identity: {}", app.id);
                    println!("Display name: {}", app.display_name);
                    println!("Use the identity with 'name', 'hide', or 'show' if needed.");
                } else {
                    println!("Foreground application not identifiable.");
                }
            }
            #[cfg(not(windows))]
            {
                println!("Foreground detection is currently Windows-only.");
            }
        }
        [cmd] if cmd == "config" => {
            println!("{}", Settings::path()?.display());
        }
        [cmd, id] if cmd == "hide" || cmd == "show" => {
            let id = normalize_id(id);
            if id.is_empty() {
                return Err("Executable name cannot be empty".into());
            }
            if cmd == "hide" {
                settings.hidden.insert(id.clone());
                println!("Hidden: {id}");
            } else {
                settings.hidden.remove(&id);
                println!("Visible: {id}");
            }
            settings.save()?;
        }
        [cmd, id, value @ ..] if (cmd == "name" || cmd == "state") && !value.is_empty() => {
            let id = normalize_id(id);
            let value = value.join(" ").trim().to_owned();
            if id.is_empty() || value.is_empty() {
                return Err("Executable and configured value cannot be empty".into());
            }
            let profile = settings.profiles.entry(id.clone()).or_default();
            if cmd == "name" {
                profile.name = Some(value);
            } else {
                profile.state = Some(value);
            }
            settings.save()?;
            println!("Updated profile for {id}. Restart 'run' to apply.");
        }
        [cmd] if cmd == "run" => run(settings)?,
        _ => usage(),
    }
    Ok(())
}

fn run(settings: Settings) -> Result<(), Box<dyn Error>> {
    #[cfg(not(windows))]
    {
        let _ = settings;
        return Err("Foreground detection is implemented only for Windows in this prototype".into());
    }
    #[cfg(windows)]
    {
        if !settings.enabled {
            println!("Sharing is disabled. Run 'appcord enable' first.");
            return Ok(());
        }
        let running = Arc::new(AtomicBool::new(true));
        let signal = Arc::clone(&running);
        ctrlc::set_handler(move || signal.store(false, Ordering::SeqCst))?;

        let mut engine = ActivityEngine::new(
            Duration::from_millis(settings.debounce_ms.clamp(1000, 30_000))
        );
        let mut presence = PresenceClient::new(&settings.discord_application_id);
        let icons = IconResolver::new();
        if settings.online_icons { icons.refresh(false); }
        println!("AppCord is running. Press Ctrl+C to stop and clear its presence.");

        while running.load(Ordering::SeqCst) {
            let now = Instant::now();
            let foreground = detector::foreground();
            let is_discord = foreground.as_ref().is_some_and(|app| matches!(
                app.id.as_str(),
                "discord.exe" | "discordptb.exe" | "discordcanary.exe"
            ));
            let unix_seconds = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            let selected = if is_discord {
                // Discord is a special, generic-only presence, irrespective
                // of the old inspection-grace configuration. Do not retain
                // or reveal the prior foreground app while Discord is focused.
                Some(engine.show_desktop(unix_seconds))
            } else {
                let seen = foreground
                    .filter(|app| settings.is_visible(&app.id))
                    .filter(|app| rules::should_publish(app, &settings));
                engine.observe(seen, now, unix_seconds)
            };
            let icon_url = selected.as_ref().and_then(|app| icons.resolve(app, &settings));
            presence.sync_with_icon(selected.as_ref(), &settings, now, icon_url.as_deref());
            std::thread::sleep(Duration::from_millis(settings.poll_ms.clamp(250, 5000)));
        }
        presence.shutdown();
        println!("AppCord stopped.");
        Ok(())
    }
}
