use std::path::Path;
use std::time::{Duration, Instant};
use std::collections::HashSet;
#[cfg(windows)]
use windows::core::w;
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, FindWindowExW, IsIconic, IsWindowVisible,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, SM_CXSCREEN,
    SM_CYSCREEN, SPI_GETWORKAREA, SWP_NOZORDER, SWP_SHOWWINDOW, SW_MAXIMIZE, SW_RESTORE,
    SW_SHOWMINNOACTIVE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::pattern::{extract_target_propositions, matches_pattern};
#[cfg(windows)]
use crate::send_hotkey;

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(
        eventMin: u32,
        eventMax: u32,
        hmodWinEventProc: *mut std::ffi::c_void,
        pfnWinEventProc: Option<unsafe extern "system" fn(
            *mut std::ffi::c_void,
            u32,
            HWND,
            i32,
            i32,
            u32,
            u32,
        )>,
        idProcess: u32,
        idThread: u32,
        dwFlags: u32,
    ) -> *mut std::ffi::c_void;
    fn UnhookWinEvent(hWinEventHook: *mut std::ffi::c_void) -> windows::Win32::Foundation::BOOL;
}

#[cfg(windows)]
static WINDOW_EVENT_NOTIFIER: (std::sync::Mutex<u64>, std::sync::Condvar) =
    (std::sync::Mutex::new(0), std::sync::Condvar::new());

#[cfg(windows)]
static MENU_EVENT_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(windows)]
pub fn get_menu_event_counter() -> u64 {
    MENU_EVENT_COUNTER.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(not(windows))]
pub fn get_menu_event_counter() -> u64 { 0 }

#[cfg(windows)]
static WIN_EVENT_HOOK_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
pub fn notify_window_event() {
    let (lock, cvar) = &WINDOW_EVENT_NOTIFIER;
    if let Ok(mut gen) = lock.lock() {
        *gen = gen.wrapping_add(1);
        cvar.notify_all();
    }
}

#[cfg(windows)]
unsafe extern "system" fn win_event_proc(
    _hook: *mut std::ffi::c_void,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    const EVENT_SYSTEM_MENUSTART: u32 = 0x0004;
    const EVENT_SYSTEM_MENUPOPUPEND: u32 = 0x0007;

    if (EVENT_SYSTEM_MENUSTART..=EVENT_SYSTEM_MENUPOPUPEND).contains(&event) {
        MENU_EVENT_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        notify_window_event();
        return;
    }

    const OBJID_WINDOW: i32 = 0;
    if id_object == OBJID_WINDOW && !hwnd.0.is_null() {
        notify_window_event();
    }
}

#[cfg(windows)]
pub fn ensure_window_event_hook() {
    if WIN_EVENT_HOOK_STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }

    std::thread::Builder::new()
        .name("win_event_hook_worker".to_string())
        .spawn(move || {
            const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
            const EVENT_SYSTEM_MENUSTART: u32 = 0x0004;
            const EVENT_SYSTEM_MENUPOPUPEND: u32 = 0x0007;
            const EVENT_OBJECT_CREATE: u32 = 0x8000;
            const EVENT_OBJECT_SHOW: u32 = 0x8002;
            const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
            const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;

            unsafe {
                let hook_fg = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    std::ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    flags,
                );

                let hook_menu = SetWinEventHook(
                    EVENT_SYSTEM_MENUSTART,
                    EVENT_SYSTEM_MENUPOPUPEND,
                    std::ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    flags,
                );

                let hook_create = SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_SHOW,
                    std::ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    flags,
                );

                let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
                while windows::Win32::UI::WindowsAndMessaging::GetMessageW(
                    &mut msg,
                    HWND(std::ptr::null_mut()),
                    0,
                    0,
                ).as_bool() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                    windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
                }

                if !hook_fg.is_null() {
                    let _ = UnhookWinEvent(hook_fg);
                }
                if !hook_menu.is_null() {
                    let _ = UnhookWinEvent(hook_menu);
                }
                if !hook_create.is_null() {
                    let _ = UnhookWinEvent(hook_create);
                }
            }
        })
        .expect("Échec du lancement du worker win_event_hook");
}

#[cfg(not(windows))]
pub fn ensure_window_event_hook() {}

#[derive(Default, Clone, Debug)]
pub struct ZoneOverlayInfo {
    pub index: usize,
    pub title: String,
    pub rect: [i32; 4],
    pub is_focused: bool,
}

/// Vérifie si un titre de fenêtre est compréhensible et naturel pour un être humain
/// (rejette les titres vides, les purs chiffres/identifiants, les adresses hexadécimales et fenêtres internes).
pub fn is_human_friendly_window_title(title: &str) -> bool {
    let t = title.trim();
    if t.is_empty() {
        return false;
    }
    // Rejeter les chaînes ne contenant aucune lettre alphabétique (purs chiffres, symboles, séparateurs, IDs)
    if !t.chars().any(|c| c.is_alphabetic()) {
        return false;
    }
    let lower = t.to_lowercase();
    if lower == "default ime"
        || lower == "msctfime ui"
        || lower == "cicerouiwndframe"
        || lower == "program manager"
        || lower == "n/a"
        || lower == "null"
        || lower == "undefined"
        || lower == "applicationframewindow"
        || lower == "applicationframehost"
        || lower == "fenêtre"
        || lower == "fenetre"
        || lower == "window"
    {
        return false;
    }
    // Identifiants hexadécimaux ou HWND (ex: "0x12fa3", "hwnd(12345)", "window 0x...")
    if lower.starts_with("0x") && lower[2..].chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    if lower.starts_with("hwnd(") || lower.starts_with("hwnd ") || lower.starts_with("window 0x") {
        return false;
    }
    // Token hexadécimal pur d'au moins 6 caractères avec au moins un chiffre
    if t.len() >= 6 && t.chars().all(|c| c.is_ascii_hexdigit()) && t.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    true
}

/// Extrait le nom lisible de l'application à partir du nom d'exécutable (sans l'extension .exe et avec alias conviviaux).
pub fn clean_process_name(exe_name: &str) -> String {
    let name = Path::new(exe_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_name);
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .trim();
    if stem.is_empty() || stem.eq_ignore_ascii_case("inconnu") || stem.eq_ignore_ascii_case("unknown") {
        return String::new();
    }
    let s_lower = stem.to_lowercase();
    let friendly = match s_lower.as_str() {
        "msedge" => "Microsoft Edge",
        "chrome" => "Google Chrome",
        "firefox" => "Mozilla Firefox",
        "brave" => "Brave",
        "opera" | "opera_gx" => "Opera",
        "vivaldi" => "Vivaldi",
        "code" | "code - oss" => "Visual Studio Code",
        "devenv" => "Visual Studio",
        "windowsterminal" | "wt" => "Terminal Windows",
        "cmd" => "Invite de commandes",
        "powershell" | "pwsh" => "PowerShell",
        "explorer" => "Explorateur de fichiers",
        "notepad" => "Bloc-notes",
        "taskmgr" => "Gestionnaire des tâches",
        "systemsettings" | "applicationframehost" => "Paramètres Windows",
        "calculatorapp" | "calc" => "Calculatrice",
        "spotify" => "Spotify",
        "discord" => "Discord",
        "slack" => "Slack",
        "teams" | "ms-teams" => "Microsoft Teams",
        "steam" | "steamwebhelper" => "Steam",
        "vlc" => "VLC Media Player",
        "obs64" | "obs" => "OBS Studio",
        "mspaint" => "Paint",
        "thunderbird" => "Thunderbird",
        "outlook" => "Outlook",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "idea64" | "idea" => "IntelliJ IDEA",
        "rustrover64" | "rustrover" => "RustRover",
        "clion64" | "clion" => "CLion",
        "pycharm64" | "pycharm" => "PyCharm",
        "rider64" | "rider" => "Rider",
        "webstorm64" | "webstorm" => "WebStorm",
        "sublime_text" => "Sublime Text",
        "cursor" => "Cursor",
        "zed" => "Zed",
        "telegram" => "Telegram",
        "whatsapp" => "WhatsApp",
        _ => stem,
    };
    if friendly == stem {
        let mut chars = stem.chars();
        if let Some(first) = chars.next() {
            if first.is_lowercase() {
                first.to_uppercase().collect::<String>() + chars.as_str()
            } else {
                stem.to_string()
            }
        } else {
            stem.to_string()
        }
    } else {
        friendly.to_string()
    }
}

/// Résout un titre de fenêtre humainement compréhensible : conserve le titre s'il est valide,
/// sinon utilise le nom du processus sans son extension.
pub fn resolve_human_friendly_window_title(title: &str, exe_name: &str) -> String {
    let trimmed = title.trim();
    if is_human_friendly_window_title(trimmed) {
        trimmed.to_string()
    } else {
        let proc_name = clean_process_name(exe_name);
        if !proc_name.is_empty() {
            proc_name
        } else {
            "Fenêtre".to_string()
        }
    }
}

/// Extrait le meilleur nom d'affichage pour une fenêtre Windows (GetWindowText, Child UWP, UIA ou processus)
#[cfg(windows)]
pub fn fetch_window_display_title(hwnd: HWND, exe_name: &str, raw_class_name: &str) -> String {
    // 1. Essai de lecture GetWindowText standard
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    let mut title = if length > 0 {
        let mut buf = vec![0u16; (length + 1) as usize];
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied > 0 {
            String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    // 2. Fenêtres hôtes UWP (ApplicationFrameWindow pour Paramètres, Calculatrice, Store...)
    if (title.is_empty() || !is_human_friendly_window_title(&title)) && raw_class_name.eq_ignore_ascii_case("ApplicationFrameWindow") {
        unsafe {
            if let Ok(core_hwnd) = FindWindowExW(hwnd, HWND(std::ptr::null_mut()), w!("Windows.UI.Core.CoreWindow"), None) {
                if !core_hwnd.0.is_null() {
                    let core_len = GetWindowTextLengthW(core_hwnd);
                    if core_len > 0 {
                        let mut cbuf = vec![0u16; (core_len + 1) as usize];
                        let copied = GetWindowTextW(core_hwnd, &mut cbuf);
                        if copied > 0 {
                            let c_title = String::from_utf16_lossy(&cbuf[..copied as usize]).trim().to_string();
                            if is_human_friendly_window_title(&c_title) {
                                title = c_title;
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Si toujours non concluant, interroger UI Automation pour récupérer le Name racine
    if title.is_empty() || !is_human_friendly_window_title(&title) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
                if let Ok(elem) = uia.ElementFromHandle(hwnd) {
                    if let Ok(name_bstr) = elem.CurrentName() {
                        let uia_name = name_bstr.to_string().trim().to_string();
                        if is_human_friendly_window_title(&uia_name) {
                            title = uia_name;
                        }
                    }
                }
            }
        }
    }

    resolve_human_friendly_window_title(&title, exe_name)
}

#[cfg(windows)]
pub fn is_window_hung(hwnd: HWND) -> bool {
    extern "system" {
        fn IsHungAppWindow(hwnd: HWND) -> BOOL;
    }
    if hwnd.0.is_null() {
        return false;
    }
    unsafe { IsHungAppWindow(hwnd).as_bool() }
}

#[cfg(windows)]
pub fn is_window_cloaked(hwnd: HWND) -> bool {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: HWND,
            dwAttribute: u32,
            pvAttribute: *mut std::ffi::c_void,
            cbAttribute: u32,
        ) -> windows::core::HRESULT;
    }
    const DWMWA_CLOAKED: u32 = 14;
    let mut cloaked: u32 = 0;
    unsafe {
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        hr.is_ok() && cloaked != 0
    }
}

#[cfg(windows)]
pub fn is_window_visible_on_screen(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || is_window_hung(hwnd) {
        return false;
    }
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
    }
    if is_window_cloaked(hwnd) {
        return false;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r).is_err() } {
        return false;
    }
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    w > 10 && h > 10
}

/// Indique si la fenêtre au premier plan est en plein écran complet (visionnage de film, YouTube, Netflix, jeu)
#[cfg(windows)]
pub fn is_foreground_window_fullscreen() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() || is_window_hung(fg) {
        return false;
    }
    let (pid, _) = get_window_process_info(fg);
    if pid == std::process::id() {
        return false;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(fg, &mut r).is_ok() } {
        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let win_w = r.right - r.left;
        let win_h = r.bottom - r.top;
        return r.left <= 0 && r.top <= 0 && win_w >= sw && win_h >= sh;
    }
    false
}

#[cfg(not(windows))]
pub fn is_foreground_window_fullscreen() -> bool {
    if let Some(rect) = get_active_window_rect() {
        let mon_w = 1920;
        let mon_h = 1080;
        let w = rect[2] - rect[0];
        let h = rect[3] - rect[1];
        rect[0] <= 0 && rect[1] <= 0 && w >= mon_w && h >= mon_h
    } else {
        false
    }
}

#[cfg(not(windows))]
pub fn is_window_visible_on_screen(_target: impl std::fmt::Display) -> bool {
    true
}

#[cfg(windows)]
pub fn is_terminal_window(hwnd: HWND, title: &str) -> bool {
    let (_pid, exe_name) = get_window_process_info(hwnd);
    let exe_lower = exe_name.to_lowercase();
    let title_lower = title.to_lowercase();

    if exe_lower.contains("putty")
        || exe_lower.contains("kitty")
        || exe_lower.contains("cmd")
        || exe_lower.contains("powershell")
        || exe_lower.contains("pwsh")
        || exe_lower.contains("windowsterminal")
        || exe_lower.contains("wt")
        || exe_lower.contains("bash")
        || exe_lower.contains("mintty")
        || exe_lower.contains("conemu")
        || exe_lower.contains("alacritty")
        || exe_lower.contains("wezterm")
    {
        return true;
    }

    if title_lower.contains("putty")
        || title_lower.contains("terminal")
        || title_lower.contains("invite de commandes")
        || title_lower.contains("powershell")
        || title_lower.contains("bash")
    {
        return true;
    }

    unsafe {
        let mut class_buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]).to_lowercase();
            if class_name.contains("putty")
                || class_name.contains("consolewindowclass")
                || class_name.contains("mintty")
                || class_name.contains("virtualconsoleclass")
            {
                return true;
            }
        }
    }
    false
}

