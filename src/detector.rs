#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForegroundApp {
    pub id: String,
    pub display_name: String,
    /// Heuristic only: users can always override this classification.
    pub likely_game: bool,
}

/// Distinguish a genuinely unfocused, interactive desktop from a locked,
/// secure or unreadable foreground state for foreground-aware callers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForegroundObservation {
    App(ForegroundApp),
    InteractiveNoWindow,
    /// The regular unlocked desktop has a foreground window but its owning
    /// process is momentarily unreadable (e.g. during a shell UI transition).
    /// This is not equivalent to a locked or secure desktop.
    TransientUnreadable,
    Unavailable,
}

/// Avoid reading window titles or content, and fail closed if Windows cannot
/// confirm that the normal user desktop currently receives keyboard input.
#[cfg(windows)]
fn interactive_input_desktop() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop,
        DESKTOP_READOBJECTS, UOI_NAME,
    };
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() { return false; }
        let mut name_buffer = [0u16; 128];
        let mut length = 0u32;
        let read = GetUserObjectInformationW(
            desktop, UOI_NAME, name_buffer.as_mut_ptr().cast(),
            (name_buffer.len() * std::mem::size_of::<u16>()) as u32,
            &mut length,
        );
        CloseDesktop(desktop);
        if read == 0 { return false; }
        let end = name_buffer.iter().position(|ch| *ch == 0).unwrap_or(name_buffer.len());
        input_desktop_is_interactive(&String::from_utf16_lossy(&name_buffer[..end]))
    }
}

fn input_desktop_is_interactive(name: &str) -> bool {
    name.eq_ignore_ascii_case("Default")
}

/// Minimize/Show Desktop can leave no foreground window, even while the
/// interactive desktop is unlocked. A missing window in that state is *not*
/// the same as a failed process lookup, Winlogon desktop, or session lock.
#[cfg(windows)]
pub fn observe_foreground() -> ForegroundObservation {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if !interactive_input_desktop() {
        return ForegroundObservation::Unavailable;
    }
    match foreground() {
        Some(app) => ForegroundObservation::App(app),
        None => unsafe {
            if GetForegroundWindow().is_null() {
                ForegroundObservation::InteractiveNoWindow
            } else {
                // The normal unlocked desktop is active, but Windows has not
                // exposed the foreground process yet. Automatic mode treats
                // this as unavailable; Custom mode does not call this detector.
                ForegroundObservation::TransientUnreadable
            }
        },
    }
}

#[cfg(not(windows))]
pub fn observe_foreground() -> ForegroundObservation {
    ForegroundObservation::Unavailable
}

fn likely_game_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('/', "\\");
    [
        "\\steamapps\\common\\",
        "\\epic games\\",
        "\\gog galaxy\\games\\",
        "\\gog games\\",
        "\\xboxgames\\",
    ]
    .iter()
    .any(|segment| lower.contains(segment))
}

/// Identify Explorer's desktop/taskbar shell without treating folder windows as idle.
fn explorer_shell_identity(executable: &str, class_name: &str) -> Option<&'static str> {
    if executable != "explorer.exe" {
        return None;
    }
    match class_name {
        "Progman" | "WorkerW" => Some(crate::engine::DESKTOP_PRESENCE_ID),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" |
        "NotifyIconOverflowWindow" | "#32768" => Some(crate::engine::SHELL_OVERLAY_ID),
        _ => None,
    }
}

fn readable_name(executable: &str) -> String {
    // Only the public-facing label is normalized: do not modify the stable
    // executable ID used for per-application hiding and custom profiles.
    let known = match executable {
        "devenv.exe" => Some("Visual Studio"),
        "code.exe" => Some("Visual Studio Code"),
        "chatgpt.exe" => Some("ChatGPT"),
        "chrome.exe" => Some("Google Chrome"),
        "msedge.exe" => Some("Microsoft Edge"),
        "firefox.exe" => Some("Firefox"),
        "notepad.exe" => Some("Notepad"),
        "explorer.exe" => Some("File Explorer"),
        "spotify.exe" => Some("Spotify"),
        "whatsapp.root.exe" | "whatsapp.exe" => Some("WhatsApp"),
        _ => None,
    };
    if let Some(name) = known {
        return name.to_owned();
    }

    let stem = executable.strip_suffix(".exe").unwrap_or(executable);
    // Many packaged apps use an internal '.Root' process suffix. Do not
    // display that suffix, or treat it as part of an app's identity.
    let public_stem = stem.strip_suffix(".root").unwrap_or(stem);
    let public_stem = public_stem.strip_suffix(".Root").unwrap_or(public_stem);
    let words = public_stem.split(['.', '_', '-', ' '])
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let mut letters = segment.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() {
        "Unknown application".to_owned()
    } else {
        words
    }
}

