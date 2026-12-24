//! Resolve Windows window-level application identity for installed Chrome PWAs.
//! No window text, browsing URLs, Chrome profile contents, or page titles are read.

use crate::detector::ForegroundApp;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, PCWSTR, w};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu,
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_PublicDesktop, FOLDERID_StartMenu,
    IEnumShellItems, IShellItem, IShellLinkW, KF_FLAG_DONT_VERIFY,
    SHCreateItemFromParsingName, SHGetKnownFolderPath, ShellLink,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

#[link(name = "Propsys")]
extern "system" {
    fn PropVariantToString(
        variant: *const std::ffi::c_void,
        buffer: *mut u16,
        count: u32,
    ) -> i32;
}

const APP_ID_KEY: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

/// Read only the window's application identity. AUMIDs identify applications,
/// not documents or individual browser pages.
fn window_app_id(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd)).ok()?;
        let value = store.GetValue(&APP_ID_KEY).ok()?;
        let mut buffer = [0u16; 512];
        let status = PropVariantToString(
            &value as *const _ as *const std::ffi::c_void,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        );
        if status != 0 {
            return None;
        }
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        let app_id = String::from_utf16(&buffer[..end]).ok()?;
        (!app_id.is_empty()).then_some(app_id)
    }
}

fn is_chrome_web_app(executable: &str, app_id: &str) -> bool {
    // Chrome assigns a per-app AUMID to installed PWAs. Ordinary browser
    // windows continue to be treated as Google Chrome.
    executable == "chrome.exe"
        && app_id.to_ascii_lowercase().starts_with("chrome.")
        && app_id.to_ascii_lowercase().contains("._crx_")
}

/// RAII wrapper for COM apartment initialization on worker threads.
struct ComScope(bool);

impl ComScope {
    fn new() -> Self {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            Self(hr.is_ok())
        }
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Enumerate Windows AppsFolder for application display names and AUMIDs.
fn enumerate_apps_folder(names: &mut HashMap<String, String>) {
    unsafe {
        let Ok(apps_folder): windows::core::Result<IShellItem> =
            SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)
        else {
            return;
        };

        let Ok(enum_items): windows::core::Result<IEnumShellItems> =
            apps_folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return;
        };

        let mut items = [None];
        let mut fetched = 0u32;
        while enum_items.Next(&mut items, Some(&mut fetched)).is_ok() && fetched == 1 {
            if let Some(child_item) = items[0].take() {
                if let Ok(display_pwstr) = child_item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                    let display_name = display_pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(display_pwstr.as_ptr() as *const _));

                    if let Ok(parsing_pwstr) = child_item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) {
                        let app_id = parsing_pwstr.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(parsing_pwstr.as_ptr() as *const _));

                        let clean_name = display_name.trim();
                        let clean_id = app_id.trim().to_ascii_lowercase();
                        if !clean_name.is_empty() && !clean_id.is_empty() {
                            names.insert(clean_id, clean_name.to_owned());
                        }
                    }
                }
            }
        }
    }
}

fn extract_pwa_extension_id_from_args(args: &str) -> Option<String> {
    let lower = args.to_ascii_lowercase();
    let marker = "--app-id=";
    let idx = lower.find(marker)?;
    let rest = &lower[idx + marker.len()..];
    let candidate: String = rest.chars().take(32).collect();
    if candidate.len() == 32 && candidate.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
        Some(candidate)
    } else {
        None
    }
}

fn get_known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        let pwstr = SHGetKnownFolderPath(folder_id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.as_ptr() as *const _));
        path_str.map(PathBuf::from)
    }
}

fn scan_lnk_files(dir: &Path, lnk_paths: &mut Vec<PathBuf>, depth: usize) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            scan_lnk_files(&path, lnk_paths, depth + 1);
        } else if file_type.is_file() {
            if let Some(ext) = path.extension() {
                if ext.eq_ignore_ascii_case("lnk") {
                    lnk_paths.push(path);
                }
            }
        }
    }
}