#[cfg(windows)]
pub fn is_windows_terminal(hwnd: HWND) -> bool {
    let (_pid, exe) = get_window_process_info(hwnd);
    let exe_lower = exe.to_lowercase();
    if exe_lower.contains("windowsterminal") || exe_lower == "wt.exe" {
        return true;
    }
    unsafe {
        let mut class_buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]).to_lowercase();
            if class_name.contains("cascadia") {
                return true;
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_windows_terminal(_hwnd: ()) -> bool {
    false
}

#[cfg(windows)]
pub fn is_putty_window(hwnd: HWND) -> bool {
    unsafe {
        let mut class_buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]).to_lowercase();
            if class_name.contains("putty") {
                return true;
            }
        }
    }
    let (_pid, exe) = get_window_process_info(hwnd);
    let exe_lower = exe.to_lowercase();
    exe_lower.contains("putty") || exe_lower.contains("kitty")
}

#[cfg(not(windows))]
pub fn is_putty_window(_hwnd: ()) -> bool {
    false
}

/// Extrait le nom de fichier actif depuis le titre d'une fenêtre d'éditeur (ex: "projet – main.rs" -> "main.rs").
pub fn extract_filename_from_title(title: &str) -> Option<String> {
    const KNOWN_EXTS: &[&str] = &[
        "rs", "toml", "json", "md", "txt", "js", "ts", "tsx", "jsx", "py", "java", "c", "cpp",
        "h", "hpp", "cs", "go", "html", "css", "scss", "yaml", "yml", "sh", "bat", "cmd", "ps1",
        "sql", "env", "lock", "properties", "gradle", "xml", "kt", "kts", "dart", "php", "rb", "lua",
    ];

    let segments: Vec<&str> = title.split(|c: char| c == '–' || c == '—' || c == '-' || c == '|' || c == ':').collect();

    for seg in segments.iter().rev() {
        let clean = seg.trim().trim_start_matches(['●', '*', '•']).trim();
        let candidate_path = Path::new(clean);
        if let Some(ext) = candidate_path.extension().and_then(|e| e.to_str()) {
            if KNOWN_EXTS.iter().any(|k| ext.eq_ignore_ascii_case(k)) {
                let fname = candidate_path.file_name().and_then(|n| n.to_str()).unwrap_or(clean);
                return Some(fname.to_string());
            }
        }

        for word in clean.split_whitespace() {
            let w_clean = word.trim_matches(|c: char| c == '[' || c == ']' || c == '(' || c == ')' || c == '"' || c == '\'');
            let p = Path::new(w_clean);
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if KNOWN_EXTS.iter().any(|k| ext.eq_ignore_ascii_case(k)) {
                    let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or(w_clean);
                    return Some(fname.to_string());
                }
            }
        }
    }
    None
}

/// Vérifie si l'exécutable correspond à un véritable navigateur Web
pub fn is_browser_executable(exe: &str) -> bool {
    let lower = exe.to_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        name,
        "chrome"
            | "google-chrome"
            | "google-chrome-stable"
            | "msedge"
            | "firefox"
            | "brave"
            | "brave-browser"
            | "opera"
            | "opera_gx"
            | "vivaldi"
            | "arc"
            | "chromium"
            | "waterfox"
            | "librewolf"
            | "zen"
            | "thorium"
            | "floorp"
            | "ladybird"
    )
}

#[cfg(windows)]
pub fn is_editor_window(_hwnd: HWND, title: &str, exe_name: &str) -> bool {
    if is_browser_executable(exe_name) {
        return false;
    }
    let exe_lower = exe_name.to_lowercase();
    let title_lower = title.to_lowercase();

    exe_lower.contains("idea")
        || exe_lower.contains("rustrover")
        || exe_lower.contains("clion")
        || exe_lower.contains("pycharm")
        || exe_lower.contains("rider")
        || exe_lower.contains("webstorm")
        || exe_lower.contains("goland")
        || exe_lower.contains("phpstorm")
        || exe_lower.contains("rubymine")
        || exe_lower.contains("code")
        || exe_lower.contains("vscodium")
        || exe_lower.contains("cursor")
        || exe_lower.contains("sublime")
        || exe_lower.contains("zed")
        || exe_lower.contains("notepad")
        || exe_lower.contains("devenv")
        || title_lower.contains("intellij")
        || title_lower.contains("rustrover")
        || title_lower.contains("visual studio")
        || title_lower.contains("sublime text")
        || title_lower.contains("bloc-notes")
        || title_lower.contains("notepad")
        || extract_filename_from_title(title).is_some()
}

#[cfg(not(windows))]
pub fn is_editor_window(_hwnd: (), title: &str, exe_name: &str) -> bool {
    let exe_lower = exe_name.to_lowercase();
    let title_lower = title.to_lowercase();
    exe_lower.contains("code")
        || exe_lower.contains("cursor")
        || exe_lower.contains("sublime")
        || exe_lower.contains("zed")
        || title_lower.contains("code")
        || extract_filename_from_title(title).is_some()
}

#[cfg(not(windows))]
pub fn is_terminal_window(_id: &str, title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("terminal")
        || t.contains("konsole")
        || t.contains("alacritty")
        || t.contains("kitty")
        || t.contains("wezterm")
        || t.contains("xterm")
        || t.contains("bash")
        || t.contains("zsh")
}

#[cfg(not(windows))]
pub fn is_browser_window(title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("firefox")
        || t.contains("chrome")
        || t.contains("chromium")
        || t.contains("brave")
        || t.contains("edge")
        || t.contains("opera")
        || t.contains("vivaldi")
        || t.contains("safari")
        || t.contains("arc")
        || t.contains("zen")
        || t.contains("waterfox")
        || t.contains("librewolf")
}

#[cfg(not(windows))]
pub fn is_window_hung(_target: impl crate::automation::AsWindowTarget) -> bool {
    false
}

#[cfg(windows)]
pub fn is_toast_notification_window(hwnd: HWND, class_name: &str, title: &str) -> bool {
    let c_lower = class_name.to_lowercase();
    let t_lower = title.to_lowercase();

    if t_lower.contains("notification") || t_lower.contains("toast") {
        return true;
    }

    if c_lower.contains("toast") {
        return true;
    }

    if c_lower == "windows.ui.core.corewindow"
        || c_lower.contains("xamlexplorerhostislandwindow")
        || c_lower.contains("toplevelwindowforoverflowxamlisland")
    {
        let (_pid, exe) = get_window_process_info(hwnd);
        let exe_lower = exe.to_lowercase();
        if exe_lower.contains("shellexperiencehost") || exe_lower.contains("explorer") {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut r).is_ok() } {
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                let wa = get_desktop_work_area();
                // Toasts situés dans le coin inférieur droit de l'écran
                if w >= 150 && w <= 700 && h >= 40 && h <= 600 {
                    if r.right >= wa.right - 100 && r.bottom >= wa.bottom - 650 && r.left >= wa.left + (wa.right - wa.left) / 3 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_toast_notification_window(_hwnd: (), _class_name: &str, _title: &str) -> bool {
    false
}

#[cfg(windows)]
pub fn is_system_tray_or_desktop(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut class_buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut class_buf) };
    if len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]).to_lowercase();
        if class_name == "shell_traywnd"
            || class_name == "shell_secondarytraywnd"
            || class_name == "progman"
            || class_name == "workerw"
        {
            return true;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_system_tray_or_desktop(_hwnd: impl std::fmt::Display) -> bool {
    false
}

#[cfg(windows)]
unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<(HWND, String)>);
    if IsWindowVisible(hwnd).as_bool() {
        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        let class_name = if class_len > 0 {
            String::from_utf16_lossy(&class_buf[..class_len as usize])
        } else {
            String::new()
        };

        let (_pid, exe_name) = get_window_process_info(hwnd);
        let friendly_title = fetch_window_display_title(hwnd, &exe_name, &class_name);

        if is_toast_notification_window(hwnd, &class_name, &friendly_title) {
            let display_title = if is_human_friendly_window_title(&friendly_title) {
                friendly_title.trim().to_string()
            } else {
                "Notification Windows".to_string()
            };
            list.push((hwnd, display_title));
        } else {
            let is_iconic = IsIconic(hwnd).as_bool();
            let mut r = RECT::default();
            let has_rect = GetWindowRect(hwnd, &mut r).is_ok();
            let is_real_window = is_iconic || (has_rect && (r.right - r.left) >= 100 && (r.bottom - r.top) >= 60);
            if is_real_window && (!is_window_cloaked(hwnd) || is_iconic) {
                if !friendly_title.is_empty() && friendly_title != "Program Manager" {
                    list.push((hwnd, friendly_title));
                }
            }
        }
    }
    BOOL(1)
}

#[cfg(windows)]
pub fn list_user_windows() -> Vec<(HWND, String)> {
    let mut list: Vec<(HWND, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_windows_callback), LPARAM(&mut list as *mut _ as isize));
    }
    let current_pid = std::process::id();
    list.into_iter()
        .filter(|(h, title): &(HWND, String)| {
            let t = title.trim();
            if t.is_empty() || t == "Program Manager" {
                return false;
            }
            let (pid, _) = get_window_process_info(*h);
            if pid == current_pid {
                return false;
            }
            let t_lower = t.to_lowercase();
            if t_lower.contains("libertide") {
                return false;
            }
            true
        })
        .collect()
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn AXUIElementCreateSystemWide() -> *mut std::ffi::c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut std::ffi::c_void,
        attribute: *const std::ffi::c_void,
        value: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn AXValueGetValue(value: *mut std::ffi::c_void, the_type: u32, value_ptr: *mut std::ffi::c_void) -> bool;
    fn CFStringCreateWithCString(alloc: *mut std::ffi::c_void, c_str: *const std::os::raw::c_char, encoding: u32) -> *mut std::ffi::c_void;
    fn CFStringGetLength(the_string: *mut std::ffi::c_void) -> isize;
    fn CFStringGetCString(the_string: *mut std::ffi::c_void, buffer: *mut std::os::raw::c_char, buffer_size: isize, encoding: u32) -> bool;
    fn CFGetTypeID(cf: *mut std::ffi::c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFRelease(cf: *mut std::ffi::c_void);
}