#[cfg(windows)]
pub fn foreground() -> Option<ForegroundApp> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
    };

    // Only request the executable image path, never window text or browser content.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path_buffer = [0u16; 32768];
        let mut length = path_buffer.len() as u32;
        let queried = QueryFullProcessImageNameW(
            process, 0, path_buffer.as_mut_ptr(), &mut length,
        );
        CloseHandle(process);
        if queried == 0 || length == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&path_buffer[..length as usize]);
        let executable = path.rsplit(['\\', '/']).next()?.to_lowercase();
        if executable.is_empty() {
            return None;
        }
        // Show Desktop focuses Explorer's shell, not a File Explorer folder.
        // Missing HWNDs stay unknown so lock/secure desktops remain private.
        if executable == "explorer.exe" {
            let mut class_buffer = [0u16; 256];
            let length = GetClassNameW(window, class_buffer.as_mut_ptr(), class_buffer.len() as i32);
            if length > 0 {
                let class_name = String::from_utf16_lossy(&class_buffer[..length as usize]);
                if let Some(id) = explorer_shell_identity(&executable, &class_name) {
                    return Some(ForegroundApp {
                        id: id.to_owned(),
                        display_name: if id == crate::engine::DESKTOP_PRESENCE_ID {
                            "Desktop"
                        } else {
                            "Windows shell overlay"
                        }.to_owned(),
                        likely_game: false,
                    });
                }
            }
        }
        // Chrome hosts both ordinary browser windows and installed web apps.
        // A window-level application identity can distinguish an installed
        // PWA without inspecting its title or any page or browser content.
        // Use Windows' user-facing Start-menu app name where the foreground
        // window advertises a matching application ID. This works for some
        // packaged desktop apps as well as installed Chrome PWAs.
        if let Some(identity) =
            crate::windows_web_app::identify_window_app(window, &executable)
        {
            return Some(ForegroundApp {
                likely_game: likely_game_path(&path),
                ..identity
            });
        }
        Some(ForegroundApp {
            display_name: readable_name(&executable),
            id: executable,
            likely_game: likely_game_path(&path),
        })
    }
}

#[cfg(not(windows))]
pub fn foreground() -> Option<ForegroundApp> {
    // A future platform adapter can replace this deliberately unsupported fallback.
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_windows_game_library_paths_are_classified_without_retaining_the_path() {
        assert!(likely_game_path(r"C:\Program Files (x86)\Steam\steamapps\common\Hades\Hades.exe"));
        assert!(likely_game_path(r"D:\Epic Games\Fortnite\FortniteClient.exe"));
        assert!(likely_game_path(r"E:\XboxGames\Some Game\Content\game.exe"));
        assert!(!likely_game_path(r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
    }

    #[test]
    fn only_the_normal_input_desktop_is_interactive() {
        assert!(input_desktop_is_interactive("Default"));
        assert!(input_desktop_is_interactive("default"));
        for name in ["", "Winlogon", "Screen-saver", "Secure", "Default-other"] {
            assert!(!input_desktop_is_interactive(name));
        }
    }

    #[test]
    fn desktop_shell_is_not_a_folder_or_secure_window() {
        for class in ["Progman", "WorkerW"] {
            assert_eq!(explorer_shell_identity("explorer.exe", class), Some(crate::engine::DESKTOP_PRESENCE_ID));
        }
        for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "#32768"] {
            assert_eq!(explorer_shell_identity("explorer.exe", class), Some(crate::engine::SHELL_OVERLAY_ID));
        }
        for class in ["CabinetWClass", "ExploreWClass", "LockApp"] {
            assert_eq!(explorer_shell_identity("explorer.exe", class), None);
        }
        assert_eq!(explorer_shell_identity("lockapp.exe", "Progman"), None);
    }

    #[test]
    fn visual_studio_has_a_readable_display_name() {
        assert_eq!(readable_name("devenv.exe"), "Visual Studio");
        assert_eq!(readable_name("chatgpt.exe"), "ChatGPT");
    }

    #[test]
    fn packaged_apps_do_not_leak_internal_root_suffixes() {
        assert_eq!(readable_name("whatsapp.root.exe"), "WhatsApp");
        assert_eq!(readable_name("WhatsApp.Root.exe"), "WhatsApp");
        assert_eq!(readable_name("sample.root.exe"), "Sample");
        assert_eq!(readable_name("some.app_root.exe"), "Some App Root");
    }

    #[test]
    fn fallback_formats_executable_stems_as_readable_labels_without_window_titles() {
        assert_eq!(readable_name("visual-studio_code.exe"), "Visual Studio Code");
        assert_eq!(readable_name("my.cool_app.exe"), "My Cool App");
        assert_eq!(readable_name(""), "Unknown application");
    }
}