fn inspect_pwa_shortcut(
    shell_link: &IShellLinkW,
    persist_file: &IPersistFile,
    path: &Path,
) -> Option<(String, String)> {
    use std::os::windows::ffi::OsStrExt;
    let path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    unsafe {
        persist_file.Load(PCWSTR(path_wide.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 512];
        let mut find_data = WIN32_FIND_DATAW::default();
        let _ = shell_link.GetPath(&mut target_buf, &mut find_data, 0);
        let target_len = target_buf.iter().position(|&c| c == 0).unwrap_or(target_buf.len());
        let target_str = String::from_utf16_lossy(&target_buf[..target_len]).to_ascii_lowercase();

        let is_chrome = target_str.ends_with("chrome.exe")
            || target_str.ends_with("chrome_proxy.exe")
            || target_str.ends_with("\\chrome.exe")
            || target_str.ends_with("\\chrome_proxy.exe");
        if !is_chrome {
            return None;
        }

        let mut args_buf = [0u16; 1024];
        shell_link.GetArguments(&mut args_buf).ok()?;
        let args_len = args_buf.iter().position(|&c| c == 0).unwrap_or(args_buf.len());
        let args_str = String::from_utf16_lossy(&args_buf[..args_len]);

        let extension_id = extract_pwa_extension_id_from_args(&args_str)?;
        let stem = path.file_stem()?.to_str()?;
        let name = stem.trim();
        if name.is_empty() {
            return None;
        }

        let app_id = format!("chrome-shortcut._crx_{extension_id}");
        Some((app_id.to_ascii_lowercase(), name.to_owned()))
    }
}

fn enumerate_pwa_shortcuts(names: &mut HashMap<String, String>) {
    let folder_ids = [
        FOLDERID_Programs,
        FOLDERID_CommonPrograms,
        FOLDERID_StartMenu,
        FOLDERID_CommonStartMenu,
        FOLDERID_Desktop,
        FOLDERID_PublicDesktop,
    ];

    let mut roots: Vec<PathBuf> = folder_ids
        .iter()
        .filter_map(get_known_folder_path)
        .collect();

    // Fallbacks via environment variables if any known folder call failed
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(programdata) = std::env::var("PROGRAMDATA") {
        roots.push(PathBuf::from(programdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(userprofile).join("Desktop"));
    }
    if let Ok(public) = std::env::var("PUBLIC") {
        roots.push(PathBuf::from(public).join("Desktop"));
    }

    roots.sort();
    roots.dedup();

    let mut lnk_paths = Vec::new();
    for root in roots {
        if root.is_dir() {
            scan_lnk_files(&root, &mut lnk_paths, 0);
        }
    }
    lnk_paths.sort();
    lnk_paths.dedup();

    unsafe {
        let Ok(shell_link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return;
        };
        let Ok(persist_file) = shell_link.cast::<IPersistFile>() else {
            return;
        };

        for path in lnk_paths {
            if let Some((app_id, name)) = inspect_pwa_shortcut(&shell_link, &persist_file, &path) {
                names.entry(app_id).or_insert(name);
            }
        }
    }
}

/// Read only Windows' public Start-menu app labels and Chrome shortcut names,
/// never browser history, URLs, pages, window titles or profile preferences.
/// A Chrome app installed after AppCord started must NOT be trapped forever
/// behind the previous one-shot cache.
fn query_installed_app_names() -> HashMap<String, String> {
    let _com = ComScope::new();
    let mut names = HashMap::new();
    enumerate_apps_folder(&mut names);
    enumerate_pwa_shortcuts(&mut names);
    names
}

#[derive(Default)]
struct NameCache {
    names: HashMap<String, String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

/// Distinct Chrome AUMIDs may contain profile components not shown by the
/// Start-menu entry. Only fall back to the extension ID if all matching
/// shortcuts agree on one non-generic name; never guess another app's name.
fn pwa_extension_id(aumid: &str) -> Option<&str> {
    let (_, suffix) = aumid.rsplit_once("._crx_")?;
    let extension = suffix.split(['.', '!']).next()?;
    (extension.len() == 32 && extension.bytes().all(|c| (b'a'..=b'p').contains(&c)))
        .then_some(extension)
}

fn lookup_installed_name(names: &HashMap<String, String>, aumid: &str) -> Option<String> {
    let key = aumid.to_ascii_lowercase();
    if let Some(name) = names.get(&key).filter(|name| !name.trim().is_empty()) {
        return Some(name.clone());
    }
    let extension = pwa_extension_id(&key)?;
    let mut matching = names.iter()
        .filter(|(key, name)| pwa_extension_id(key).is_some_and(|id| id == extension)
            && !name.trim().is_empty())
        .map(|(_, name)| name.trim());
    let first = matching.next()?;
    matching.all(|name| name.eq_ignore_ascii_case(first))
        .then(|| first.to_owned())
}

fn installed_app_name(aumid: &str) -> Option<String> {
    static CACHE: OnceLock<Arc<Mutex<NameCache>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Arc::new(Mutex::new(NameCache::default())));
    let mut guard = cache.lock().ok()?;
    let found = lookup_installed_name(&guard.names, aumid);
    if found.is_some() { return found; }

    // A new PWA can appear after the first Start-menu snapshot. Refresh an
    // unknown identity periodically on a background thread: native shell
    // and shortcut enumeration must not stall the Discord IPC worker.
    if !guard.refreshing &&
        guard.refreshed_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
    {
        guard.refreshing = true;
        let shared = Arc::clone(cache);
        std::thread::spawn(move || {
            let names = query_installed_app_names();
            if let Ok(mut guard) = shared.lock() {
                guard.names = names;
                guard.refreshed_at = Some(Instant::now());
                guard.refreshing = false;
            }
        });
    }
    None
}

/// Resolve the window-level AUMID to a Windows Start-menu name where Windows
/// advertises one. Keep ordinary native executable IDs stable so existing
/// per-app exclusions and profile overrides continue to work.
fn resolve_window_identity(
    executable: &str,
    aumid: &str,
    installed_names: &HashMap<String, String>,
) -> Option<ForegroundApp> {
    let normalized = aumid.to_ascii_lowercase();
    if is_chrome_web_app(executable, aumid) {
        return Some(ForegroundApp {
            // Installed Chrome apps require distinct IDs for their per-app rules.
            id: format!("webapp:{normalized}"),
            display_name: lookup_installed_name(installed_names, &normalized)
                .unwrap_or_else(|| "Installed Chrome app".to_owned()),
            likely_game: false,
        });
    }

    // Never mistake an ordinary Chrome tab for an unrelated Start-menu app.
    // For native apps, prefer Windows' actual display name over internal
    // process names such as whatsapp.root.exe when the identity matches.
    lookup_installed_name(installed_names, &normalized).map(|name| ForegroundApp {
        id: executable.to_owned(),
        display_name: name,
        likely_game: false,
    })
}

pub fn identify_window_app(
    window: windows_sys::Win32::Foundation::HWND,
    executable: &str,
) -> Option<ForegroundApp> {
    let aumid = window_app_id(window)?;
    let matched = installed_app_name(&aumid);
    let names = matched.into_iter()
        .map(|name| (aumid.to_ascii_lowercase(), name))
        .collect();
    resolve_window_identity(executable, &aumid, &names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_chrome_web_app_ids_are_classified_as_pwas() {
        assert!(is_chrome_web_app(
            "chrome.exe",
            "Chrome.UserData.Default._crx_abcdefghijk"
        ));
        assert!(!is_chrome_web_app("chrome.exe", "Chrome.UserData.Default"));
        assert!(!is_chrome_web_app(
            "msedge.exe",
            "Chrome.UserData.Default._crx_abcdefghijk"
        ));
        assert!(!is_chrome_web_app("chrome.exe", "example._crx_file"));
    }

    #[test]
    fn packaged_whatsapp_uses_start_menu_name_but_keeps_existing_executable_id() {
        let mut names = HashMap::new();
        names.insert(
            "5319275a.whatsappdesktop_cv1g1gvanyjgm!app".to_owned(),
            "WhatsApp".to_owned(),
        );
        let found = resolve_window_identity(
            "whatsapp.root.exe",
            "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App",
            &names,
        ).unwrap();
        assert_eq!(found.display_name, "WhatsApp");
        assert_eq!(found.id, "whatsapp.root.exe");
    }

    #[test]
    fn unavailable_windows_app_identity_does_not_guess_a_start_menu_name() {
        let mut names = HashMap::new();
        names.insert(
            "packaged.whatsapp!app".to_owned(),
            "WhatsApp".to_owned(),
        );
        assert!(resolve_window_identity(
            "something.root.exe", "unrelated.app!App", &names,
        ).is_none());
    }

    #[test]
    fn chrome_pwa_identity_still_remains_distinct_from_browser() {
        let mut names = HashMap::new();
        names.insert(
            "chrome.userdata.default._crx_abcdef".to_owned(),
            "ChatGPT".to_owned(),
        );
        let found = resolve_window_identity(
            "chrome.exe", "Chrome.UserData.Default._crx_abcdef", &names,
        ).unwrap();
        assert_eq!(found.display_name, "ChatGPT");
        assert_eq!(found.id, "webapp:chrome.userdata.default._crx_abcdef");
    }

    #[test]
    fn chrome_app_name_can_match_shortcut_extension_id_across_profiles() {
        let extension = "abcdefghijklmnopabcdefghijklmnop";
        let mut names = HashMap::new();
        names.insert(
            format!("chrome-shortcut._crx_{extension}"),
            "New Music App".to_owned(),
        );
        let window_aumid = format!("chrome.userdata.profile 2._crx_{extension}");
        assert_eq!(lookup_installed_name(&names, &window_aumid).as_deref(), Some("New Music App"));

        let mut conflicting = HashMap::new();
        conflicting.insert(
            format!("chrome-shortcut._crx_{extension}"),
            "New Music App".to_owned(),
        );
        conflicting.insert(
            format!("chrome.other._crx_{extension}"),
            "Other App".to_owned(),
        );
        assert!(lookup_installed_name(&conflicting, &window_aumid).is_none());
    }

    #[test]
    fn extract_pwa_extension_id_correctly_parses_chrome_arguments() {
        let ext = "abcdefghijklmnopabcdefghijklmnop";
        let args = format!("--profile-directory=Default --app-id={ext} --flag");
        assert_eq!(extract_pwa_extension_id_from_args(&args), Some(ext.to_string()));

        let mixed_case = format!("--APP-ID=ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP");
        assert_eq!(extract_pwa_extension_id_from_args(&mixed_case), Some(ext.to_string()));

        assert_eq!(extract_pwa_extension_id_from_args("--app-id=short"), None);
        assert_eq!(extract_pwa_extension_id_from_args("--other-flag=123"), None);
    }

    #[test]
    fn runtime_source_contains_no_process_spawning() {
        let source = include_str!("windows_web_app.rs");
        // Construct search tokens dynamically to ensure test code itself
        // contains no literal invocation patterns.
        let ps_token = format!("power{}", "shell");
        let cmd_token = format!("cmd{}", ".exe");
        let proc_token = format!("Command{}", "::new");
        let cp_token = format!("Create{}", "Process");

        assert!(!source.contains(&ps_token));
        assert!(!source.contains(&cmd_token));
        assert!(!source.contains(&proc_token));
        assert!(!source.contains(&cp_token));
    }

    #[test]
    fn installed_start_app_names_resolve_without_reading_page_titles() {
        let mut names = HashMap::new();
        names.insert(
            "chrome.userdata.default._crx_abcdef".to_owned(),
            "ChatGPT".to_owned(),
        );
        names.insert("notepad".to_owned(), "Notepad".to_owned());

        assert_eq!(
            lookup_installed_name(&names, "chrome.userdata.default._crx_abcdef").as_deref(),
            Some("ChatGPT")
        );
        assert_eq!(
            lookup_installed_name(&names, "Chrome.UserData.Default._crx_abcdef").as_deref(),
            Some("ChatGPT")
        );
        assert_eq!(
            lookup_installed_name(&names, "notepad").as_deref(),
            Some("Notepad")
        );
    }

    #[test]
    fn com_scope_initializes_and_cleans_up_safely() {
        {
            let _scope = ComScope::new();
            // Nested or sequential COM scopes must not panic or leak
            let _scope_inner = ComScope::new();
        }
    }
}