#[cfg(target_os = "macos")]
unsafe fn cf_to_string(cf_str: *mut std::ffi::c_void) -> Option<String> {
    if cf_str.is_null() || CFGetTypeID(cf_str) != CFStringGetTypeID() {
        return None;
    }
    let len = CFStringGetLength(cf_str);
    let mut buf = vec![0u8; (len * 4 + 1) as usize];
    if CFStringGetCString(cf_str, buf.as_mut_ptr() as _, buf.len() as isize, 0x08000100 /* UTF-8 */) {
        let cstr = std::ffi::CStr::from_ptr(buf.as_ptr() as _);
        Some(cstr.to_string_lossy().into_owned())
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
unsafe fn copy_ax_attr(elem: *mut std::ffi::c_void, attr: &str) -> Option<*mut std::ffi::c_void> {
    let c = std::ffi::CString::new(attr).ok()?;
    let cf_attr = CFStringCreateWithCString(std::ptr::null_mut(), c.as_ptr(), 0x08000100);
    if cf_attr.is_null() {
        return None;
    }
    let mut val: *mut std::ffi::c_void = std::ptr::null_mut();
    let res = AXUIElementCopyAttributeValue(elem, cf_attr, &mut val);
    CFRelease(cf_attr);
    if res == 0 && !val.is_null() {
        Some(val)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn list_user_windows() -> Vec<(String, String)> {
    crate::automation::collect_switch_candidate_windows()
        .into_iter()
        .map(|c| (c.id.to_string(), c.title))
        .collect()
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn list_user_windows() -> Vec<(String, String)> {
    // 1. Détection native AT-SPI via D-Bus sans shell fork
    let candidates = crate::automation::collect_switch_candidate_windows();
    if !candidates.is_empty() {
        return candidates
            .into_iter()
            .map(|c| (c.id.to_string(), c.title))
            .collect();
    }

    // 2. Repli wmctrl si AT-SPI indisponible
    let output = std::process::Command::new("wmctrl")
        .args(["-l"])
        .output();
    let mut list = Vec::new();
    if let Ok(out) = output {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                let win_id = parts[0].to_string();
                let title = parts[3..].join(" ");
                let t_clean = title.trim();
                if !t_clean.is_empty()
                    && !t_clean.contains("Libertide")
                    && !t_clean.eq_ignore_ascii_case("desktop")
                {
                    list.push((win_id, t_clean.to_string()));
                }
            }
        }
    }
    list
}

#[cfg(not(windows))]
pub fn get_active_x11_window() -> Option<String> {
    let output = std::process::Command::new("xdotool")
        .arg("getactivewindow")
        .output()
        .ok()?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

#[cfg(windows)]
pub fn get_active_window_rect() -> Option<[i32; 4]> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r).is_ok() } {
        Some([r.left, r.top, r.right, r.bottom])
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn get_active_window_rect() -> Option<[i32; 4]> {
    unsafe {
        let system_wide = AXUIElementCreateSystemWide();
        if system_wide.is_null() {
            return None;
        }
        let app = copy_ax_attr(system_wide, "AXFocusedApplication")?;
        CFRelease(system_wide);

        let win = copy_ax_attr(app, "AXFocusedWindow")?;
        CFRelease(app);

        let mut pt = [0.0f64; 2];
        let mut sz = [0.0f64; 2];
        let mut has_pt = false;
        let mut has_sz = false;

        if let Some(pos_val) = copy_ax_attr(win, "AXPosition") {
            if AXValueGetValue(pos_val, 1 /* kAXValueCGPointType */, pt.as_mut_ptr() as _) {
                has_pt = true;
            }
            CFRelease(pos_val);
        }
        if let Some(sz_val) = copy_ax_attr(win, "AXSize") {
            if AXValueGetValue(sz_val, 2 /* kAXValueCGSizeType */, sz.as_mut_ptr() as _) {
                has_sz = true;
            }
            CFRelease(sz_val);
        }
        CFRelease(win);

        if has_pt && has_sz {
            let x = pt[0].round() as i32;
            let y = pt[1].round() as i32;
            let w = sz[0].round() as i32;
            let h = sz[1].round() as i32;
            return Some([x, y, x + w, y + h]);
        }
        None
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn get_active_window_rect() -> Option<[i32; 4]> {
    // 1. Tenter la détection via l'ID X11 actif + wmctrl
    if let Some(active_id) = get_active_x11_window() {
        let parse_id = |s: &str| -> Option<u64> {
            let s = s.trim();
            if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16).ok()
            } else {
                s.parse::<u64>().ok()
            }
        };
        let active_num = parse_id(&active_id);

        if let Ok(output) = std::process::Command::new("wmctrl")
            .args(["-l", "-G"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 6 {
                    let win_id = parts[0];
                    let is_match = win_id.eq_ignore_ascii_case(&active_id)
                        || (active_num.is_some() && parse_id(win_id) == active_num);
                    if is_match {
                        if let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                            parts[2].parse::<i32>(),
                            parts[3].parse::<i32>(),
                            parts[4].parse::<i32>(),
                            parts[5].parse::<i32>(),
                        ) {
                            return Some([x, y, x + w, y + h]);
                        }
                    }
                }
            }
        }
    }

    // 2. Repli AT-SPI
    let windows = crate::automation::collect_switch_candidate_windows();
    windows.first().map(|w| w.rect)
}

#[cfg(not(windows))]
pub fn get_x11_window_properties(win_id: &str) -> (String, String) {
    // Récupère WM_CLASS et _NET_WM_PID via xprop
    let output = std::process::Command::new("xprop")
        .args(["-id", win_id, "WM_CLASS", "_NET_WM_PID"])
        .output();

    let mut class_name = String::new();
    let mut pid_str = String::new();

    if let Ok(out) = output {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("WM_CLASS") {
                if let Some((_, val)) = line.split_once('=') {
                    class_name = val.replace('"', "").trim().to_string();
                }
            } else if line.contains("_NET_WM_PID") {
                if let Some((_, val)) = line.split_once('=') {
                    pid_str = val.trim().to_string();
                }
            }
        }
    }
    (class_name, pid_str)
}

#[cfg(target_os = "macos")]
pub fn get_active_macos_window() -> Option<String> {
    unsafe {
        let system_wide = AXUIElementCreateSystemWide();
        if system_wide.is_null() {
            return None;
        }
        let app = copy_ax_attr(system_wide, "AXFocusedApplication")?;
        CFRelease(system_wide);

        let owner = copy_ax_attr(app, "AXTitle")
            .and_then(|t| {
                let s = cf_to_string(t);
                CFRelease(t);
                s
            })
            .unwrap_or_default();

        let win_title = copy_ax_attr(app, "AXFocusedWindow")
            .and_then(|w| {
                let t = copy_ax_attr(w, "AXTitle").and_then(|val| {
                    let s = cf_to_string(val);
                    CFRelease(val);
                    s
                });
                CFRelease(w);
                t
            })
            .unwrap_or_default();

        CFRelease(app);

        if !owner.is_empty() && !win_title.is_empty() {
            Some(format!("{owner} - {win_title}"))
        } else if !owner.is_empty() {
            Some(owner)
        } else if !win_title.is_empty() {
            Some(win_title)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn get_active_or_best_window(user_windows: &[(String, String)]) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(active) = get_active_macos_window() {
            if let Some((id, _)) = user_windows.iter().find(|(_, title)| title.contains(&active) || active.contains(title)) {
                return Some(id.clone());
            }
            return Some(active);
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    if let Some(active) = get_active_x11_window() {
        // Normaliser l'ID décimal / hexadécimal si nécessaire
        if let Ok(dec_id) = active.parse::<u64>() {
            let hex_id = format!("0x{:08x}", dec_id);
            if let Some((id, _)) = user_windows.iter().find(|(w_id, _)| w_id.eq_ignore_ascii_case(&hex_id) || w_id.eq_ignore_ascii_case(&active)) {
                return Some(id.clone());
            }
        }
        return Some(active);
    }
    user_windows.first().map(|(id, _)| id.clone())
}

#[cfg(not(windows))]
pub fn find_windows_matching(
    keyword: &str,
    user_windows: &[(String, String)],
    _preferred_id: Option<&str>,
) -> Vec<String> {
    let kw = keyword.trim().to_lowercase();
    user_windows
        .iter()
        .filter(|(_, title)| kw.is_empty() || title.to_lowercase().contains(&kw))
        .map(|(id, _)| id.clone())
        .collect()
}

#[cfg(windows)]
pub fn get_desktop_work_area() -> RECT {
    let mut rect = RECT::default();
    unsafe {
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut _ as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        ).is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            return rect;
        }
    }
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN).max(800) };
    let screen_h = unsafe { (GetSystemMetrics(SM_CYSCREEN) - 48).max(600) };
    RECT { left: 0, top: 0, right: screen_w, bottom: screen_h }
}

/// Récupère les dimensions physiques réelles de l'écran principal de façon portable
pub fn get_desktop_screen_dimensions() -> (f32, f32) {
    #[cfg(windows)]
    {
        let wa = get_desktop_work_area();
        ((wa.right - wa.left).max(800) as f32, (wa.bottom - wa.top).max(600) as f32)
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("system_profiler").arg("SPDisplaysDataType").output() {
            let s = String::from_utf8_lossy(&output.stdout);
            for line in s.lines() {
                if line.contains("Resolution:") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if let (Some(w_idx), Some(h_idx)) = (parts.iter().position(|&p| p == "x").map(|i| i - 1), parts.iter().position(|&p| p == "x").map(|i| i + 1)) {
                        if let (Ok(w), Ok(h)) = (parts[w_idx].parse::<f32>(), parts[h_idx].parse::<f32>()) {
                            return (w.max(800.0), h.max(600.0));
                        }
                    }
                }
            }
        }
        (1920.0, 1080.0)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Ok(output) = std::process::Command::new("xdpyinfo").output() {
            let s = String::from_utf8_lossy(&output.stdout);
            for line in s.lines() {
                if line.contains("dimensions:") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if let Some(dim) = parts.get(1) {
                        if let Some((w_str, h_str)) = dim.split_once('x') {
                            if let (Ok(w), Ok(h)) = (w_str.parse::<f32>(), h_str.parse::<f32>()) {
                                return (w.max(800.0), h.max(600.0));
                            }
                        }
                    }
                }
            }
        }
        (1920.0, 1080.0)
    }
}

/// Récupère la position absolue du curseur de la souris à l'écran (en pixels physiques)
#[cfg(windows)]
pub fn get_global_cursor_pos() -> Option<(i32, i32)> {
    let mut pt = windows::Win32::Foundation::POINT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn get_global_cursor_pos() -> Option<(i32, i32)> {
    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    extern "C" {
        fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
        fn CFRelease(cf: *mut std::ffi::c_void);
    }
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if !event.is_null() {
            let pt = CGEventGetLocation(event);
            CFRelease(event);
            return Some((pt.x.round() as i32, pt.y.round() as i32));
        }
    }
    None
}


#[cfg(windows)]
pub fn clear_all_screen_overlays() {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.targets.clear();
        state.zones.clear();
        state.focused_border = None;
        state.orange_border = None;
        state.is_visible = false;
        render_overlay_state(&state);
    }
    if let Ok(guard) = BADGE_OVERLAY_HWND.lock() {
        if let Some(hwnd) = *guard {
            extern "system" {
                fn ShowWindow(hwnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
                fn SetWindowPos(hwnd: *mut std::ffi::c_void, hWndInsertAfter: *mut std::ffi::c_void, X: i32, Y: i32, cx: i32, cy: i32, uFlags: u32) -> i32;
            }
            unsafe {
                let _ = SetWindowPos(
                    hwnd as _,
                    std::ptr::null_mut(),
                    0, 0, 0, 0,
                    0x0080 | 0x0002 | 0x0001 | 0x0004 | 0x0010, // SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
                );
                let _ = ShowWindow(hwnd as _, 0); // SW_HIDE
            }
        }
    }
}

#[cfg(not(windows))]
pub fn clear_all_screen_overlays() {
    clear_screen_numbered_badges();
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod x11_cursor {
    use std::sync::Mutex;

    type XOpenDisplayFn = unsafe extern "C" fn(*const std::ffi::c_char) -> *mut std::ffi::c_void;
    type XDefaultRootWindowFn = unsafe extern "C" fn(*mut std::ffi::c_void) -> usize;
    type XQueryPointerFn = unsafe extern "C" fn(
        *mut std::ffi::c_void,
        usize,
        *mut usize,
        *mut usize,
        *mut i32,
        *mut i32,
        *mut i32,
        *mut i32,
        *mut u32,
    ) -> std::ffi::c_int;
    type XWarpPointerFn = unsafe extern "C" fn(
        *mut std::ffi::c_void,
        usize,
        usize,
        i32,
        i32,
        u32,
        u32,
        i32,
        i32,
    ) -> std::ffi::c_int;
    type XFlushFn = unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int;

    extern "C" {
        fn dlopen(filename: *const std::ffi::c_char, flag: std::ffi::c_int) -> *mut std::ffi::c_void;
        fn dlsym(handle: *mut std::ffi::c_void, symbol: *const std::ffi::c_char) -> *mut std::ffi::c_void;
    }

    struct X11State {
        display: *mut std::ffi::c_void,
        root: usize,
        query_ptr: XQueryPointerFn,
        warp_ptr: XWarpPointerFn,
        flush: XFlushFn,
    }
    unsafe impl Send for X11State {}
    unsafe impl Sync for X11State {}

    static STATE: Mutex<Option<X11State>> = Mutex::new(None);

    fn get_state() -> Option<&'static Mutex<Option<X11State>>> {
        let mut lock = STATE.lock().ok()?;
        if lock.is_some() {
            return Some(&STATE);
        }

        unsafe {
            let handle = dlopen(b"libX11.so.6\0".as_ptr() as *const _, 1);
            let handle = if handle.is_null() {
                dlopen(b"libX11.so\0".as_ptr() as *const _, 1)
            } else {
                handle
            };
            if handle.is_null() {
                return None;
            }

            let sym_open = dlsym(handle, b"XOpenDisplay\0".as_ptr() as *const _);
            let sym_root = dlsym(handle, b"XDefaultRootWindow\0".as_ptr() as *const _);
            let sym_query = dlsym(handle, b"XQueryPointer\0".as_ptr() as *const _);
            let sym_warp = dlsym(handle, b"XWarpPointer\0".as_ptr() as *const _);
            let sym_flush = dlsym(handle, b"XFlush\0".as_ptr() as *const _);

            if sym_open.is_null() || sym_root.is_null() || sym_query.is_null() || sym_warp.is_null() || sym_flush.is_null() {
                return None;
            }

            let open_fn: XOpenDisplayFn = std::mem::transmute(sym_open);
            let root_fn: XDefaultRootWindowFn = std::mem::transmute(sym_root);
            let display = open_fn(std::ptr::null());
            if display.is_null() {
                return None;
            }
            let root = root_fn(display);

            *lock = Some(X11State {
                display,
                root,
                query_ptr: std::mem::transmute(sym_query),
                warp_ptr: std::mem::transmute(sym_warp),
                flush: std::mem::transmute(sym_flush),
            });
        }
        Some(&STATE)
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        let mutex = get_state()?;
        let guard = mutex.lock().ok()?;
        let s = guard.as_ref()?;
        let mut root_ret = 0usize;
        let mut child_ret = 0usize;
        let mut root_x = 0i32;
        let mut root_y = 0i32;
        let mut win_x = 0i32;
        let mut win_y = 0i32;
        let mut mask = 0u32;
        let ok = unsafe {
            (s.query_ptr)(
                s.display,
                s.root,
                &mut root_ret,
                &mut child_ret,
                &mut root_x,
                &mut root_y,
                &mut win_x,
                &mut win_y,
                &mut mask,
            )
        };
        if ok != 0 {
            Some((root_x, root_y))
        } else {
            None
        }
    }

    pub fn set_cursor_pos(x: i32, y: i32) -> bool {
        let Some(mutex) = get_state() else { return false; };
        let Ok(guard) = mutex.lock() else { return false; };
        let Some(s) = guard.as_ref() else { return false; };
        unsafe {
            (s.warp_ptr)(s.display, 0, s.root, 0, 0, 0, 0, x, y);
            (s.flush)(s.display);
        }
        true
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn get_global_cursor_pos() -> Option<(i32, i32)> {
    if crate::automation::is_wayland_session() {
        return None;
    }
    x11_cursor::get_cursor_pos()
}

/// Déplace physiquement le curseur de la souris à l'écran
#[cfg(windows)]
pub fn set_global_cursor_pos(x: i32, y: i32) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y);
    }
}

#[cfg(target_os = "macos")]
pub fn set_global_cursor_pos(x: i32, y: i32) {
    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    extern "C" {
        fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
    }
    unsafe {
        let _ = CGWarpMouseCursorPosition(CGPoint { x: x as f64, y: y as f64 });
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn set_global_cursor_pos(x: i32, y: i32) {
    if !crate::automation::is_wayland_session() {
        if x11_cursor::set_cursor_pos(x, y) {
            return;
        }
    }
    // Injection directe via D-Bus AT-SPI DeviceEventController (compatible Wayland et X11)
    if let Some(conn) = crate::automation::get_atspi_connection() {
        let res = conn.call_method(
            Some("org.a11y.atspi.Registry"),
            "/org/a11y/atspi/registry/deviceeventcontroller",
            Some("org.a11y.atspi.DeviceEventController"),
            "GenerateMouseEvent",
            &(x, y, "abs"),
        );
        if res.is_ok() {
            return;
        }
    }
    if crate::automation::is_wayland_session() {
        let _ = std::process::Command::new("ydotool")
            .args(["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])
            .status();
    } else {
        let _ = std::process::Command::new("xdotool")
            .args(["mousemove", &x.to_string(), &y.to_string()])
            .status();
    }
}

#[cfg(windows)]
static BADGE_OVERLAY_HWND: std::sync::Mutex<Option<isize>> = std::sync::Mutex::new(None);

#[derive(Default, Clone)]
pub struct OverlayDrawState {
    pub targets: Vec<crate::types::NumberedElementTarget>,
    pub zones: Vec<ZoneOverlayInfo>,
    pub zoom_factor: f32,
    pub focused_index: Option<usize>,
    pub focused_border: Option<([i32; 4], bool)>,
    pub orange_border: Option<[i32; 4]>,
    pub is_visible: bool,
}

pub static OVERLAY_STATE: std::sync::Mutex<OverlayDrawState> = std::sync::Mutex::new(OverlayDrawState {
    targets: Vec::new(),
    zones: Vec::new(),
    zoom_factor: 1.0,
    focused_index: None,
    focused_border: None,
    orange_border: None,
    is_visible: false,
});

pub fn get_overlay_draw_state() -> OverlayDrawState {
    OVERLAY_STATE
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

#[cfg(windows)]
pub fn hex_to_gdi_bgr(hex: &str) -> u32 {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() == 6 {
        let r = u32::from_str_radix(&hex[0..2], 16).unwrap_or(255);
        let g = u32::from_str_radix(&hex[2..4], 16).unwrap_or(255);
        let b = u32::from_str_radix(&hex[4..6], 16).unwrap_or(255);
        // Format Windows COLORREF (0x00BBGGRR)
        r | (g << 8) | (b << 16)
    } else {
        0x0014BEFA // Jaune chaud par défaut
    }
}

#[cfg(windows)]
pub fn target_color_bgr(target: &crate::types::NumberedElementTarget, zones: &[ZoneOverlayInfo]) -> u32 {
    if !zones.is_empty() {
        if zones.len() == 1 {
            return hex_to_gdi_bgr(crate::ocr::visual_zone_color(zones[0].index));
        }

        let cx = target.click_x;
        let cy = target.click_y;
        let mid_x = (target.rect[0] + target.rect[2]) / 2;
        let mid_y = (target.rect[1] + target.rect[3]) / 2;

        let matched = zones
            .iter()
            .filter(|z| {
                (cx >= z.rect[0] && cx <= z.rect[2] && cy >= z.rect[1] && cy <= z.rect[3])
                    || (mid_x >= z.rect[0] && mid_x <= z.rect[2] && mid_y >= z.rect[1] && mid_y <= z.rect[3])
            })
            .min_by_key(|z| {
                let w = (z.rect[2] - z.rect[0]).max(1) as i64;
                let h = (z.rect[3] - z.rect[1]).max(1) as i64;
                w * h
            })
            .or_else(|| {
                zones.iter().min_by_key(|z| {
                    let zx = (z.rect[0] + z.rect[2]) / 2;
                    let zy = (z.rect[1] + z.rect[3]) / 2;
                    let dx = (zx - cx) as i64;
                    let dy = (zy - cy) as i64;
                    dx * dx + dy * dy
                })
            });

        if let Some(zone) = matched {
            return hex_to_gdi_bgr(crate::ocr::visual_zone_color(zone.index));
        }
    }

    if target.value.starts_with('#') {
        hex_to_gdi_bgr(&target.value)
    } else {
        hex_to_gdi_bgr(crate::ocr::visual_zone_color(target.index))
    }
}

/// Calcule la variance d'opacité (entre 0.35 et 1.0) pour un badge selon son importance sémantique,
/// son focus actif, sa zone d'appartenance et la proximité spatiale au curseur ou au regard
pub fn calculate_target_opacity(
    target: &crate::types::NumberedElementTarget,
    focused_index: Option<usize>,
    zones: &[ZoneOverlayInfo],
    cursor_pos: Option<(i32, i32)>,
) -> f32 {
    if focused_index == Some(target.index) {
        return 1.0;
    }

    let mut base_opacity: f32 = 0.80;

    let in_focused_zone = zones.iter().any(|z| {
        z.is_focused
            && target.click_x >= z.rect[0]
            && target.click_x <= z.rect[2]
            && target.click_y >= z.rect[1]
            && target.click_y <= z.rect[3]
    });

    if in_focused_zone {
        base_opacity = 0.95;
    }

    if let Some((cx, cy)) = cursor_pos {
        let dx = (target.click_x - cx) as f32;
        let dy = (target.click_y - cy) as f32;
        let dist = dx.hypot(dy);
        if dist < 180.0 {
            let prox_factor = (1.0 - (dist / 180.0)).clamp(0.0, 1.0);
            base_opacity = (base_opacity + prox_factor * 0.20).min(1.0);
        }
    }

    base_opacity.clamp(0.80, 1.0)
}

#[cfg(windows)]
pub fn blend_gdi_color_with_dark_bg(color_bgr: u32, opacity: f32) -> u32 {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity >= 0.98 {
        return color_bgr;
    }
    let r = (color_bgr & 0xFF) as f32;
    let g = ((color_bgr >> 8) & 0xFF) as f32;
    let b = ((color_bgr >> 16) & 0xFF) as f32;
    let br = (r * opacity + 20.0 * (1.0 - opacity)).round().clamp(0.0, 255.0) as u32;
    let bg = (g * opacity + 22.0 * (1.0 - opacity)).round().clamp(0.0, 255.0) as u32;
    let bb = (b * opacity + 28.0 * (1.0 - opacity)).round().clamp(0.0, 255.0) as u32;
    br | (bg << 8) | (bb << 16)
}

#[cfg(windows)]
const OVERLAY_COLOR_KEY: u32 = 0x001A0A2A; // Clé de couleur chromakey transparente (Dark Navy)

#[cfg(windows)]
unsafe extern "system" fn overlay_wnd_proc(
    hwnd: *mut std::ffi::c_void,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    extern "system" {
        fn DefWindowProcW(hwnd: *mut std::ffi::c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
pub fn ensure_overlay_window() -> Option<*mut std::ffi::c_void> {
    extern "system" {
        fn RegisterClassW(lpWndClass: *const WNDCLASSW_RAW) -> u16;
        fn CreateWindowExW(
            dwExStyle: u32,
            lpClassName: *const u16,
            lpWindowName: *const u16,
            dwStyle: u32,
            X: i32,
            Y: i32,
            nWidth: i32,
            nHeight: i32,
            hWndParent: *mut std::ffi::c_void,
            hMenu: *mut std::ffi::c_void,
            hInstance: *mut std::ffi::c_void,
            lpParam: *mut std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn SetLayeredWindowAttributes(hwnd: *mut std::ffi::c_void, crKey: u32, bAlpha: u8, dwFlags: u32) -> i32;
        fn SetWindowPos(hwnd: *mut std::ffi::c_void, hWndInsertAfter: *mut std::ffi::c_void, X: i32, Y: i32, cx: i32, cy: i32, uFlags: u32) -> i32;
        fn GetSystemMetrics(nIndex: i32) -> i32;
    }

    #[allow(non_snake_case)]
    #[repr(C)]
    struct WNDCLASSW_RAW {
        style: u32,
        lpfnWndProc: unsafe extern "system" fn(*mut std::ffi::c_void, u32, usize, isize) -> isize,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: *mut std::ffi::c_void,
        hIcon: *mut std::ffi::c_void,
        hCursor: *mut std::ffi::c_void,
        hbrBackground: *mut std::ffi::c_void,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
    }

    let mut guard = BADGE_OVERLAY_HWND.lock().ok()?;
    if let Some(raw) = *guard {
        return Some(raw as _);
    }

    let class_name: Vec<u16> = "LibertideBadgeLayeredOverlay\0".encode_utf16().collect();
    let window_name: Vec<u16> = "Libertide Overlay Badges\0".encode_utf16().collect();

    let vx = unsafe { GetSystemMetrics(76) }; // SM_XVIRTUALSCREEN
    let vy = unsafe { GetSystemMetrics(77) }; // SM_YVIRTUALSCREEN
    let vw = unsafe { GetSystemMetrics(78) }; // SM_CXVIRTUALSCREEN
    let vh = unsafe { GetSystemMetrics(79) }; // SM_CYVIRTUALSCREEN

    let (vx, vy, vw, vh) = if vw > 0 && vh > 0 {
        (vx, vy, vw, vh)
    } else {
        (0, 0, unsafe { GetSystemMetrics(0) }, unsafe { GetSystemMetrics(1) })
    };

    let wc = WNDCLASSW_RAW {
        style: 0,
        lpfnWndProc: overlay_wnd_proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };

    unsafe {
        let _ = RegisterClassW(&wc);
        // WS_EX_LAYERED (0x80000) | WS_EX_TRANSPARENT (0x20) | WS_EX_TOPMOST (0x08) | WS_EX_TOOLWINDOW (0x80) | WS_EX_NOACTIVATE (0x08000000)
        let ex_style = 0x00080000 | 0x00000020 | 0x00000008 | 0x00000080 | 0x08000000;
        let style = 0x80000000; // WS_POPUP

        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            window_name.as_ptr(),
            style,
            vx, vy, vw, vh,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );

        if !hwnd.is_null() {
            // 3 = LWA_COLORKEY (1) | LWA_ALPHA (2) : découpe chromatique + opacité homogène à 80% (204/255)
            let _ = SetLayeredWindowAttributes(hwnd, OVERLAY_COLOR_KEY, 204, 3);
            let _ = SetWindowPos(
                hwnd,
                -1 as isize as _, // HWND_TOPMOST
                vx, vy, vw, vh,
                0x0010 | 0x0040, // SWP_NOACTIVATE | SWP_SHOWWINDOW
            );
            *guard = Some(hwnd as isize);
            Some(hwnd)
        } else {
            None
        }
    }
}

#[cfg(windows)]
pub fn render_overlay_state(state: &OverlayDrawState) {
    extern "system" {
        fn GetDC(hwnd: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn ReleaseDC(hwnd: *mut std::ffi::c_void, hdc: *mut std::ffi::c_void) -> i32;
        fn CreateCompatibleDC(hdc: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CreateCompatibleBitmap(hdc: *mut std::ffi::c_void, cx: i32, cy: i32) -> *mut std::ffi::c_void;
        fn SelectObject(hdc: *mut std::ffi::c_void, h: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn DeleteObject(ho: *mut std::ffi::c_void) -> i32;
        fn DeleteDC(hdc: *mut std::ffi::c_void) -> i32;
        fn BitBlt(hdc: *mut std::ffi::c_void, x: i32, y: i32, cx: i32, cy: i32, hdcSrc: *mut std::ffi::c_void, x1: i32, y1: i32, rop: u32) -> i32;
        fn CreateSolidBrush(color: u32) -> *mut std::ffi::c_void;
        fn CreatePen(iStyle: i32, cWidth: i32, color: u32) -> *mut std::ffi::c_void;
        fn CreateFontW(
            cHeight: i32, cWidth: i32, cEscapement: i32, cOrientation: i32, cWeight: i32,
            bItalic: u32, bUnderline: u32, bStrikeOut: u32, iCharSet: u32,
            iOutPrecision: u32, iClipPrecision: u32, iQuality: u32, iPitchAndFamily: u32,
            pszFaceName: *const u16,
        ) -> *mut std::ffi::c_void;
        fn SetBkMode(hdc: *mut std::ffi::c_void, mode: i32) -> i32;
        fn SetTextColor(hdc: *mut std::ffi::c_void, color: u32) -> u32;
        fn RoundRect(hdc: *mut std::ffi::c_void, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32;
        fn DrawTextW(hdc: *mut std::ffi::c_void, lpchText: *const u16, cchText: i32, lprc: *mut RECT, format: u32) -> i32;
        fn FillRect(hdc: *mut std::ffi::c_void, lprc: *const RECT, hbr: *mut std::ffi::c_void) -> i32;
        fn GetStockObject(i: i32) -> *mut std::ffi::c_void;
        fn ShowWindow(hwnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
        fn SetWindowPos(hwnd: *mut std::ffi::c_void, hWndInsertAfter: *mut std::ffi::c_void, X: i32, Y: i32, cx: i32, cy: i32, uFlags: u32) -> i32;
        fn GetSystemMetrics(nIndex: i32) -> i32;
    }

    let Some(hwnd) = ensure_overlay_window() else { return; };

    if !state.is_visible || (state.targets.is_empty() && state.zones.is_empty() && state.orange_border.is_none() && state.focused_border.is_none()) {
        unsafe { let _ = ShowWindow(hwnd, 0); } // SW_HIDE
        return;
    }

    let vx = unsafe { GetSystemMetrics(76) };
    let vy = unsafe { GetSystemMetrics(77) };
    let vw = unsafe { GetSystemMetrics(78) };
    let vh = unsafe { GetSystemMetrics(79) };
    let (vx, vy, vw, vh) = if vw > 0 && vh > 0 {
        (vx, vy, vw, vh)
    } else {
        (0, 0, unsafe { GetSystemMetrics(0) }, unsafe { GetSystemMetrics(1) })
    };

    let is_empty = !state.is_visible
        || (state.targets.is_empty()
            && state.zones.is_empty()
            && state.orange_border.is_none()
            && state.focused_border.is_none());

    if is_empty {
        unsafe {
            let hdc = GetDC(hwnd);
            if !hdc.is_null() {
                let mem_dc = CreateCompatibleDC(hdc);
                let mem_bmp = CreateCompatibleBitmap(hdc, vw, vh);
                let old_bmp = SelectObject(mem_dc, mem_bmp);

                let key_brush = CreateSolidBrush(OVERLAY_COLOR_KEY);
                let full_screen_rc = RECT { left: 0, top: 0, right: vw, bottom: vh };
                FillRect(mem_dc, &full_screen_rc, key_brush);
                DeleteObject(key_brush);

                BitBlt(hdc, 0, 0, vw, vh, mem_dc, 0, 0, 0x00CC0020); // SRCCOPY

                SelectObject(mem_dc, old_bmp);
                DeleteObject(mem_bmp);
                DeleteDC(mem_dc);
                ReleaseDC(hwnd, hdc);
            }
            let _ = SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, 0x0080 | 0x0002 | 0x0001 | 0x0004 | 0x0010);
            let _ = ShowWindow(hwnd, 0); // SW_HIDE
        }
        return;
    }

    unsafe {
        let hdc = GetDC(hwnd);
        if hdc.is_null() { return; }

        let mem_dc = CreateCompatibleDC(hdc);
        let mem_bmp = CreateCompatibleBitmap(hdc, vw, vh);
        let old_bmp = SelectObject(mem_dc, mem_bmp);

        // Fond transparent rempli avec la clé chromatique
        let key_brush = CreateSolidBrush(OVERLAY_COLOR_KEY);
        let full_screen_rc = RECT { left: 0, top: 0, right: vw, bottom: vh };
        FillRect(mem_dc, &full_screen_rc, key_brush);
        DeleteObject(key_brush);

        let null_brush = GetStockObject(5); // NULL_BRUSH
        let old_brush = SelectObject(mem_dc, null_brush);

        // 1. Bordure orange de la fenêtre cible active
        if let Some([l, t, r, b]) = state.orange_border {
            let orange_pen = CreatePen(0, 4, 0x00008CFF); // RGB(255, 140, 0) -> BGR
            let old_pen = SelectObject(mem_dc, orange_pen);
            RoundRect(mem_dc, l - vx - 2, t - vy - 2, r - vx + 2, b - vy + 2, 8, 8);
            SelectObject(mem_dc, old_pen);
            DeleteObject(orange_pen);
        }

        // 1.5 Encadrés de zone bleus avec badge de titre bleu au-dessus
        if !state.zones.is_empty() {
            let z = state.zoom_factor.clamp(0.7, 2.5);
            let font_h = -(((13.0 * z).round() as i32).max(12));
            let font_name: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
            let hfont_zone = CreateFontW(
                font_h, 0, 0, 0, 700 /* FW_BOLD */, 0, 0, 0, 1,
                0, 0, 5 /* CLEARTYPE_QUALITY */, 0, font_name.as_ptr(),
            );

            const DT_CALCRECT: u32 = 0x00000400;
            const DT_CENTER: u32 = 0x00000001;
            const DT_VCENTER: u32 = 0x00000004;
            const DT_SINGLELINE: u32 = 0x00000020;

            for zone in &state.zones {
                let zx0 = zone.rect[0] - vx;
                let zy0 = zone.rect[1] - vy;
                let zx1 = zone.rect[2] - vx;
                let zy1 = zone.rect[3] - vy;
                let zw = zx1 - zx0;
                let zh = zy1 - zy0;
                if zw <= 10 || zh <= 10 {
                    continue;
                }

                // Encadré de couleur distincte pour chaque zone visuelle
                let zone_bgr = hex_to_gdi_bgr(crate::ocr::visual_zone_color(zone.index));
                let pen_w = if zone.is_focused { 4 } else { 2 };
                let zone_pen = CreatePen(0, pen_w, zone_bgr);
                let old_pen = SelectObject(mem_dc, zone_pen);
                RoundRect(mem_dc, zx0, zy0, zx1, zy1, 8, 8);
                SelectObject(mem_dc, old_pen);
                DeleteObject(zone_pen);

                // Badge bleu plein au-dessus de l'encadré portant le nom prononcé par le narrateur
                let title_text = if zone.title.starts_with(|c: char| c.is_ascii_digit()) {
                    zone.title.clone()
                } else {
                    format!("{}. {}", zone.index, zone.title)
                };
                let title_utf16: Vec<u16> = title_text.encode_utf16().collect();

                let old_font = SelectObject(mem_dc, hfont_zone);
                SetBkMode(mem_dc, 1); // TRANSPARENT
                let mut calc_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                DrawTextW(mem_dc, title_utf16.as_ptr(), title_utf16.len() as i32, &mut calc_rc, DT_CALCRECT | DT_SINGLELINE);
                let txt_w = calc_rc.right - calc_rc.left;
                let txt_h = (calc_rc.bottom - calc_rc.top).max(14);

                let badge_w = txt_w + 20;
                let badge_h = txt_h + 8;
                let bx0 = zx0.max(2);
                let by0 = if zy0 - badge_h - 2 >= 2 { zy0 - badge_h - 2 } else { zy0 + 4 };
                let bx1 = bx0 + badge_w;
                let by1 = by0 + badge_h;

                let brush_badge = CreateSolidBrush(zone_bgr);
                FillRect(mem_dc, &RECT { left: bx0, top: by0, right: bx1, bottom: by1 }, brush_badge);
                DeleteObject(brush_badge);

                let r = zone_bgr & 0xFF;
                let g = (zone_bgr >> 8) & 0xFF;
                let b = (zone_bgr >> 16) & 0xFF;
                let lum = (r * 299 + g * 587 + b * 114) / 1000;
                let text_color = if lum > 140 { 0x00000000 } else { 0x00FFFFFF };
                SetTextColor(mem_dc, text_color);

                let mut text_rc = RECT { left: bx0, top: by0, right: bx1, bottom: by1 };
                DrawTextW(mem_dc, title_utf16.as_ptr(), title_utf16.len() as i32, &mut text_rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(mem_dc, old_font);
            }
            DeleteObject(hfont_zone);
        }

        // 2. Bordure de focus du contrôle sélectionné
        if let Some(([l, t, r, b], is_reader)) = state.focused_border {
            let border_color = if is_reader { 0x00FFE600 } else { 0x00008CFF }; // Cyan vs Orange
            let focus_pen = CreatePen(0, 3, border_color);
            let old_pen = SelectObject(mem_dc, focus_pen);
            RoundRect(mem_dc, l - vx - 2, t - vy - 2, r - vx + 2, b - vy + 2, 6, 6);
            SelectObject(mem_dc, old_pen);
            DeleteObject(focus_pen);
        }

        // 2.5 Encadrés colorés pour toutes les zones visuelles / contrôles détectés
        if !state.targets.is_empty() {
            let null_brush = GetStockObject(5); // NULL_BRUSH
            let old_brush = SelectObject(mem_dc, null_brush);
            let cursor_pos = get_global_cursor_pos();

            for (i, target) in state.targets.iter().enumerate() {
                let is_focused = state.focused_index == Some(target.index) || state.focused_index == Some(i);
                let opacity = calculate_target_opacity(target, state.focused_index, &state.zones, cursor_pos);
                let raw_bgr = target_color_bgr(target, &state.zones);
                let color_bgr = blend_gdi_color_with_dark_bg(raw_bgr, opacity);
                let pen_w = if is_focused { 3 } else { 2 };

                let tx0 = target.rect[0] - vx;
                let ty0 = target.rect[1] - vy;
                let tx1 = target.rect[2] - vx;
                let ty1 = target.rect[3] - vy;

                if tx1 > tx0 + 2 && ty1 > ty0 + 2 {
                    let pen = CreatePen(0, pen_w, color_bgr);
                    let old_pen = SelectObject(mem_dc, pen);
                    RoundRect(mem_dc, tx0, ty0, tx1, ty1, 6, 6);
                    SelectObject(mem_dc, old_pen);
                    DeleteObject(pen);
                }
            }

            SelectObject(mem_dc, old_brush);
        }

        // 3. Badges numérotés haute visibilité
        if !state.targets.is_empty() {
            let overlay_hwnd = FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()));
            let mut ov_r = RECT::default();
            let has_overlay = !overlay_hwnd.0.is_null() && GetWindowRect(overlay_hwnd, &mut ov_r).is_ok();

            let z = state.zoom_factor.clamp(0.7, 2.5);
            let badge_h = ((30.0 * z).round() as i32).max(26);
            let font_h = -(((16.5 * z).round() as i32).max(14));
            let pen_w = ((2.0 * z).round() as i32).max(2);

            let font_name: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
            let hfont = CreateFontW(
                font_h, 0, 0, 0, 700 /* FW_BOLD */, 0, 0, 0, 1,
                0, 0, 5 /* CLEARTYPE_QUALITY */, 0, font_name.as_ptr(),
            );
            let old_font = SelectObject(mem_dc, hfont);

            SetBkMode(mem_dc, 1); // TRANSPARENT
            let pen_black = CreatePen(0, pen_w, 0x00000000);
            let pen_focused = CreatePen(0, pen_w + 3, 0x00000000);

            const DT_CENTER: u32 = 0x00000001;
            const DT_VCENTER: u32 = 0x00000004;
            const DT_SINGLELINE: u32 = 0x00000020;
            let cursor_pos = get_global_cursor_pos();

            for (i, target) in state.targets.iter().enumerate() {
                let is_focused = state.focused_index == Some(target.index) || state.focused_index == Some(i);
                let is_reader = target.role == "lecture textuelle";

                let h_val = if is_focused { badge_h + 4 } else { badge_h };
                let badge_w = if is_reader || target.index < 10 {
                    h_val
                } else if target.index < 100 {
                    ((h_val as f32 * 1.30).round() as i32).max(h_val)
                } else {
                    ((h_val as f32 * 1.65).round() as i32).max(h_val)
                };

                let screen_bx = target.rect[0].max(2);
                let screen_by = (target.rect[1] - h_val / 2).max(2);

                if has_overlay {
                    let badge_intersects = screen_bx < ov_r.right && (screen_bx + badge_w) > ov_r.left && screen_by < ov_r.bottom && (screen_by + h_val) > ov_r.top;
                    let target_covered = target.click_x >= ov_r.left && target.click_x <= ov_r.right && target.click_y >= ov_r.top && target.click_y <= ov_r.bottom;
                    if badge_intersects || target_covered {
                        continue;
                    }
                }

                let bx = screen_bx - vx;
                let by = screen_by - vy;

                let opacity = calculate_target_opacity(target, state.focused_index, &state.zones, cursor_pos);
                let raw_color_bgr = target_color_bgr(target, &state.zones);
                let color_bgr = blend_gdi_color_with_dark_bg(raw_color_bgr, opacity);
                let brush = CreateSolidBrush(color_bgr);
                SelectObject(mem_dc, brush);

                let pen = if is_focused {
                    pen_focused
                } else if opacity < 0.65 {
                    let dimmed_pen_bgr = blend_gdi_color_with_dark_bg(0x00000000, opacity);
                    let dimmed_pen = CreatePen(0, 1, dimmed_pen_bgr);
                    SelectObject(mem_dc, dimmed_pen);
                    RoundRect(mem_dc, bx, by, bx + badge_w, by + h_val, h_val, h_val);
                    SelectObject(mem_dc, pen_black);
                    DeleteObject(dimmed_pen);
                    DeleteObject(brush);
                    let text_color = if opacity < 0.50 { 0x00404040 } else { 0x00202020 };
                    SetTextColor(mem_dc, text_color);
                    let label = if is_reader { "📖".to_string() } else { target.index.to_string() };
                    let label_utf16: Vec<u16> = label.encode_utf16().collect();
                    let mut text_rc = RECT { left: bx, top: by, right: bx + badge_w, bottom: by + h_val };
                    DrawTextW(mem_dc, label_utf16.as_ptr(), label_utf16.len() as i32, &mut text_rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                    continue;
                } else {
                    pen_black
                };
                SelectObject(mem_dc, pen);

                RoundRect(mem_dc, bx, by, bx + badge_w, by + h_val, h_val, h_val);

                let r = color_bgr & 0xFF;
                let g = (color_bgr >> 8) & 0xFF;
                let b = (color_bgr >> 16) & 0xFF;
                let lum = (r * 299 + g * 587 + b * 114) / 1000;
                let text_color = if lum > 140 { 0x00000000 } else { 0x00FFFFFF };
                SetTextColor(mem_dc, text_color);

                let label = if is_reader { "📖".to_string() } else { target.index.to_string() };
                let label_utf16: Vec<u16> = label.encode_utf16().collect();
                let mut text_rc = RECT { left: bx, top: by, right: bx + badge_w, bottom: by + h_val };
                DrawTextW(mem_dc, label_utf16.as_ptr(), label_utf16.len() as i32, &mut text_rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

                SelectObject(mem_dc, null_brush);
                DeleteObject(brush);
            }

            SelectObject(mem_dc, null_brush);
            SelectObject(mem_dc, old_font);
            DeleteObject(hfont);
            DeleteObject(pen_black);
            DeleteObject(pen_focused);
        }

        SelectObject(mem_dc, old_brush);

        // BitBlt atomique : aucune déchirure ni clignotement
        BitBlt(hdc, 0, 0, vw, vh, mem_dc, 0, 0, 0x00CC0020); // SRCCOPY

        SelectObject(mem_dc, old_bmp);
        DeleteObject(mem_bmp);
        DeleteDC(mem_dc);
        ReleaseDC(hwnd, hdc);

        ShowWindow(hwnd, 4); // SW_SHOWNOACTIVATE
    }
}

#[cfg(windows)]
pub fn draw_screen_orange_border(rect: [i32; 4]) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        if state.orange_border == Some(rect) && state.is_visible {
            return;
        }
        state.orange_border = Some(rect);
        state.is_visible = true;
        render_overlay_state(&state);
    }
}

#[cfg(windows)]
pub fn draw_screen_control_border(rect: [i32; 4], is_cyan: bool) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        if state.focused_border == Some((rect, is_cyan)) && state.is_visible {
            return;
        }
        state.focused_border = Some((rect, is_cyan));
        state.is_visible = true;
        render_overlay_state(&state);
    }
}

#[cfg(windows)]
pub fn set_overlay_focused_border(border: Option<([i32; 4], bool)>) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.focused_border = border;
    }
}

#[cfg(not(windows))]
pub fn draw_screen_control_border(rect: [i32; 4], is_cyan: bool) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        if state.focused_border == Some((rect, is_cyan)) && state.is_visible {
            return;
        }
        state.focused_border = Some((rect, is_cyan));
        state.is_visible = true;
    }
}

#[cfg(not(windows))]
pub fn draw_screen_orange_border(rect: [i32; 4]) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        if state.orange_border == Some(rect) && state.is_visible {
            return;
        }
        state.orange_border = Some(rect);
        state.is_visible = true;
    }
}

#[cfg(not(windows))]
pub fn set_overlay_focused_border(border: Option<([i32; 4], bool)>) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.focused_border = border;
    }
}

#[cfg(windows)]
pub fn draw_screen_numbered_badges(
    targets: &[crate::types::NumberedElementTarget],
    zoom_factor: f32,
    focused_index: Option<usize>,
) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        let is_same = state.is_visible
            && state.zones.is_empty()
            && (state.zoom_factor - zoom_factor).abs() < 0.01
            && state.focused_index == focused_index
            && state.targets.len() == targets.len()
            && state.targets.iter().zip(targets.iter()).all(|(a, b)| a.index == b.index && a.rect == b.rect);

        if is_same {
            return;
        }

        state.zones.clear();
        state.targets = targets.to_vec();
        state.zoom_factor = zoom_factor;
        state.focused_index = focused_index;
        state.is_visible = !targets.is_empty();
        render_overlay_state(&state);
    }
}

#[cfg(windows)]
pub fn draw_screen_zones_and_targets(
    zones: &[ZoneOverlayInfo],
    targets: &[crate::types::NumberedElementTarget],
    zoom_factor: f32,
    focused_index: Option<usize>,
) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        let is_same = state.is_visible
            && (state.zoom_factor - zoom_factor).abs() < 0.01
            && state.focused_index == focused_index
            && state.targets.len() == targets.len()
            && state.zones.len() == zones.len()
            && state.targets.iter().zip(targets.iter()).all(|(a, b)| a.index == b.index && a.rect == b.rect)
            && state.zones.iter().zip(zones.iter()).all(|(a, b)| a.index == b.index && a.rect == b.rect && a.is_focused == b.is_focused && a.title == b.title);

        if is_same {
            return;
        }

        state.zones = zones.to_vec();
        state.targets = targets.to_vec();
        state.zoom_factor = zoom_factor;
        state.focused_index = focused_index;
        state.is_visible = !zones.is_empty() || !targets.is_empty() || state.orange_border.is_some();
        render_overlay_state(&state);
    }
}

#[cfg(not(windows))]
pub fn draw_screen_zones_and_targets(
    zones: &[ZoneOverlayInfo],
    targets: &[crate::types::NumberedElementTarget],
    zoom_factor: f32,
    focused_index: Option<usize>,
) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.zones = zones.to_vec();
        state.targets = targets.to_vec();
        state.zoom_factor = zoom_factor;
        state.focused_index = focused_index;
        state.is_visible = !zones.is_empty() || !targets.is_empty() || state.orange_border.is_some();
    }
}

#[cfg(windows)]
pub fn clear_screen_numbered_badges() {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        if !state.is_visible && state.targets.is_empty() && state.zones.is_empty() && state.focused_border.is_none() && state.orange_border.is_none() {
            return;
        }
        state.targets.clear();
        state.zones.clear();
        state.focused_border = None;
        state.orange_border = None;
        state.is_visible = false;
        render_overlay_state(&state);
    }
    if let Ok(guard) = BADGE_OVERLAY_HWND.lock() {
        if let Some(hwnd) = *guard {
            extern "system" {
                fn ShowWindow(hwnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
                fn SetWindowPos(hwnd: *mut std::ffi::c_void, hWndInsertAfter: *mut std::ffi::c_void, X: i32, Y: i32, cx: i32, cy: i32, uFlags: u32) -> i32;
            }
            unsafe {
                let _ = SetWindowPos(
                    hwnd as _,
                    std::ptr::null_mut(),
                    0, 0, 0, 0,
                    0x0080 | 0x0002 | 0x0001 | 0x0004 | 0x0010, // SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
                );
                let _ = ShowWindow(hwnd as _, 0); // SW_HIDE
            }
        }
    }
}

#[cfg(not(windows))]
pub fn draw_screen_numbered_badges(
    targets: &[crate::types::NumberedElementTarget],
    zoom_factor: f32,
    focused_index: Option<usize>,
) {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.zones.clear();
        state.targets = targets.to_vec();
        state.zoom_factor = zoom_factor;
        state.focused_index = focused_index;
        state.is_visible = !targets.is_empty();
    }
}
#[cfg(not(windows))]
pub fn clear_screen_numbered_badges() {
    if let Ok(mut state) = OVERLAY_STATE.lock() {
        state.targets.clear();
        state.zones.clear();
        state.focused_border = None;
        state.orange_border = None;
        state.is_visible = false;
    }
}

#[cfg(windows)]
pub fn get_window_process_info(hwnd: HWND) -> (u32, String) {
    extern "system" {
        fn GetWindowThreadProcessId(hwnd: HWND, lpdwprocessid: *mut u32) -> u32;
        fn OpenProcess(dwdesiredaccess: u32, binherithandle: i32, dwprocessid: u32) -> *mut std::ffi::c_void;
        fn QueryFullProcessImageNameW(hprocess: *mut std::ffi::c_void, dwflags: u32, lpexename: *mut u16, lpsize: *mut u32) -> i32;
        fn CloseHandle(hobject: *mut std::ffi::c_void) -> i32;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return (0, "inconnu".to_string());
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let h_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h_proc.is_null() {
        return (pid, "inconnu".to_string());
    }

    let mut path_buf = [0u16; 1024];
    let mut size = path_buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h_proc, 0, path_buf.as_mut_ptr(), &mut size) };
    unsafe { CloseHandle(h_proc); }

    if ok != 0 && size > 0 {
        let full_path = String::from_utf16_lossy(&path_buf[..size as usize]);
        let exe_name = std::path::Path::new(&full_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&full_path)
            .to_string();
        (pid, exe_name)
    } else {
        (pid, "inconnu".to_string())
    }
}

#[cfg(windows)]
pub fn find_largest_and_most_centered_window(user_windows: &[(HWND, String)]) -> Option<HWND> {
    if user_windows.is_empty() {
        return None;
    }

    let wa = get_desktop_work_area();
    let sw = (wa.right - wa.left).max(1) as f32;
    let sh = (wa.bottom - wa.top).max(1) as f32;
    let screen_cx = (wa.left + wa.right) as f32 / 2.0;
    let screen_cy = (wa.top + wa.bottom) as f32 / 2.0;
    let max_dist = (sw * sw + sh * sh).sqrt() / 2.0;

    let mut best_hwnd = None;
    let mut best_score = -1.0f32;

    for (z_idx, &(hwnd, _)) in user_windows.iter().enumerate() {
        unsafe {
            if IsIconic(hwnd).as_bool() {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() {
                let w = (r.right - r.left).max(0) as f32;
                let h = (r.bottom - r.top).max(0) as f32;
                let area = w * h;
                if area <= 100.0 {
                    continue;
                }

                let win_cx = (r.left + r.right) as f32 / 2.0;
                let win_cy = (r.top + r.bottom) as f32 / 2.0;
                let dx = win_cx - screen_cx;
                let dy = win_cy - screen_cy;
                let dist = (dx * dx + dy * dy).sqrt();

                let center_factor = (1.0 - (dist / max_dist.max(1.0)).min(1.0)).max(0.05);
                let z_factor = 1.0 / (1.0 + 0.35 * (z_idx as f32));
                let score = area * center_factor * z_factor;

                if score > best_score {
                    best_score = score;
                    best_hwnd = Some(hwnd);
                }
            }
        }
    }

    best_hwnd.or_else(|| user_windows.first().map(|(h, _)| *h))
}

#[cfg(windows)]
pub fn get_active_or_best_window(user_windows: &[(HWND, String)]) -> Option<HWND> {
    let overlay_hwnd = unsafe {
        FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()))
    };
    let fg = unsafe { GetForegroundWindow() };
    let current_pid = std::process::id();
    let (fg_pid, _) = get_window_process_info(fg);
    if !fg.0.is_null()
        && fg != overlay_hwnd
        && fg_pid != current_pid
        && !is_window_hung(fg)
        && user_windows.iter().any(|(h, _)| *h == fg)
    {
        Some(fg)
    } else {
        crate::automation::LAST_EXTERNAL_HWND
            .lock()
            .ok()
            .and_then(|g| *g)
            .map(|raw| HWND(raw as _))
            .filter(|&h| user_windows.iter().any(|(w, _)| *w == h) && !is_window_hung(h))
            .or_else(|| {
                user_windows
                    .iter()
                    .find(|(h, t)| is_browser_hwnd(*h, t))
                    .map(|(h, _)| *h)
            })
            .or_else(|| find_largest_and_most_centered_window(user_windows))
    }
}

#[cfg(windows)]
pub fn find_best_browser_window(
    user_windows: &[(HWND, String)],
    preferred_hwnd: Option<HWND>,
) -> Option<HWND> {
    if let Some(pref) = preferred_hwnd {
        if let Some((_, title)) = user_windows.iter().find(|(h, _)| *h == pref) {
            if is_browser_hwnd(pref, title) && !is_window_hung(pref) {
                return Some(pref);
            }
        }
    }

    if let Some(last_ext) = crate::automation::LAST_EXTERNAL_HWND
        .lock()
        .ok()
        .and_then(|g| *g)
        .map(|raw| HWND(raw as _))
    {
        if Some(last_ext) != preferred_hwnd {
            if let Some((_, title)) = user_windows.iter().find(|(h, _)| *h == last_ext) {
                if is_browser_hwnd(last_ext, title) && !is_window_hung(last_ext) {
                    return Some(last_ext);
                }
            }
        }
    }

    user_windows
        .iter()
        .find(|(h, t)| is_browser_hwnd(*h, t) && !is_window_hung(*h))
        .map(|(h, _)| *h)
}

#[cfg(not(windows))]
pub fn find_best_browser_window(
    user_windows: &[(String, String)],
    preferred_id: Option<&str>,
) -> Option<String> {
    if let Some(pref) = preferred_id {
        if let Some((id, title)) = user_windows.iter().find(|(id, _)| id == pref) {
            if is_browser_window(title) {
                return Some(id.clone());
            }
        }
    }
    user_windows
        .iter()
        .find(|(_, title)| is_browser_window(title))
        .map(|(id, _)| id.clone())
}

#[cfg(windows)]
pub fn strip_spaces_and_symbols(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

#[cfg(windows)]
pub fn window_matches_keyword(hwnd: HWND, title: &str, kw: &str) -> bool {
    let propositions = extract_target_propositions(kw);
    let t_lower = title.to_lowercase();
    let t_norm = strip_spaces_and_symbols(title);

    for prop in &propositions {
        let p_clean = prop.trim();
        let p_lower = p_clean.to_lowercase();
        let p_stem = std::path::Path::new(p_clean)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(p_clean);
        let p_norm = strip_spaces_and_symbols(p_stem);

        if p_lower == "paramètres" || p_lower == "parametres" || p_lower == "settings" || p_lower == "reglages" || p_lower == "réglages" {
            let (_pid, exe) = get_window_process_info(hwnd);
            let exe_lower = exe.to_lowercase();
            if exe_lower.contains("systemsettings") || exe_lower.contains("settings") {
                return true;
            }
            if t_lower == "paramètres" || t_lower == "settings" || t_lower.starts_with("paramètres") || t_lower.starts_with("settings") {
                return true;
            }
        }

        let is_generic_browser = p_lower == "browser" || p_lower == "navigateur" || p_lower == "web" || p_lower == "internet";
        if is_generic_browser {
            if is_browser_hwnd(hwnd, title) {
                return true;
            }
            continue;
        }

        if p_lower == "google" || p_lower == "chrome" || p_lower == "google chrome" {
            let (_pid, exe) = get_window_process_info(hwnd);
            if exe.to_lowercase().contains("chrome") {
                return true;
            }
            if is_browser_hwnd(hwnd, title) && (t_lower.contains("chrome") || t_lower.contains("google")) {
                return true;
            }
            continue;
        }

        if matches_pattern(p_clean, title)
            || t_lower.contains(&p_lower)
            || (!p_norm.is_empty() && (t_norm.contains(&p_norm) || (t_norm.len() >= 3 && p_norm.contains(&t_norm))))
        {
            return true;
        }

        unsafe {
            let mut class_buf = [0u16; 256];
            let len = GetClassNameW(hwnd, &mut class_buf);
            if len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
                let c_norm = strip_spaces_and_symbols(&class_name);
                if matches_pattern(p_clean, &class_name)
                    || class_name.to_lowercase().contains(&p_lower)
                    || (!p_norm.is_empty() && (c_norm.contains(&p_norm) || (c_norm.len() >= 3 && p_norm.contains(&c_norm))))
                {
                    return true;
                }
            }
        }
    }

    false
}

#[cfg(windows)]
pub fn find_windows_matching(
    keyword: &str,
    user_windows: &[(HWND, String)],
    preferred_hwnd: Option<HWND>,
) -> Vec<HWND> {
    let kw = keyword.trim().to_lowercase();
    let is_active_kw = kw.is_empty()
        || kw == "cette"
        || kw == "cette fenetre"
        || kw == "cette fenêtre"
        || kw == "active"
        || kw == "courante"
        || kw == "en cours"
        || kw == "actuelle"
        || kw == "premier plan";

    if is_active_kw {
        if let Some(pref) = preferred_hwnd {
            return vec![pref];
        }
        if let Some(best) = find_largest_and_most_centered_window(user_windows) {
            return vec![best];
        }
        return Vec::new();
    }
    let mut matches = Vec::new();

    if let Some(pref) = preferred_hwnd {
        if let Some((_, title)) = user_windows.iter().find(|(h, _)| *h == pref) {
            if window_matches_keyword(pref, title, &kw) {
                matches.push(pref);
            }
        }
    }

    for &(hwnd, ref title) in user_windows {
        if Some(hwnd) == preferred_hwnd && matches.contains(&hwnd) {
            continue;
        }
        if window_matches_keyword(hwnd, title, &kw) && !matches.contains(&hwnd) {
            matches.push(hwnd);
        }
    }
    matches
}

#[cfg(windows)]
pub fn is_browser_hwnd(hwnd: HWND, title: &str) -> bool {
    let (_pid, exe_name) = get_window_process_info(hwnd);
    if is_browser_executable(&exe_name) {
        return true;
    }

    // Exclusion explicite des applications Electron / non-navigateurs
    let exe_lower = exe_name.to_lowercase();
    if is_editor_window(hwnd, title, &exe_name)
        || is_terminal_window(hwnd, title)
        || exe_lower.contains("discord")
        || exe_lower.contains("slack")
        || exe_lower.contains("spotify")
        || exe_lower.contains("steam")
        || exe_lower.contains("obsidian")
        || exe_lower.contains("notion")
        || exe_lower.contains("postman")
        || exe_lower.contains("teams")
        || exe_lower.contains("thunderbird")
        || exe_lower.contains("explorer")
    {
        return false;
    }

    let t = title.to_lowercase();
    if t.ends_with(" - google chrome")
        || t.ends_with(" - microsoft edge")
        || t.ends_with(" - mozilla firefox")
        || t.ends_with(" - brave")
        || t.ends_with(" - opera")
        || t.ends_with(" - vivaldi")
        || t.ends_with(" - arc")
        || t.ends_with(" - waterfox")
        || t.ends_with(" - librewolf")
        || t.ends_with(" - zen browser")
    {
        return true;
    }

    false
}

#[cfg(windows)]
pub fn apply_window_rect(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND(std::ptr::null_mut()),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(windows)]
pub fn snap_window_pair(left_hwnd: HWND, right_hwnd: HWND) {
    const VK_LWIN: VIRTUAL_KEY = VIRTUAL_KEY(0x5B);
    const VK_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x25);
    const VK_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x27);
    const VK_ESCAPE: VIRTUAL_KEY = VIRTUAL_KEY(0x1B);

    unsafe {
        let _ = ShowWindow(left_hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(left_hwnd);
    }
    std::thread::sleep(Duration::from_millis(100));
    send_hotkey(&[VK_LWIN], VK_LEFT);
    std::thread::sleep(Duration::from_millis(120));
    send_hotkey(&[], VK_ESCAPE);
    std::thread::sleep(Duration::from_millis(60));

    unsafe {
        let _ = ShowWindow(right_hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(right_hwnd);
    }
    std::thread::sleep(Duration::from_millis(100));
    send_hotkey(&[VK_LWIN], VK_RIGHT);
    std::thread::sleep(Duration::from_millis(120));
    send_hotkey(&[], VK_ESCAPE);
}

#[cfg(windows)]
pub fn snap_window_native(hwnd: HWND, is_right: bool) {
    const VK_LWIN: VIRTUAL_KEY = VIRTUAL_KEY(0x5B);
    const VK_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x25);
    const VK_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x27);
    const VK_ESCAPE: VIRTUAL_KEY = VIRTUAL_KEY(0x1B);

    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
    std::thread::sleep(Duration::from_millis(100));
    let key = if is_right { VK_RIGHT } else { VK_LEFT };
    send_hotkey(&[VK_LWIN], key);
    std::thread::sleep(Duration::from_millis(120));
    send_hotkey(&[], VK_ESCAPE);
}

#[cfg(windows)]
pub fn classify_immersion_quadrants(hwnds: &[HWND], user_windows: &[(HWND, String)]) -> [Option<HWND>; 4] {
    let mut slots: [Option<HWND>; 4] = [None; 4];
    let mut unassigned: Vec<HWND> = Vec::new();

    for &hwnd in hwnds {
        let (_pid, exe_name) = get_window_process_info(hwnd);
        let title = user_windows
            .iter()
            .find(|(h, _)| *h == hwnd)
            .map(|(_, t)| t.as_str())
            .unwrap_or("")
            .to_lowercase();
        let exe_lower = exe_name.to_lowercase();

        let is_terminal = exe_lower.contains("cmd")
            || exe_lower.contains("powershell")
            || exe_lower.contains("windowsterminal")
            || exe_lower.contains("wt")
            || exe_lower.contains("bash")
            || exe_lower.contains("mintty")
            || title.contains("terminal")
            || title.contains("invite de commandes")
            || title.contains("powershell");

        let is_music = exe_lower.contains("spotify")
            || exe_lower.contains("music")
            || title.contains("spotify")
            || title.contains("music")
            || title.contains("lofi")
            || title.contains("lo-fi")
            || title.contains("ambient")
            || title.contains("youtube")
            || title.contains("soundcloud")
            || title.contains("deezer");

        let is_ide = !is_terminal
            && (exe_lower.contains("code")
                || exe_lower.contains("devenv")
                || exe_lower.contains("idea")
                || exe_lower.contains("clion")
                || exe_lower.contains("pycharm")
                || exe_lower.contains("rustrover")
                || exe_lower.contains("sublime")
                || exe_lower.contains("notepad")
                || exe_lower.contains("zed"));

        let is_browser = is_browser_hwnd(hwnd, &title);

        if is_music && slots[3].is_none() {
            slots[3] = Some(hwnd);
        } else if is_ide && slots[0].is_none() {
            slots[0] = Some(hwnd);
        } else if is_terminal && slots[2].is_none() {
            slots[2] = Some(hwnd);
        } else if is_browser && slots[1].is_none() {
            slots[1] = Some(hwnd);
        } else {
            unassigned.push(hwnd);
        }
    }

    for slot_idx in [0, 1, 2, 3] {
        if slots[slot_idx].is_none() && !unassigned.is_empty() {
            slots[slot_idx] = Some(unassigned.remove(0));
        }
    }
    slots
}

#[cfg(windows)]
pub fn launch_browser_new_window(url: &str) -> Option<HWND> {
    let initial_hwnds: std::collections::HashSet<isize> = list_user_windows()
        .into_iter()
        .map(|(h, _)| h.0 as isize)
        .collect();

    let chrome_paths = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
    ];
    let edge_paths = [
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];

    let mut spawned = false;
    for path in chrome_paths.iter().chain(edge_paths.iter()) {
        if std::path::Path::new(path).exists() {
            if std::process::Command::new(path)
                .args(["--force-renderer-accessibility", "--start-maximized", "--new-window", url])
                .spawn()
                .is_ok()
            {
                spawned = true;
                break;
            }
        }
    }

    if !spawned && std::process::Command::new("chrome")
        .args(["--force-renderer-accessibility", "--start-maximized", "--new-window", url])
        .spawn()
        .is_ok()
    {
        spawned = true;
    }

    if !spawned && std::process::Command::new("msedge")
        .args(["--force-renderer-accessibility", "--start-maximized", "--new-window", url])
        .spawn()
        .is_ok()
    {
        spawned = true;
    }

    if !spawned {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", "/MAX", "chrome", "--start-maximized", "--new-window", url])
            .spawn();
        spawned = true;
    }

    if spawned {
        if let Some(hwnd) = wait_for_new_window(&initial_hwnds, Duration::from_millis(2500), 0) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Some(hwnd);
        }
    }
    None
}

/// Indique si une fenêtre est une sous-fenêtre, un dialogue possédé (owned window) ou une fenêtre fille
#[cfg(windows)]
pub fn is_owned_or_popup_dialog(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_OWNER};
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or(HWND(std::ptr::null_mut()));
        !owner.0.is_null()
    }
}

/// Met la fenêtre cible au premier plan et la maximise, tout en minimisant les autres fenêtres pour un confort visuel optimal
#[cfg(windows)]
pub fn focus_and_isolate_window(target: HWND) {
    if target.0.is_null() || is_window_hung(target) {
        return;
    }

    let overlay_hwnd = unsafe {
        FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()))
    };
    let current_pid = std::process::id();

    let target_is_dialog = is_owned_or_popup_dialog(target);
    let target_owner = if target_is_dialog {
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindow(target, windows::Win32::UI::WindowsAndMessaging::GW_OWNER)
                .unwrap_or(HWND(std::ptr::null_mut()))
        }
    } else {
        HWND(std::ptr::null_mut())
    };

    let user_wins = list_user_windows();
    for (h, title) in user_wins {
        if h == target || h.0.is_null() || h == overlay_hwnd || (!target_owner.0.is_null() && h == target_owner) {
            continue;
        }
        let (pid, _) = get_window_process_info(h);
        if pid == current_pid {
            continue;
        }
        let t_low = title.to_lowercase();
        if t_low.contains("libertide") || t_low.contains("program manager") || t_low.contains("notification") {
            continue;
        }

        unsafe {
            if !IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
            }
        }
    }

    unsafe {
        if target_is_dialog {
            if IsIconic(target).as_bool() {
                let _ = ShowWindow(target, SW_RESTORE);
            }
        } else {
            if IsIconic(target).as_bool() {
                let _ = ShowWindow(target, SW_RESTORE);
            }
            let _ = ShowWindow(target, SW_MAXIMIZE);
        }
    }
    crate::automation::force_foreground_window(target);
}

#[cfg(not(windows))]
pub fn focus_and_isolate_window(target: impl crate::automation::AsWindowTarget) {
    let t = target.to_window_target();
    crate::automation::force_foreground_window(&t);
    crate::automation::trigger_window_scan_async_target(&t);
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            r#"tell application "System Events"
                set frontProc to (first process whose name contains "{t}")
                tell frontProc
                    set value of attribute "AXFullScreen" of front window to true
                end tell
            end tell"#
        );
        let _ = std::process::Command::new("osascript").args(["-e", &script]).status();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let user_wins = list_user_windows();
        for (win_id, title) in user_wins {
            if title.to_lowercase().contains(&t.to_lowercase()) || win_id == t {
                continue;
            }
            let _ = std::process::Command::new("xdotool")
                .args(["windowminimize", &win_id])
                .status();
        }
        if t.starts_with("0x") || t.starts_with("0X") {
            let _ = std::process::Command::new("wmctrl")
                .args(["-i", "-r", &t, "-b", "add,maximized_vert,maximized_horz"])
                .status();
        } else {
            let _ = std::process::Command::new("wmctrl")
                .args(["-r", &t, "-b", "add,maximized_vert,maximized_horz"])
                .status();
        }
    }
}

#[cfg(target_os = "macos")]
pub fn apply_window_rect(win_title_or_id: &str, x: i32, y: i32, width: i32, height: i32) {
    let proc_name = win_title_or_id.split(" - ").next().unwrap_or(win_title_or_id).trim();
    let script = format!(
        r#"tell application "System Events"
            tell process "{proc_name}"
                if (count of windows) > 0 then
                    set position of window 1 to {{{x}, {y}}}
                    set size of window 1 to {{{width}, {height}}}
                end if
            end tell
        end tell"#
    );
    let _ = std::process::Command::new("osascript").args(["-e", &script]).status();
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn apply_window_rect(win_id: &str, x: i32, y: i32, width: i32, height: i32) {
    // wmctrl -i -r <WIN_ID> -e 0,X,Y,W,H
    let geom = format!("0,{},{},{},{}", x.max(0), y.max(0), width.max(100), height.max(100));
    let _ = std::process::Command::new("wmctrl")
        .args(["-i", "-r", win_id, "-e", &geom])
        .status();
}

#[cfg(target_os = "macos")]
pub fn launch_browser_new_window(url: &str) -> Option<String> {
    let mac_browsers = [
        "Google Chrome",
        "Brave Browser",
        "Firefox",
        "Microsoft Edge",
        "Safari",
    ];
    for b in mac_browsers {
        if std::process::Command::new("open")
            .args(["-na", b, "--args", "--new-window", url])
            .status()
            .map_or(false, |s| s.success())
        {
            std::thread::sleep(std::time::Duration::from_millis(300));
            return get_active_macos_window();
        }
    }
    let _ = std::process::Command::new("open").arg(url).spawn();
    std::thread::sleep(std::time::Duration::from_millis(300));
    get_active_macos_window()
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn launch_browser_new_window(url: &str) -> Option<String> {
    let browsers = ["google-chrome", "chromium", "firefox", "brave-browser", "xdg-open"];
    for b in &browsers {
        if std::process::Command::new(b)
            .arg(url)
            .spawn()
            .is_ok()
        {
            std::thread::sleep(std::time::Duration::from_millis(300));
            return get_active_x11_window();
        }
    }
    None
}

/// Déclenche le balayage sonore binaural 3D représentant la disposition spatiale de la fenêtre active
pub fn trigger_screen_auditory_beacon_sweep(targets: &[crate::types::NumberedElementTarget]) {
    crate::audio_player::play_auditory_beacon_map_for_targets(targets);
}

/// Déclenche le balayage sonore binaural 3D représentant les fenêtres actives candidates à l'écran
pub fn trigger_windows_auditory_beacon_sweep(windows: &[crate::automation::SwitchWindowTarget]) {
    crate::audio_player::play_auditory_beacon_map_for_windows(windows);
}

#[cfg(windows)]
pub fn wait_for_new_window(
    initial_hwnds: &HashSet<isize>,
    timeout: Duration,
    request_id: u64,
) -> Option<HWND> {
    ensure_window_event_hook();
    let start = Instant::now();
    let (lock, cvar) = &WINDOW_EVENT_NOTIFIER;

    // Vérification initiale immédiate
    let current_windows = list_user_windows();
    for (hwnd, _) in &current_windows {
        if !initial_hwnds.contains(&(hwnd.0 as isize)) {
            return Some(*hwnd);
        }
    }

    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    while start.elapsed() < timeout {
        if request_id != 0 && crate::automation::is_request_cancelled(request_id) {
            return None;
        }

        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            break;
        }

        let wait_dur = remaining.min(Duration::from_millis(80));
        guard = cvar.wait_timeout(guard, wait_dur).unwrap_or_else(|e| e.into_inner()).0;

        let current_windows = list_user_windows();
        for (hwnd, _) in &current_windows {
            if !initial_hwnds.contains(&(hwnd.0 as isize)) {
                return Some(*hwnd);
            }
        }
    }

    None
}

#[cfg(not(windows))]
pub fn wait_for_new_window(
    initial_hwnds: &HashSet<isize>,
    timeout: Duration,
    request_id: u64,
) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if request_id != 0 && crate::automation::is_request_cancelled(request_id) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
        let current_windows = list_user_windows();
        for (id, _) in &current_windows {
            let hash = id.as_bytes().iter().fold(0isize, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as isize));
            if !initial_hwnds.contains(&hash) {
                return Some(id.clone());
            }
        }
    }
    None
}