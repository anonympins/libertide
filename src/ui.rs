use std::time::Duration;

#[cfg(windows)]
use windows::core::{w, Interface};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2,
    IUIAutomationElement, IUIAutomationElement2,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationLegacyIAccessiblePattern, IUIAutomationRangeValuePattern,
    IUIAutomationScrollItemPattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTextPattern,
    IUIAutomationTogglePattern, IUIAutomationValuePattern, TreeScope_Descendants,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_DataGridControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_ExpandCollapsePatternId, UIA_HeaderItemControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_InvokePatternId,
    UIA_LegacyIAccessiblePatternId, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_MenuItemControlTypeId, UIA_ProgressBarControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_RangeValuePatternId, UIA_ScrollBarControlTypeId, UIA_ScrollItemPatternId,
    UIA_ScrollPatternId, UIA_SelectionItemPatternId,
    UIA_SliderControlTypeId, UIA_SpinnerControlTypeId, UIA_TabControlTypeId,
    UIA_TabItemControlTypeId, UIA_TextPatternId, UIA_TogglePatternId, IUIAutomationTreeWalker,
    UIA_ToolBarControlTypeId, UIA_TreeItemControlTypeId, UIA_ValuePatternId,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId,
    UIA_ControlTypePropertyId, UIA_HelpTextPropertyId, UIA_IsKeyboardFocusablePropertyId,
    UIA_IsOffscreenPropertyId, UIA_ItemStatusPropertyId, UIA_ItemTypePropertyId,
    UIA_LocalizedControlTypePropertyId, UIA_NamePropertyId,
    UIA_GroupControlTypeId, UIA_SeparatorControlTypeId, UIA_TextControlTypeId,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    mouse_event, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, VIRTUAL_KEY,
};
#[cfg(not(windows))]
pub use crate::automation::{AsWindowTarget, NumberedElementTarget, VIRTUAL_KEY};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClassNameW, GetWindowRect, GetWindowTextW, PostMessageW, SetCursorPos, WindowFromPoint, WM_MOUSEWHEEL};

use crate::automation::{
    focus_browser_address_bar, force_foreground_window, format_url_for_navigation,
    is_browser_chrome_target, restore_if_iconic, send_hotkey, send_paste,
    write_to_browser_or_txt,
};
use crate::clipboard::{
    set_clipboard_text
};
use crate::pattern::{clean_words, extract_target_propositions, matches_pattern};
use crate::window_util::*;

#[cfg(windows)]
#[derive(Clone)]
pub struct UiaElementInfo {
    pub index: usize,
    pub element: IUIAutomationElement,
    pub automation_id: String,
    pub help_text: String,
    pub value_text: String,
    pub name: String,
    pub class_name: String,
    pub primary_class: String,
    pub data_attributes: Vec<(String, String)>,
    pub json_metadata: Option<serde_json::Value>,
    pub localized_type: String,
    pub aria_role: String,
    pub aria_label: String,
    pub aria_description: String,
    pub aria_indications: String,
    pub is_edit_or_textarea: bool,
    pub is_explicit_textarea: bool,
    pub is_input: bool,
    pub is_select: bool,
    pub is_option: bool,
    pub is_media: bool,
    pub is_slider: bool,
    pub is_toggle: bool,
    pub is_button: bool,
    pub is_link: bool,
    pub is_tab: bool,
    pub is_label: bool,
    pub is_focusable: bool,
    pub is_tabindex: bool,
    pub is_web_content: bool,
    pub is_browser_chrome: bool,
    pub is_offscreen: bool,
    pub click_x: i32,
    pub click_y: i32,
    pub rect: RECT,
    pub parent_rect: Option<RECT>,
    pub has_action_pattern: bool,
    pub pattern: Option<IUIAutomationInvokePattern>,
    pub area: i64,
}

#[cfg(not(windows))]
#[derive(Clone, Default, Debug)]
pub struct UiaElementInfo {
    pub index: usize,
    pub name: String,
    pub automation_id: String,
    pub help_text: String,
    pub value_text: String,
    pub class_name: String,
    pub primary_class: String,
    pub localized_type: String,
    pub aria_role: String,
    pub aria_label: String,
    pub aria_description: String,
    pub aria_indications: String,
    pub click_x: i32,
    pub click_y: i32,
    pub rect: [i32; 4],
    pub parent_rect: Option<[i32; 4]>,
    pub is_button: bool,
    pub is_link: bool,
    pub is_edit_or_textarea: bool,
    pub is_explicit_textarea: bool,
    pub is_input: bool,
    pub is_select: bool,
    pub is_option: bool,
    pub is_media: bool,
    pub is_slider: bool,
    pub is_toggle: bool,
    pub is_tab: bool,
    pub is_label: bool,
    pub is_focusable: bool,
    pub is_tabindex: bool,
    pub is_web_content: bool,
    pub is_browser_chrome: bool,
    pub is_offscreen: bool,
    pub has_action_pattern: bool,
    pub area: i64,
}

#[cfg(windows)]
pub fn click_element(
    x: i32,
    y: i32,
    element: Option<&IUIAutomationElement>,
    invoke_pattern: Option<&IUIAutomationInvokePattern>,
) {
    let mut click_x = x;
    let mut click_y = y;
    let work_area = get_desktop_work_area();

    // 1. Détection hors-écran & défilement automatique
    if let Some(elem) = element {
        unsafe {
            let is_offscreen = elem.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
            let needs_scroll = is_offscreen
                || click_x < work_area.left
                || click_x >= work_area.right
                || click_y < work_area.top
                || click_y >= work_area.bottom;

            if needs_scroll {
                if let Ok(pattern_unk) = elem.GetCurrentPattern(UIA_ScrollItemPatternId) {
                    if let Ok(scroll_pattern) = pattern_unk.cast::<IUIAutomationScrollItemPattern>() {
                        let _ = scroll_pattern.ScrollIntoView();
                        std::thread::sleep(Duration::from_millis(60));
                    }
                }
            }

            if let Ok(rect) = elem.CurrentBoundingRectangle() {
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                if width > 0 && height > 0 && (width <= 400 && height <= 160 || click_x <= 0 || click_y <= 0) {
                    click_x = rect.left + (width / 2);
                    click_y = rect.top + (height / 2);
                }
            }

            let _ = elem.SetFocus();
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    // 2. Priorisation des patterns programmatiques UIA
    let mut programmatic_success = false;

    if let Some(pattern) = invoke_pattern {
        unsafe {
            if pattern.Invoke().is_ok() {
                programmatic_success = true;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    } else if let Some(elem) = element {
        unsafe {
            if let Ok(unk) = elem.GetCurrentPattern(UIA_TogglePatternId) {
                if let Ok(tp) = unk.cast::<IUIAutomationTogglePattern>() {
                    if tp.Toggle().is_ok() {
                        programmatic_success = true;
                    }
                }
            }
            if !programmatic_success {
                if let Ok(unk) = elem.GetCurrentPattern(UIA_SelectionItemPatternId) {
                    if let Ok(sip) = unk.cast::<IUIAutomationSelectionItemPattern>() {
                        if sip.Select().is_ok() {
                            programmatic_success = true;
                        }
                    }
                }
            }
            if !programmatic_success {
                if let Ok(unk) = elem.GetCurrentPattern(UIA_ExpandCollapsePatternId) {
                    if let Ok(ecp) = unk.cast::<IUIAutomationExpandCollapsePattern>() {
                        if let Ok(state) = ecp.CurrentExpandCollapseState() {
                            if state.0 == 0 {
                                if ecp.Expand().is_ok() {
                                    programmatic_success = true;
                                }
                            } else if ecp.Collapse().is_ok() {
                                programmatic_success = true;
                            }
                        }
                    }
                }
            }
            if !programmatic_success {
                if let Ok(unk) = elem.GetCurrentPattern(UIA_LegacyIAccessiblePatternId) {
                    if let Ok(legacy) = unk.cast::<IUIAutomationLegacyIAccessiblePattern>() {
                        if let Ok(action_name) = legacy.CurrentDefaultAction() {
                            let act_str = action_name.to_string();
                            if !act_str.trim().is_empty() && legacy.DoDefaultAction().is_ok() {
                                programmatic_success = true;
                            }
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    if programmatic_success {
        return;
    }

    // 3. Clic souris physique : ne pas restreindre le curseur au work area si aucun élément spécifique n'est ciblé
    let safe_x = if element.is_some() {
        click_x.clamp(work_area.left + 2, (work_area.right - 2).max(work_area.left + 2))
    } else {
        click_x
    };
    let safe_y = if element.is_some() {
        click_y.clamp(work_area.top + 2, (work_area.bottom - 2).max(work_area.top + 2))
    } else {
        click_y
    };

    unsafe {
        let _ = SetCursorPos(safe_x, safe_y);
        std::thread::sleep(Duration::from_millis(20));

        // mouse_event garantit la génération native du clic au niveau du sous-système Windows
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        std::thread::sleep(Duration::from_millis(35));
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    }
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CGEventCreateMouseEvent(
        source: *const std::ffi::c_void,
        mouseType: u32,
        mouseCursorPosition: CGPoint,
        mouseButton: u32,
    ) -> *mut std::ffi::c_void;
    fn CGEventCreateKeyboardEvent(
        source: *mut std::ffi::c_void,
        virtualKey: u16,
        keyDown: bool,
    ) -> *mut std::ffi::c_void;
    fn CGEventKeyboardSetUnicodeString(
        event: *mut std::ffi::c_void,
        stringLength: usize,
        unicodeString: *const u16,
    );
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    fn CFRelease(cf: *mut std::ffi::c_void);
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[cfg(not(windows))]
pub fn click_element(x: i32, y: i32, _element: Option<&()>, _invoke_pattern: Option<&()>) {
    #[cfg(target_os = "macos")]
    {
        let pt = CGPoint { x: x as f64, y: y as f64 };
        unsafe {
            let move_evt = CGEventCreateMouseEvent(std::ptr::null(), 5 /* kCGEventMouseMoved */, pt, 0);
            if !move_evt.is_null() {
                CGEventPost(0, move_evt);
                CFRelease(move_evt);
            }
            std::thread::sleep(Duration::from_millis(15));
            let down_evt = CGEventCreateMouseEvent(std::ptr::null(), 1 /* kCGEventLeftMouseDown */, pt, 0);
            if !down_evt.is_null() {
                CGEventPost(0, down_evt);
                CFRelease(down_evt);
            }
            std::thread::sleep(Duration::from_millis(30));
            let up_evt = CGEventCreateMouseEvent(std::ptr::null(), 2 /* kCGEventLeftMouseUp */, pt, 0);
            if !up_evt.is_null() {
                CGEventPost(0, up_evt);
                CFRelease(up_evt);
            }
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // 1. Essai direct via D-Bus AT-SPI DeviceEventController (100% natif Wayland / X11)
        let atspi_ok = if let Some(conn) = crate::automation::get_atspi_connection() {
            let _ = conn.call_method(
                Some("org.a11y.atspi.Registry"),
                "/org/a11y/atspi/registry/deviceeventcontroller",
                Some("org.a11y.atspi.DeviceEventController"),
                "GenerateMouseEvent",
                &(x, y, "abs"),
            );
            std::thread::sleep(Duration::from_millis(15));
            let click_res = conn.call_method(
                Some("org.a11y.atspi.Registry"),
                "/org/a11y/atspi/registry/deviceeventcontroller",
                Some("org.a11y.atspi.DeviceEventController"),
                "GenerateMouseEvent",
                &(x, y, "b1c"),
            );
            click_res.is_ok()
        } else {
            false
        };

        if atspi_ok {
            return;
        }

        // 2. Repli rdev
        let click_ok = {
            crate::window_util::set_global_cursor_pos(x, y);
            std::thread::sleep(Duration::from_millis(15));
            let p = rdev::simulate(&rdev::EventType::ButtonPress(rdev::Button::Left)).is_ok();
            std::thread::sleep(Duration::from_millis(30));
            let r = rdev::simulate(&rdev::EventType::ButtonRelease(rdev::Button::Left)).is_ok();
            p && r
        };

        if !click_ok {
            if crate::automation::is_wayland_session() {
                // Essai libei ou fallback shell si nécessaire
                let moved = std::process::Command::new("ydotool")
                    .args(["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])
                    .status()
                    .map_or(false, |s| s.success());
                if moved {
                    std::thread::sleep(Duration::from_millis(25));
                    let clicked = std::process::Command::new("ydotool")
                        .args(["click", "0xC0"])
                        .status()
                        .map_or(false, |s| s.success());
                    if clicked { return; }
                }
            }
            let _ = std::process::Command::new("xdotool")
                .args(["mousemove", &x.to_string(), &y.to_string(), "click", "1"])
                .status();
        }
    }
}

#[cfg(windows)]
fn win_title_buf_to_string(hwnd: HWND) -> String {
    let mut title_buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if len > 0 {
        String::from_utf16_lossy(&title_buf[..len as usize])
    } else {
        String::new()
    }
}

#[cfg(windows)]
pub fn list_interactive_elements(hwnd: HWND) -> Vec<UiaElementInfo> {
    let mut results = Vec::new();
    if is_window_hung(hwnd) {
        eprintln!("[UIA] Fenêtre {:?} figée (sablier). Inspection UI ignorée.", hwnd.0);
        return results;
    }
    let (pid, _) = get_window_process_info(hwnd);
    let current_pid = std::process::id();
    if pid == current_pid {
        // Exclure formellement l'overlay et toutes les fenêtres de Libertide
        return results;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
        let Ok(uia) = uia else {
            return results;
        };

        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetTransactionTimeout(2000);
            let _ = uia2.SetConnectionTimeout(2000);
        }

        let Ok(window_element) = uia.ElementFromHandle(hwnd) else {
            return results;
        };

        let Ok(cond) = uia.ControlViewCondition() else {
            return results;
        };

        let cache_req = uia.CreateCacheRequest().ok();
        if let Some(ref req) = cache_req {
            let _ = req.AddProperty(UIA_ControlTypePropertyId);
            let _ = req.AddProperty(UIA_NamePropertyId);
            let _ = req.AddProperty(UIA_BoundingRectanglePropertyId);
            let _ = req.AddProperty(UIA_ClassNamePropertyId);
            let _ = req.AddProperty(UIA_IsOffscreenPropertyId);
            let _ = req.AddProperty(UIA_AutomationIdPropertyId);
            let _ = req.AddProperty(UIA_HelpTextPropertyId);
            let _ = req.AddProperty(UIA_ItemTypePropertyId);
            let _ = req.AddProperty(UIA_ItemStatusPropertyId);
            let _ = req.AddProperty(UIA_LocalizedControlTypePropertyId);
            let _ = req.AddProperty(UIA_IsKeyboardFocusablePropertyId);
        }

        let elements = match cache_req {
            Some(ref req) => window_element.FindAllBuildCache(TreeScope_Descendants, &cond, req),
            None => window_element.FindAll(TreeScope_Descendants, &cond),
        };
        let Ok(elements) = elements else {
            return results;
        };

        let mut class_win_buf = [0u16; 256];
        let cw_len = GetClassNameW(hwnd, &mut class_win_buf);
        let is_toast_window = if cw_len > 0 {
            let cname = String::from_utf16_lossy(&class_win_buf[..cw_len as usize]);
            is_toast_notification_window(hwnd, &cname, "")
        } else {
            false
        };

        let count = elements.Length().unwrap_or(0).clamp(0, 450);

        let mut doc_rect: Option<RECT> = None;
        for i in 0..count {
            if let Ok(item) = elements.GetElement(i) {
                let ctype = item.CachedControlType().or_else(|_| item.CurrentControlType()).unwrap_or_default();
                let class_name = item.CachedClassName().or_else(|_| item.CurrentClassName()).map(|b| b.to_string()).unwrap_or_default().to_lowercase();
                let is_doc = ctype == UIA_DocumentControlTypeId
                    || class_name.contains("renderwidget")
                    || class_name.contains("rootwebarea");
                if is_doc {
                    if let Ok(r) = item.CachedBoundingRectangle().or_else(|_| item.CurrentBoundingRectangle()) {
                        let w = r.right - r.left;
                        let h = r.bottom - r.top;
                        if w > 200 && h > 150 {
                            let replace = match doc_rect {
                                Some(cur) => (w as i64 * h as i64) > ((cur.right - cur.left) as i64 * (cur.bottom - cur.top) as i64),
                                None => true,
                            };
                            if replace {
                                doc_rect = Some(r);
                            }
                        }
                    }
                }
            }
        }

        let is_browser = doc_rect.is_some() || is_browser_hwnd(hwnd, "");

        for i in 0..count {
            if let Ok(item) = elements.GetElement(i) {
                let rect = item.CachedBoundingRectangle().or_else(|_| item.CurrentBoundingRectangle()).unwrap_or_default();
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                if width > 4 && height > 4 {
                    let ctype = item.CachedControlType().or_else(|_| item.CurrentControlType()).unwrap_or_default();
                    let class_name = item.CachedClassName().or_else(|_| item.CurrentClassName()).map(|b| b.to_string()).unwrap_or_default().to_lowercase();
                    let loc_type = item.CachedLocalizedControlType().or_else(|_| item.CurrentLocalizedControlType()).map(|b| b.to_string()).unwrap_or_default().to_lowercase();

                    // Exclusion stricte des barres de défilement, curseurs d'ascenseur et boutons associés
                    if ctype == UIA_ScrollBarControlTypeId
                        || class_name.contains("scrollbar")
                        || loc_type.contains("scrollbar")
                        || loc_type.contains("défilement")
                        || loc_type.contains("ascenseur")
                    {
                        continue;
                    }

                    let raw_name = item.CachedName().or_else(|_| item.CurrentName()).map(|b| b.to_string()).unwrap_or_default();
                    let mut name = raw_name.trim().to_string();
                    let automation_id = item.CachedAutomationId().or_else(|_| item.CurrentAutomationId()).map(|b| b.to_string()).unwrap_or_default();
                    let auto_id_lower = automation_id.to_lowercase();
                    let help_text = item.CachedHelpText().or_else(|_| item.CurrentHelpText()).map(|b| b.to_string()).unwrap_or_default().trim().to_string();
                    let item_type = item.CachedItemType().or_else(|_| item.CurrentItemType()).map(|b| b.to_string()).unwrap_or_default().to_lowercase();
                    let item_status_raw = item.CachedItemStatus().or_else(|_| item.CurrentItemStatus()).map(|b| b.to_string()).unwrap_or_default().trim().to_string();
                    let item_status = item_status_raw.to_lowercase();

                    let primary_class = class_name.split_whitespace().next().unwrap_or("").to_string();

                    let (aria_role, aria_properties) = if is_browser {
                        if let Ok(e2) = item.cast::<IUIAutomationElement2>() {
                            let r = e2.CurrentAriaRole().ok().map(|b| b.to_string()).unwrap_or_default();
                            let p = e2.CurrentAriaProperties().ok().map(|b| b.to_string()).unwrap_or_default();
                            (r, p)
                        } else {
                            (String::new(), String::new())
                        }
                    } else {
                        (String::new(), String::new())
                    };

                    let (data_attrs, json_metadata) = parse_data_attributes_and_json(&aria_properties, &item_status_raw, &help_text);
                    let (aria_label_opt, aria_desc_opt, indications_vec) = extract_aria_details(&aria_properties);
                    let aria_label = aria_label_opt.unwrap_or_default();
                    let aria_description = aria_desc_opt.unwrap_or_default();
                    let aria_indications = indications_vec.join(", ");

                    // Exclusion stricte des séparateurs de menu / barres d'outils
                    let is_separator = ctype == UIA_SeparatorControlTypeId
                        || loc_type.contains("séparateur")
                        || loc_type.contains("separator")
                        || class_name.contains("separator")
                        || auto_id_lower.contains("separator")
                        || name.eq_ignore_ascii_case("séparateur")
                        || name.eq_ignore_ascii_case("separateur")
                        || name.eq_ignore_ascii_case("separator");

                    if is_separator {
                        continue;
                    }

                    // Exclusion des conteneurs de groupement statiques ("Groupe")
                    let is_group = (ctype == UIA_GroupControlTypeId
                        || loc_type == "groupe"
                        || loc_type == "group"
                        || class_name.contains("groupbox")
                        || auto_id_lower.contains("groupbox")
                        || name.eq_ignore_ascii_case("groupe")
                        || name.eq_ignore_ascii_case("group"))
                        && ctype != UIA_ButtonControlTypeId
                        && ctype != UIA_MenuItemControlTypeId
                        && ctype != UIA_HyperlinkControlTypeId;

                    if is_group {
                        continue;
                    }

                    let mut is_window_control = false;

                    let is_sys_name = name.eq_ignore_ascii_case("système") || name.eq_ignore_ascii_case("system");

                    // Résolution sémantique et explicite des boutons système (Close, Maximize, Minimize, Restore, SystemMenu)
                    if is_sys_name
                        || auto_id_lower.contains("close")
                        || auto_id_lower.contains("maximize")
                        || auto_id_lower.contains("minimize")
                        || auto_id_lower.contains("restore")
                        || auto_id_lower.contains("systemmenu")
                    {
                        if auto_id_lower.contains("close") || class_name.contains("close") {
                            name = "Fermer la fenêtre (✕)".to_string();
                            is_window_control = true;
                        } else if auto_id_lower.contains("maximize") || class_name.contains("maximize") {
                            name = "Agrandir la fenêtre (□)".to_string();
                            is_window_control = true;
                        } else if auto_id_lower.contains("restore") || class_name.contains("restore") {
                            name = "Restaurer la fenêtre (⧉)".to_string();
                            is_window_control = true;
                        } else if auto_id_lower.contains("minimize") || class_name.contains("minimize") {
                            name = "Réduire la fenêtre (—)".to_string();
                            is_window_control = true;
                        } else if auto_id_lower.contains("systemmenu") || auto_id_lower == "systemmenubar" || class_name.contains("systemmenu") {
                            name = "Menu Système de la fenêtre".to_string();
                            is_window_control = true;
                        } else if is_sys_name {
                            if !help_text.is_empty() {
                                name = help_text.clone();
                            } else if !aria_label.is_empty() {
                                name = aria_label.clone();
                            } else {
                                let mut win_r = RECT::default();
                                if GetWindowRect(hwnd, &mut win_r).is_ok() {
                                    let dist_from_right = (win_r.right - rect.right).max(0);
                                    let dist_from_left = (rect.left - win_r.left).max(0);
                                    if rect.top <= win_r.top + 70 {
                                        if dist_from_right < 60 {
                                            name = "Fermer la fenêtre (✕)".to_string();
                                            is_window_control = true;
                                        } else if dist_from_right < 115 {
                                            name = "Agrandir / Restaurer (□)".to_string();
                                            is_window_control = true;
                                        } else if dist_from_right < 170 {
                                            name = "Réduire la fenêtre (—)".to_string();
                                            is_window_control = true;
                                        } else if dist_from_left < 70 {
                                            name = "Menu Système (icône)".to_string();
                                            is_window_control = true;
                                        } else {
                                            name = format!("Contrôle fenêtre ({})", if !loc_type.is_empty() { &loc_type } else { "Système" });
                                            is_window_control = true;
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let is_devtools = class_name.contains("devtools")
                        || automation_id.to_lowercase().contains("devtools")
                        || loc_type.contains("devtools")
                        || name.to_lowercase().starts_with("devtools")
                        || class_name.contains("inspector")
                        || automation_id.to_lowercase().contains("inspector")
                        || class_name.contains("treeview") && (name.contains("<") && name.contains(">"))
                        || class_name.contains("consoleview")
                        || class_name.contains("networkpanel")
                        || class_name.contains("sourcespanel")
                        || automation_id.to_lowercase().starts_with("elements-tab")
                        || automation_id.to_lowercase().starts_with("console-tab");
                    if is_devtools {
                        continue;
                    }

                    let is_swing_tab_class = class_name.contains("editortabs")
                        || class_name.contains("jbtabs")
                        || class_name.contains("tablabel")
                        || class_name.contains("singlerowlayout");

                    let has_source_ext = {
                        let n = name.to_lowercase();
                        n.ends_with(".rs")
                            || n.ends_with(".toml")
                            || n.ends_with(".json")
                            || n.ends_with(".md")
                            || n.ends_with(".txt")
                            || n.ends_with(".js")
                            || n.ends_with(".ts")
                            || n.ends_with(".py")
                            || n.ends_with(".java")
                            || n.ends_with(".c")
                            || n.ends_with(".cpp")
                    };

                    let is_top_editor_area = doc_rect.map_or(rect.top < 350, |dr| rect.top <= dr.top + 80);

                    let is_tab_candidate = ctype == UIA_TabItemControlTypeId
                        || ctype == UIA_TabControlTypeId
                        || loc_type.contains("onglet")
                        || loc_type.contains("tab")
                        || class_name.contains("tab")
                        || automation_id.to_lowercase().contains("tab")
                        || is_swing_tab_class
                        || (has_source_ext && is_top_editor_area && height < 50);

                    let is_offscreen = item.CachedIsOffscreen().or_else(|_| item.CurrentIsOffscreen()).map(|b| b.as_bool()).unwrap_or(false);
                    let is_in_web = doc_rect.is_some() || is_browser_hwnd(hwnd, "");
                    if is_offscreen && !is_tab_candidate && !is_toast_window && !is_in_web {
                        continue;
                    }
                    let is_edit_type = ctype == UIA_EditControlTypeId || ctype == UIA_DocumentControlTypeId;

                    let is_root_web_area = class_name.contains("rootwebarea")
                        || loc_type.contains("rootwebarea")
                        || automation_id.to_lowercase().contains("rootwebarea");
                    if is_root_web_area {
                        continue;
                    }

                    let may_have_value = is_edit_type
                        || ctype == UIA_SliderControlTypeId
                        || ctype == UIA_ProgressBarControlTypeId
                        || ctype == UIA_ComboBoxControlTypeId
                        || ctype == UIA_SpinnerControlTypeId
                        || class_name.contains("edit")
                        || class_name.contains("input")
                        || class_name.contains("slider")
                        || class_name.contains("textarea")
                        || class_name.contains("search");

                    let mut value_text = String::new();
                    if may_have_value {
                        value_text = item
                            .GetCurrentPattern(UIA_ValuePatternId)
                            .ok()
                            .and_then(|p| p.cast::<IUIAutomationValuePattern>().ok())
                            .and_then(|vp| vp.CurrentValue().ok())
                            .map(|b| b.to_string())
                            .unwrap_or_default()
                            .trim().to_string();

                        if value_text.is_empty() {
                            if let Ok(p) = item.GetCurrentPattern(UIA_RangeValuePatternId) {
                                if let Ok(rvp) = p.cast::<IUIAutomationRangeValuePattern>() {
                                    if let Ok(val) = rvp.CurrentValue() {
                                        value_text = format!("{:.0}", val);
                                    }
                                }
                            }
                        }

                        if value_text.is_empty() {
                            if let Ok(p) = item.GetCurrentPattern(UIA_LegacyIAccessiblePatternId) {
                                if let Ok(legacy) = p.cast::<IUIAutomationLegacyIAccessiblePattern>() {
                                    if let Ok(val) = legacy.CurrentValue() {
                                        let s = val.to_string();
                                        if !s.trim().is_empty() {
                                            value_text = s.trim().to_string();
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let is_swing_editor_class = class_name.contains("editorcomponent")
                        || class_name.contains("editorpane")
                        || class_name.contains("jtextarea")
                        || class_name.contains("jtextpane")
                        || class_name.contains("consoleview")
                        || (class_name.contains("canvas") && (class_name.contains("awt") || class_name.contains("sun") || (width > 250 && height > 150)));

                    let is_editor_win = is_editor_window(hwnd, &name, &primary_class);

                    let is_focusable = item.CachedIsKeyboardFocusable().or_else(|_| item.CurrentIsKeyboardFocusable()).map(|b| b.as_bool()).unwrap_or(false) || is_swing_editor_class;
                    let is_explicit_textarea = class_name.contains("textarea")
                        || loc_type.contains("textarea")
                        || is_swing_editor_class
                        || loc_type.contains("zone de texte")
                        || aria_role.to_lowercase() == "textbox" && height >= 35
                        || (is_edit_type && height >= 35);

                    let is_aria_input = aria_role.to_lowercase().contains("textbox")
                        || aria_role.to_lowercase().contains("searchbox")
                        || aria_role.to_lowercase().contains("combobox")
                        || aria_properties.to_lowercase().contains("role=textbox")
                        || aria_properties.to_lowercase().contains("role=searchbox");

                    let is_input = !is_explicit_textarea && (is_edit_type
                        || is_aria_input
                        || (is_editor_win && is_swing_editor_class)
                        || class_name.contains("input")
                        || loc_type.contains("input")
                        || class_name.contains("edit")
                        || loc_type.contains("edit")
                        || loc_type.contains("saisie"));

                    let is_select = ctype == UIA_ComboBoxControlTypeId
                        || ctype == UIA_ListControlTypeId
                        || ctype == UIA_DataGridControlTypeId
                        || loc_type.contains("liste déroulante")
                        || loc_type.contains("combobox")
                        || loc_type.contains("select")
                        || loc_type.contains("menu déroulant")
                        || aria_role.to_lowercase().contains("combobox")
                        || aria_role.to_lowercase().contains("listbox")
                        || aria_role.to_lowercase().contains("select")
                        || class_name.contains("select")
                        || class_name.contains("combobox")
                        || automation_id.to_lowercase().contains("select");

                    let is_slider = ctype == UIA_SliderControlTypeId
                        || ctype == UIA_ProgressBarControlTypeId
                        || ctype == UIA_SpinnerControlTypeId
                        || loc_type.contains("curseur")
                        || loc_type.contains("slider")
                        || class_name.contains("slider");

                    let is_toggle = ctype == UIA_CheckBoxControlTypeId
                        || ctype == UIA_RadioButtonControlTypeId
                        || loc_type.contains("case à cocher")
                        || loc_type.contains("bascule")
                        || loc_type.contains("toggle")
                        || loc_type.contains("commutateur");

                    let is_label = (ctype == UIA_TextControlTypeId
                        || loc_type.contains("étiquette")
                        || loc_type.contains("etiquette")
                        || loc_type.contains("label")
                        || loc_type.contains("texte statique")
                        || loc_type.contains("static text")
                        || aria_role == "label"
                        || aria_role == "status"
                        || aria_role == "caption")
                        && ctype != UIA_ButtonControlTypeId
                        && ctype != UIA_HyperlinkControlTypeId;

                    let is_option = ctype == UIA_ListItemControlTypeId
                        || ctype == UIA_TreeItemControlTypeId
                        || ctype == UIA_MenuItemControlTypeId
                        || ctype == UIA_DataItemControlTypeId
                        || aria_role == "option"
                        || aria_role == "listitem"
                        || aria_role == "menuitem"
                        || loc_type.contains("option")
                        || loc_type.contains("élément de liste")
                        || loc_type.contains("suggestion")
                        || class_name.contains("suggestion")
                        || class_name.contains("dropdown")
                        || class_name.contains("popup")
                        || automation_id.to_lowercase().contains("option");

                    let is_media = aria_role == "video"
                        || aria_role == "audio"
                        || aria_role == "media"
                        || loc_type.contains("vidéo")
                        || loc_type.contains("video")
                        || loc_type.contains("audio")
                        || loc_type.contains("lecteur")
                        || loc_type.contains("player")
                        || class_name.contains("video-stream")
                        || class_name.contains("html5-main-video")
                        || class_name.contains("html5-video-player")
                        || class_name.contains("jw-video")
                        || class_name.contains("vjs-tech")
                        || (class_name.contains("video") && !class_name.contains("vide"))
                        || class_name.contains("audio")
                        || automation_id.to_lowercase().contains("video")
                        || automation_id.to_lowercase().contains("audio")
                        || automation_id.to_lowercase().contains("player");

                    let is_edit_or_textarea = is_explicit_textarea || is_input || is_select;

                    let is_role_button = aria_role == "button"
                        || aria_role.contains("button")
                        || aria_role.contains("bouton")
                        || aria_role.contains("switch")
                        || aria_role.contains("checkbox")
                        || aria_properties.contains("role=button");

                    let has_button_data = data_attrs.iter().any(|(k, v)| {
                        (k.contains("role") && v == "button")
                            || (k.contains("action") && (v.contains("click") || v.contains("submit") || v.contains("btn")))
                            || (k.contains("test") && (v.contains("btn") || v.contains("button")))
                    });

                    let aria_props_lower = aria_properties.to_lowercase();
                    let is_btn_styling = class_name.contains("button")
                        || class_name.contains("btn")
                        || aria_props_lower.contains("class=btn")
                        || aria_props_lower.contains("class=\"btn")
                        || aria_props_lower.contains("class='btn")
                        || aria_props_lower.contains("btn-")
                        || aria_props_lower.contains("btn_")
                        || aria_props_lower.contains("button");

                    let is_action_or_download_cta = {
                        let n_low = name.to_lowercase();
                        n_low.contains("télécharg")
                            || n_low.contains("telecharg")
                            || n_low.contains("download")
                            || n_low.contains("installer")
                    };

                    let is_close_or_cross = name == "×"
                        || name == "✕"
                        || name == "⨯"
                        || name == "x"
                        || name == "X"
                        || name.contains("Fermer")
                        || class_name.contains("close")
                        || class_name.contains("dismiss")
                        || class_name.contains("cross")
                        || automation_id.to_lowercase().contains("close")
                        || automation_id.to_lowercase().contains("dismiss")
                        || aria_label.to_lowercase().contains("fermer")
                        || aria_label.to_lowercase().contains("close");

                    let is_button = ctype == UIA_ButtonControlTypeId
                        || ctype == UIA_MenuItemControlTypeId
                        || ctype == UIA_HeaderItemControlTypeId
                        || ctype == UIA_ImageControlTypeId && (!name.is_empty() || !aria_label.is_empty())
                        || ctype == UIA_ToolBarControlTypeId
                        || loc_type.contains("bouton")
                        || loc_type.contains("button")
                        || is_role_button
                        || has_button_data
                        || is_btn_styling
                        || is_action_or_download_cta
                        || is_close_or_cross
                        || is_media
                        || is_slider
                        || is_toggle
                        || class_name.contains("button")
                        || class_name.contains("btn")
                        || automation_id.to_lowercase().contains("button")
                        || automation_id.to_lowercase().contains("btn");

                    if is_close_or_cross && (name.is_empty() || name == "×" || name == "✕" || name == "⨯" || name.eq_ignore_ascii_case("x")) {
                        name = "Fermer (croix ✕)".to_string();
                        is_window_control = true;
                    } else if is_media && name.is_empty() {
                        let is_aud = aria_role == "audio" || loc_type.contains("audio") || class_name.contains("audio");
                        name = if is_aud {
                            "Lecteur audio (cliquer pour jouer)".to_string()
                        } else {
                            "Lecteur vidéo (cliquer pour jouer)".to_string()
                        };
                    }

                    let is_role_link = aria_role == "link"
                        || aria_role.contains("link")
                        || aria_role.contains("lien")
                        || aria_properties.contains("role=link")
                        || item_type.contains("link")
                        || item_type.contains("lien")
                        || item_status.contains("link")
                        || class_name.contains("role-link")
                        || (class_name.contains("link") && !is_edit_type);

                    let is_link = (ctype == UIA_HyperlinkControlTypeId
                        || loc_type.contains("lien")
                        || loc_type.contains("link")
                        || loc_type.contains("hyperlink")
                        || is_role_link)
                        && !is_btn_styling
                        && !is_action_or_download_cta;

                    let is_tab = is_tab_candidate;

                    let (is_web_content, is_browser_chrome) = match doc_rect {
                        Some(dr) => {
                            if rect.bottom <= (dr.top + 5) { (false, true) } else { (true, false) }
                        }
                        None => (false, false),
                    };

                    if !aria_label.is_empty() {
                        if name.is_empty() || is_poor_or_redundant_link(&name) {
                            name = aria_label.clone();
                        } else if !name.to_lowercase().contains(&aria_label.to_lowercase()) {
                            if aria_label.to_lowercase().contains(&name.to_lowercase()) {
                                name = aria_label.clone();
                            } else {
                                name = format!("{name} [aria: {aria_label}]");
                            }
                        }
                    }

                    let has_tabindex = (aria_properties.contains("tabindex")
                        && !aria_properties.contains("tabindex=-1"))
                        || (is_web_content && (is_focusable || is_option || is_media) && !is_edit_or_textarea && !is_link && !is_button);
                    let is_tabindex = has_tabindex;

                    if is_browser_chrome && !name.is_empty() && !name.starts_with("[Navigateur]") && !is_window_control {
                        name = format!("[Navigateur] {name}");
                    }

                    if is_label && name.trim().len() < 2 {
                        continue;
                    }

                    const MAX_INTERACTIVE_TEXT_LEN: usize = 110;
                    if (name.is_empty() || is_tabindex || is_label) && (is_link || is_button || is_tab || is_tabindex || is_focusable || is_label) {
                        if let Some(txt) = extract_inner_text(&uia, &item, MAX_INTERACTIVE_TEXT_LEN) {
                            if name.is_empty() {
                                name = txt;
                            } else if is_tabindex && name != txt && !name.contains(&txt) {
                                let combined = format!("{name} {txt}");
                                name = combined.chars().take(MAX_INTERACTIVE_TEXT_LEN).collect();
                            }
                        }
                    }

                    if name.is_empty() {
                        if let Some((_, val)) = data_attrs.iter().find(|(k, _)| k.contains("test") || k.contains("action") || k.contains("target")) {
                            name = format!("[data: {val}]");
                        } else if !primary_class.is_empty() && (is_button || is_link || is_tab || is_edit_or_textarea) {
                            name = format!(".{primary_class}");
                        }
                    }

                    if is_swing_editor_class && (name.is_empty() || name.to_lowercase().contains("canvas")) {
                        name = extract_filename_from_title(&win_title_buf_to_string(hwnd))
                            .map(|f| format!("Éditeur de code ({f})"))
                            .unwrap_or_else(|| "Zone d'édition de code".to_string());
                    }

                    if name.is_empty() && aria_label.is_empty() && automation_id.is_empty() && help_text.is_empty() && value_text.is_empty()
                        && data_attrs.is_empty() && primary_class.is_empty()
                        && !is_edit_or_textarea && !is_button && !is_link && !is_tab && !is_focusable && !is_tabindex && !is_media && !is_slider && !is_toggle && !is_label {
                        continue;
                    }

                    let click_x = rect.left + width / 2;
                    let click_y = rect.top + height / 2;
                    let mut pattern = None;
                    let mut has_toggle = false;
                    let mut has_sel_item = false;
                    let mut has_expand = false;
                    let mut has_legacy = false;

                    let may_have_action = is_button || is_link || is_tab || is_option || is_toggle || is_select;
                    if may_have_action {
                        pattern = item.GetCurrentPattern(UIA_InvokePatternId)
                            .ok()
                            .and_then(|p| p.cast::<IUIAutomationInvokePattern>().ok());

                        if pattern.is_some() {
                            // Couvert par InvokePattern
                        } else if is_toggle {
                            has_toggle = item.GetCurrentPattern(UIA_TogglePatternId).is_ok();
                        } else if is_option || is_select || is_tab {
                            has_sel_item = item.GetCurrentPattern(UIA_SelectionItemPatternId).is_ok();
                            if !has_sel_item {
                                has_expand = item.GetCurrentPattern(UIA_ExpandCollapsePatternId).is_ok();
                            }
                        } else {
                            has_expand = item.GetCurrentPattern(UIA_ExpandCollapsePatternId).is_ok();
                            if !has_expand {
                                has_legacy = item.GetCurrentPattern(UIA_LegacyIAccessiblePatternId)
                                    .ok()
                                    .and_then(|p| p.cast::<IUIAutomationLegacyIAccessiblePattern>().ok())
                                    .and_then(|l| l.CurrentDefaultAction().ok())
                                    .map(|b| !b.to_string().trim().is_empty())
                                    .unwrap_or(false);
                            }
                        }
                    }
                    let has_action_pattern = pattern.is_some() || has_toggle || has_sel_item || has_expand || has_legacy;
                    let area = (width as i64) * (height as i64);
                    let index = results.len() + 1;
                    let parent_rect = None;

                    results.push(UiaElementInfo {
                        index,
                        element: item,
                        automation_id,
                        help_text,
                        value_text,
                        name,
                        class_name,
                        primary_class,
                        data_attributes: data_attrs,
                        json_metadata,
                        localized_type: loc_type,
                        aria_role,
                        aria_label,
                        aria_description,
                        aria_indications,
                        is_edit_or_textarea,
                        is_explicit_textarea,
                        is_input,
                        is_select,
                        is_option,
                        is_media,
                        is_slider,
                        is_toggle,
                        is_button,
                        is_link,
                        is_tab,
                        is_label,
                        is_focusable,
                        is_tabindex,
                        is_web_content,
                        is_browser_chrome,
                        is_offscreen,
                        click_x,
                        click_y,
                        rect,
                        parent_rect,
                        has_action_pattern,
                        pattern,
                        area,
                    });
                }
            }
        }
        results.sort_by_key(|e| !e.is_tab);
    }
    results
}

#[cfg(not(windows))]
pub fn list_interactive_elements(_target: impl AsWindowTarget) -> Vec<UiaElementInfo> {
    let targets = crate::automation::collect_numbered_targets_for_active_window();
    targets
        .into_iter()
        .map(|t| {
            let lower = t.name.to_lowercase();
            let is_btn = lower.contains("button") || lower.contains("bouton");
            let is_lnk = lower.contains("link") || lower.contains("lien");
            let is_input = lower.contains("text") || lower.contains("entry") || lower.contains("champ");
            let is_label = lower.contains("label") || lower.contains("étiquette") || lower.contains("static");
            let w = (t.rect[2] - t.rect[0]).max(1) as i64;
            let h = (t.rect[3] - t.rect[1]).max(1) as i64;
            UiaElementInfo {
                index: t.index,
                name: t.name.clone(),
                automation_id: String::new(),
                help_text: String::new(),
                value_text: String::new(),
                class_name: String::new(),
                primary_class: String::new(),
                localized_type: String::new(),
                aria_role: String::new(),
                aria_label: t.name,
                aria_description: String::new(),
                aria_indications: String::new(),
                click_x: t.click_x,
                click_y: t.click_y,
                rect: t.rect,
                parent_rect: None,
                is_button: is_btn,
                is_link: is_lnk,
                is_edit_or_textarea: is_input,
                is_explicit_textarea: is_input,
                is_input,
                is_select: false,
                is_option: false,
                is_media: false,
                is_slider: false,
                is_toggle: false,
                is_tab: false,
                is_label,
                is_focusable: true,
                is_tabindex: false,
                is_web_content: false,
                is_browser_chrome: false,
                is_offscreen: false,
                has_action_pattern: is_btn || is_lnk,
                area: w * h,
            }
        })
        .collect()
}

#[cfg(windows)]
pub fn has_focused_textarea(_hwnd: HWND) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia): Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
            return false;
        };
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetTransactionTimeout(200);
            let _ = uia2.SetConnectionTimeout(200);
        }
        let Ok(focused) = uia.GetFocusedElement() else {
            return false;
        };

        let overlay_hwnd = FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()));
        if let Ok(native_handle) = focused.CurrentNativeWindowHandle() {
            let h = HWND(native_handle.0 as _);
            if !h.0.is_null() && h == overlay_hwnd {
                return false;
            }
        }

        let ctype = focused.CurrentControlType().unwrap_or_default();
        let is_edit = ctype == UIA_EditControlTypeId || ctype == UIA_DocumentControlTypeId;
        let class_name = focused.CurrentClassName().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let loc_type = focused.CurrentLocalizedControlType().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let automation_id = focused.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let height = focused.CurrentBoundingRectangle().map(|r| r.bottom - r.top).unwrap_or(0);

        let is_root_web_area = class_name.contains("rootwebarea")
            || loc_type.contains("rootwebarea")
            || automation_id.contains("rootwebarea");
        if is_root_web_area {
            return false;
        }

        class_name.contains("textarea")
            || loc_type.contains("textarea")
            || loc_type.contains("zone de texte")
            || (is_edit && height >= 35)
    }
}

#[cfg(windows)]
pub fn get_focused_element_narration() -> Option<(String, [i32; 4])> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia): Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
            return None;
        };
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetTransactionTimeout(150);
            let _ = uia2.SetConnectionTimeout(150);
        }
        let Ok(focused) = uia.GetFocusedElement() else {
            return None;
        };

        let overlay_hwnd = FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()));
        if let Ok(native_handle) = focused.CurrentNativeWindowHandle() {
            let h = HWND(native_handle.0 as _);
            if !h.0.is_null() && h == overlay_hwnd {
                return None;
            }
        }

        let rect = focused.CurrentBoundingRectangle().map(|r| [r.left, r.top, r.right, r.bottom]).unwrap_or_default();
        let class_name = focused.CurrentClassName().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let loc_type = focused.CurrentLocalizedControlType().map(|b| b.to_string()).unwrap_or_default().trim().to_string();
        let ctype = focused.CurrentControlType().unwrap_or_default();

        let is_root_web_area = class_name.contains("rootwebarea") || loc_type.eq_ignore_ascii_case("rootwebarea");
        if is_root_web_area {
            return None;
        }

        let raw_name = focused.CurrentName().map(|b| b.to_string()).unwrap_or_default();
        let name = raw_name.trim().to_string();

        let role = if ctype == UIA_ButtonControlTypeId || loc_type.to_lowercase().contains("bouton") || loc_type.to_lowercase().contains("button") {
            "bouton"
        } else if ctype == UIA_HyperlinkControlTypeId || loc_type.to_lowercase().contains("lien") || loc_type.to_lowercase().contains("link") {
            "lien"
        } else if ctype == UIA_EditControlTypeId || loc_type.to_lowercase().contains("saisie") || loc_type.to_lowercase().contains("input") {
            "champ de saisie"
        } else if ctype == UIA_DocumentControlTypeId || loc_type.to_lowercase().contains("zone de texte") || loc_type.to_lowercase().contains("textarea") {
            "zone de texte"
        } else if ctype == UIA_CheckBoxControlTypeId || loc_type.to_lowercase().contains("case") || loc_type.to_lowercase().contains("check") {
            "case à cocher"
        } else if ctype == UIA_RadioButtonControlTypeId || loc_type.to_lowercase().contains("radio") {
            "bouton radio"
        } else if ctype == UIA_ComboBoxControlTypeId || loc_type.to_lowercase().contains("déroulante") || loc_type.to_lowercase().contains("combobox") || loc_type.to_lowercase().contains("select") {
            "liste déroulante"
        } else if ctype == UIA_TabItemControlTypeId || ctype == UIA_TabControlTypeId || loc_type.to_lowercase().contains("onglet") || loc_type.to_lowercase().contains("tab") {
            "onglet"
        } else if ctype == UIA_SliderControlTypeId || loc_type.to_lowercase().contains("curseur") || loc_type.to_lowercase().contains("slider") {
            "curseur"
        } else if ctype == UIA_MenuItemControlTypeId || loc_type.to_lowercase().contains("menu") {
            "élément de menu"
        } else if ctype == UIA_ListItemControlTypeId || loc_type.to_lowercase().contains("liste") {
            "élément de liste"
        } else if !loc_type.is_empty() {
            &loc_type
        } else {
            "contrôle"
        };

        let mut state_desc = String::new();

        if let Ok(unk) = focused.GetCurrentPattern(UIA_TogglePatternId) {
            if let Ok(tp) = unk.cast::<IUIAutomationTogglePattern>() {
                if let Ok(state) = tp.CurrentToggleState() {
                    match state.0 {
                        1 => state_desc = "coché".to_string(),
                        0 => state_desc = "décoché".to_string(),
                        _ => {}
                    }
                }
            }
        }

        if state_desc.is_empty() {
            if let Ok(unk) = focused.GetCurrentPattern(UIA_SelectionItemPatternId) {
                if let Ok(sip) = unk.cast::<IUIAutomationSelectionItemPattern>() {
                    if let Ok(sel) = sip.CurrentIsSelected() {
                        if sel.as_bool() {
                            state_desc = "sélectionné".to_string();
                        }
                    }
                }
            }
        }

        if state_desc.is_empty() {
            if let Ok(unk) = focused.GetCurrentPattern(UIA_ExpandCollapsePatternId) {
                if let Ok(ecp) = unk.cast::<IUIAutomationExpandCollapsePattern>() {
                    if let Ok(st) = ecp.CurrentExpandCollapseState() {
                        match st.0 {
                            0 => state_desc = "replié".to_string(),
                            1 => state_desc = "développé".to_string(),
                            _ => {}
                        }
                    }
                }
            }
        }

        let mut val_text = focused
            .GetCurrentPattern(UIA_ValuePatternId)
            .ok()
            .and_then(|p| p.cast::<IUIAutomationValuePattern>().ok())
            .and_then(|vp| vp.CurrentValue().ok())
            .map(|b| b.to_string())
            .unwrap_or_default()
            .trim().to_string();

        if val_text.is_empty() {
            if let Ok(p) = focused.GetCurrentPattern(UIA_RangeValuePatternId) {
                if let Ok(rvp) = p.cast::<IUIAutomationRangeValuePattern>() {
                    if let Ok(v) = rvp.CurrentValue() {
                        val_text = format!("{:.0}", v);
                    }
                }
            }
        }

        let mut speech_parts = Vec::new();
        if !name.is_empty() {
            speech_parts.push(name);
        }
        speech_parts.push(role.to_string());
        if !state_desc.is_empty() {
            speech_parts.push(state_desc);
        } else if !val_text.is_empty() && speech_parts.first() != Some(&val_text) {
            let truncated_val: String = val_text.chars().take(60).collect();
            speech_parts.push(format!("valeur: {truncated_val}"));
        }

        let speech = speech_parts.join(", ");
        if speech.trim().is_empty() {
            return None;
        }

        Some((speech, rect))
    }
}

#[cfg(not(windows))]
pub fn get_focused_element_narration() -> Option<(String, [i32; 4])> {
    #[cfg(target_os = "macos")]
    {
        let elements = crate::automation::query_macos_ax_elements();
        if let Some(first) = elements.into_iter().next() {
            let role = match first.role.strip_prefix("AX").unwrap_or(&first.role) {
                "TextField" => "champ de saisie",
                "TextArea" => "zone de texte",
                "Button" => "bouton",
                "CheckBox" => "case à cocher",
                "RadioButton" => "bouton radio",
                "PopUpButton" | "ComboBox" => "liste déroulante",
                "Link" => "lien",
                "Tab" => "onglet",
                _ => "contrôle",
            };
            let mut parts = Vec::new();
            if !first.name.is_empty() {
                parts.push(first.name);
            }
            parts.push(role.to_string());
            if !first.value.is_empty() {
                parts.push(format!("valeur: {}", first.value));
            }
            let speech = parts.join(", ");
            return Some((speech, [first.x, first.y, first.x + first.width, first.y + first.height]));
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let elements = crate::automation::query_atspi_elements();
        if let Some(first) = elements.into_iter().find(|e| !e.value.is_empty() || e.role.contains("entry") || e.role.contains("text") || e.role.contains("button")) {
            let role = match first.role.as_str() {
                "entry" | "password-text" => "champ de saisie",
                "push-button" => "bouton",
                "link" => "lien",
                "page-tab" => "onglet",
                "check-box" => "case à cocher",
                "radio-button" => "bouton radio",
                "combo-box" => "liste déroulante",
                _ => "contrôle",
            };
            let mut parts = Vec::new();
            if !first.name.is_empty() {
                parts.push(first.name);
            }
            parts.push(role.to_string());
            if !first.value.is_empty() {
                parts.push(format!("valeur: {}", first.value));
            }
            let speech = parts.join(", ");
            return Some((speech, [first.x, first.y, first.x + first.width, first.y + first.height]));
        }
    }
    None
}

#[cfg(windows)]
pub fn has_focused_text_input(_hwnd: HWND) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia): Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
            return false;
        };
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetTransactionTimeout(200);
            let _ = uia2.SetConnectionTimeout(200);
        }
        let Ok(focused) = uia.GetFocusedElement() else {
            return false;
        };

        let overlay_hwnd = FindWindowW(None, w!("Libertide overlay")).unwrap_or(HWND(std::ptr::null_mut()));
        if let Ok(native_handle) = focused.CurrentNativeWindowHandle() {
            let h = HWND(native_handle.0 as _);
            if !h.0.is_null() && h == overlay_hwnd {
                return false;
            }
        }

        let ctype = focused.CurrentControlType().unwrap_or_default();
        let is_edit = ctype == UIA_EditControlTypeId || ctype == UIA_DocumentControlTypeId;
        let class_name = focused.CurrentClassName().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let loc_type = focused.CurrentLocalizedControlType().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
        let automation_id = focused.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default().to_lowercase();

        let is_root_web_area = class_name.contains("rootwebarea")
            || loc_type.contains("rootwebarea")
            || automation_id.contains("rootwebarea");
        if is_root_web_area {
            return false;
        }

        if is_edit {
            return true;
        }

        class_name.contains("input")
            || class_name.contains("edit")
            || class_name.contains("textarea")
            || class_name.contains("textbox")
            || class_name.contains("searchbox")
            || loc_type.contains("saisie")
            || loc_type.contains("edit")
            || loc_type.contains("texte")
            || loc_type.contains("input")
    }
}

#[cfg(not(windows))]
pub fn has_focused_text_input(_target: impl AsWindowTarget) -> bool {
    crate::automation::get_active_field_content().is_some()
}

#[cfg(not(windows))]
pub fn has_focused_textarea(_target: impl AsWindowTarget) -> bool {
    crate::automation::get_active_field_content().is_some()
}

#[cfg(windows)]
pub fn refocus_largest_textarea_or_fallback(hwnd: HWND) -> bool {
    let elements = list_interactive_elements(hwnd);
    if elements.is_empty() {
        return false;
    }

    let has_web = elements.iter().any(|e| e.is_web_content);
    let mut textareas: Vec<&UiaElementInfo> = elements
        .iter()
        .filter(|e| (!has_web || !e.is_browser_chrome) && e.is_explicit_textarea)
        .collect();
    textareas.sort_by(|a, b| b.area.cmp(&a.area));

    if let Some(target) = textareas.first() {
        unsafe { let _ = target.element.SetFocus(); }
        click_element(target.click_x, target.click_y, Some(&target.element), target.pattern.as_ref());
        return true;
    }

    let mut inputs: Vec<&UiaElementInfo> = elements
        .iter()
        .filter(|e| (!has_web || !e.is_browser_chrome) && (e.is_input || e.is_edit_or_textarea))
        .collect();
    inputs.sort_by(|a, b| b.area.cmp(&a.area));

    if let Some(target) = inputs.first() {
        unsafe { let _ = target.element.SetFocus(); }
        click_element(target.click_x, target.click_y, Some(&target.element), target.pattern.as_ref());
        return true;
    }

    let mut focusables: Vec<&UiaElementInfo> = elements
        .iter()
        .filter(|e| e.is_focusable || (e.rect.right > e.rect.left && e.rect.bottom > e.rect.top))
        .collect();
    focusables.sort_by(|a, b| b.area.cmp(&a.area));

    if let Some(target) = focusables.first() {
        unsafe { let _ = target.element.SetFocus(); }
        click_element(target.click_x, target.click_y, Some(&target.element), target.pattern.as_ref());
        return true;
    }

    false
}

#[cfg(not(windows))]
pub fn refocus_largest_textarea_or_fallback(target: impl AsWindowTarget) -> bool {
    let elements = list_interactive_elements(target);
    let textareas: Vec<&UiaElementInfo> = elements
        .iter()
        .filter(|e| e.is_edit_or_textarea || e.is_input)
        .collect();
    if let Some(first) = textareas.first() {
        click_element(first.click_x, first.click_y, None, None);
        return true;
    }
    false
}

#[cfg(windows)]
pub fn find_best_input_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let is_chrome_target = is_browser_chrome_target(target);
    let has_web_content = elements.iter().any(|e| e.is_web_content);
    const MIN_CONFIDENCE_SCORE: f32 = 30.0;
    let mut scored: Vec<(f32, &'a UiaElementInfo)> = elements
        .iter()
        .filter_map(|elem| {
            let mut chrome_bias = 0.0f32;
            if has_web_content {
                if is_chrome_target {
                    if elem.is_browser_chrome { chrome_bias += 50.0; } else { chrome_bias -= 40.0; }
                } else if elem.is_browser_chrome {
                    chrome_bias -= 45.0;
                }
            }

            score_element(elem, target).map(|score| {
                let mut final_score = score + chrome_bias;
                if elem.is_edit_or_textarea || elem.is_input || elem.is_select {
                    final_score += 40.0;
                } else if elem.is_focusable {
                    final_score += 15.0;
                }
                if elem.is_web_content {
                    final_score += 50.0;
                }
                (final_score, elem)
            })
        })
        .collect();

    scored.retain(|(s, _)| *s >= MIN_CONFIDENCE_SCORE);
    scored.sort_by(|(score_a, elem_a), (score_b, elem_b)| {
        if (score_a - score_b).abs() < 0.5 {
            elem_b.area.cmp(&elem_a.area)
        } else {
            score_b.partial_cmp(score_a).unwrap_or(std::cmp::Ordering::Equal)
        }
    });

    scored.first().map(|(_, elem)| *elem)
}

#[cfg(not(windows))]
pub fn find_best_input_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let target_words = clean_words(target);
    elements
        .iter()
        .filter(|e| e.is_edit_or_textarea || e.is_input)
        .filter(|e| !e.name.is_empty())
        .max_by_key(|e| {
            let name_lower = e.name.to_lowercase();
            let mut score = 0usize;
            if name_lower == target.to_lowercase() {
                score += 100;
            } else if name_lower.contains(&target.to_lowercase()) {
                score += 50;
            }
            for w in &target_words {
                if name_lower.contains(w) {
                    score += 10;
                }
            }
            score
        })
        .filter(|e| e.name.to_lowercase().contains(&target.to_lowercase()) || target_words.iter().any(|w| e.name.to_lowercase().contains(w)))
}

#[cfg(windows)]
pub fn open_browser_new_tab(hwnd: HWND, url: &str) {
    let formatted_url = format_url_for_navigation(url);
    force_foreground_window(hwnd);
    restore_if_iconic(hwnd);
    std::thread::sleep(Duration::from_millis(100));

    const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
    const VK_T: VIRTUAL_KEY = VIRTUAL_KEY(0x54);
    const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(0x0D);

    send_hotkey(&[VK_CONTROL], VK_T);
    std::thread::sleep(Duration::from_millis(150));

    set_clipboard_text(&formatted_url);
    std::thread::sleep(Duration::from_millis(50));
    send_paste();
    std::thread::sleep(Duration::from_millis(120));
    send_hotkey(&[], VK_RETURN);
    std::thread::sleep(Duration::from_millis(80));
}

#[cfg(not(windows))]
pub fn open_browser_new_tab(_hwnd: impl AsWindowTarget, url: &str) {
    let formatted_url = format_url_for_navigation(url);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&formatted_url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&formatted_url).spawn();
}

#[cfg(windows)]
pub fn replace_active_field_text(new_text: &str) -> String {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _uia: Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
        let user_windows = list_user_windows();
        let target_hwnd = get_active_or_best_window(&user_windows);

        if let Some(hwnd) = target_hwnd {
            force_foreground_window(hwnd);
            restore_if_iconic(hwnd);
            std::thread::sleep(Duration::from_millis(80));

            ensure_window_textarea_focus(hwnd);
            std::thread::sleep(Duration::from_millis(50));

            const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
            const VK_A: VIRTUAL_KEY = VIRTUAL_KEY(0x41);
            send_hotkey(&[VK_CONTROL], VK_A);
            std::thread::sleep(Duration::from_millis(40));

            set_clipboard_text(new_text);
            std::thread::sleep(Duration::from_millis(40));
            send_paste();

            return "Texte mis à jour dans le champ actif.".to_string();
        }
    }

    write_to_browser_or_txt(new_text)
}

#[cfg(not(windows))]
pub fn replace_active_field_text(text: &str) -> String {
    set_clipboard_text(text);
    send_paste();
    "Texte mis à jour dans le champ actif.".to_string()
}

#[cfg(windows)]
pub fn clear_window_text(hwnd: HWND) {
    force_foreground_window(hwnd);
    restore_if_iconic(hwnd);
    std::thread::sleep(Duration::from_millis(60));
    ensure_window_textarea_focus(hwnd);
    std::thread::sleep(Duration::from_millis(40));
    const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
    const VK_A: VIRTUAL_KEY = VIRTUAL_KEY(0x41);
    const VK_BACK: VIRTUAL_KEY = VIRTUAL_KEY(0x08);
    send_hotkey(&[VK_CONTROL], VK_A);
    std::thread::sleep(Duration::from_millis(40));
    send_hotkey(&[], VK_BACK);
}

#[cfg(not(windows))]
pub fn clear_window_text(target: impl AsWindowTarget) {
    force_foreground_window(target);
    std::thread::sleep(Duration::from_millis(30));
    const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
    const VK_A: VIRTUAL_KEY = VIRTUAL_KEY(0x41);
    const VK_BACK: VIRTUAL_KEY = VIRTUAL_KEY(0x08);
    send_hotkey(&[VK_CONTROL], VK_A);
    std::thread::sleep(Duration::from_millis(30));
    send_hotkey(&[], VK_BACK);
}

#[cfg(windows)]
pub fn navigate_browser_address_bar(hwnd: HWND, url: &str) {
    let formatted_url = format_url_for_navigation(url);
    focus_browser_address_bar(hwnd);

    const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(0x0D);

    set_clipboard_text(&formatted_url);
    std::thread::sleep(Duration::from_millis(60));
    send_paste();
    std::thread::sleep(Duration::from_millis(180));

    send_hotkey(&[], VK_RETURN);
    std::thread::sleep(Duration::from_millis(100));
    println!("[Actions] Navigation vers {} effectuée avec succès via barre d'adresse", formatted_url);
}

#[cfg(not(windows))]
pub fn navigate_browser_address_bar(target: impl AsWindowTarget, url: &str) {
    let formatted_url = format_url_for_navigation(url);
    focus_browser_address_bar(target);
    std::thread::sleep(Duration::from_millis(50));
    set_clipboard_text(&formatted_url);
    std::thread::sleep(Duration::from_millis(50));
    send_paste();
    std::thread::sleep(Duration::from_millis(100));
    const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(0x0D);
    send_hotkey(&[], VK_RETURN);
    println!("[Actions] Navigation vers {} effectuée avec succès via barre d'adresse", formatted_url);
}

#[cfg(windows)]
pub fn send_char_unicode(c: char) {
    let mut utf16_buf = [0u16; 2];
    let encoded = c.encode_utf16(&mut utf16_buf);
    for &mut u in encoded {
        let down = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: u,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: crate::automation::LIBERTIDE_EXTRA_INFO,
                },
            },
        };
        let up = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: u,
                    dwFlags: KEYBD_EVENT_FLAGS(KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
                    time: 0,
                    dwExtraInfo: crate::automation::LIBERTIDE_EXTRA_INFO,
                },
            },
        };
        unsafe {
            SendInput(&[down, up], std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(not(windows))]
pub fn send_char_unicode(c: char) {
    #[cfg(target_os = "macos")]
    {
        let mut utf16_buf = [0u16; 2];
        let encoded = c.encode_utf16(&mut utf16_buf);
        unsafe {
            let down = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, true);
            if !down.is_null() {
                CGEventKeyboardSetUnicodeString(down, encoded.len(), encoded.as_ptr());
                CGEventPost(0, down);
                CFRelease(down);
            }
            std::thread::sleep(Duration::from_millis(5));
            let up = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, false);
            if !up.is_null() {
                CGEventKeyboardSetUnicodeString(up, encoded.len(), encoded.as_ptr());
                CGEventPost(0, up);
                CFRelease(up);
            }
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let vk_code = match c {
            ' ' => Some(VIRTUAL_KEY(0x20)),
            '\n' | '\r' => Some(VIRTUAL_KEY(0x0D)),
            '\t' => Some(VIRTUAL_KEY(0x09)),
            _ => None,
        };
        if let Some(vk) = vk_code {
            send_hotkey(&[], vk);
        } else {
            let mut buf = [0u8; 4];
            let s = c.encode_utf8(&mut buf);
            let _ = std::process::Command::new("xdotool").args(["type", "--delay", "5", s]).status();
        }
    }
}

#[cfg(windows)]
pub fn send_terminal_input(hwnd: HWND, text: &str, auto_enter: bool) {
    const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(0x0D);
    const VK_SHIFT: VIRTUAL_KEY = VIRTUAL_KEY(0x10);
    const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
    const VK_INSERT: VIRTUAL_KEY = VIRTUAL_KEY(0x2D);
    const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

    let trimmed = text.trim_end_matches(['\r', '\n']);
    let has_trailing_newline = text.ends_with('\n') || text.ends_with('\r');
    let should_press_enter = auto_enter || has_trailing_newline;

    if trimmed.chars().count() <= 1200 {
        for c in trimmed.chars() {
            if c == '\n' || c == '\r' {
                send_hotkey(&[], VK_RETURN);
                std::thread::sleep(Duration::from_millis(20));
            } else {
                send_char_unicode(c);
                std::thread::sleep(Duration::from_millis(3));
            }
        }
    } else {
        set_clipboard_text(trimmed);
        std::thread::sleep(Duration::from_millis(40));

        if is_windows_terminal(hwnd) {
            send_hotkey(&[VK_CONTROL, VK_SHIFT], VK_V);
        } else if is_putty_window(hwnd) {
            send_hotkey(&[VK_SHIFT], VK_INSERT);
        } else {
            send_hotkey(&[VK_SHIFT], VK_INSERT);
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    if should_press_enter {
        std::thread::sleep(Duration::from_millis(40));
        send_hotkey(&[], VK_RETURN);
    }
}

#[cfg(not(windows))]
pub fn send_terminal_input(_hwnd: impl AsWindowTarget, text: &str, auto_enter: bool) {
    const VK_RETURN: VIRTUAL_KEY = VIRTUAL_KEY(0x0D);
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let has_trailing_newline = text.ends_with('\n') || text.ends_with('\r');
    let should_press_enter = auto_enter || has_trailing_newline;

    if trimmed.chars().count() <= 1200 {
        for c in trimmed.chars() {
            if c == '\n' || c == '\r' {
                send_hotkey(&[], VK_RETURN);
                std::thread::sleep(Duration::from_millis(20));
            } else {
                send_char_unicode(c);
                std::thread::sleep(Duration::from_millis(3));
            }
        }
    } else {
        set_clipboard_text(trimmed);
        std::thread::sleep(Duration::from_millis(40));
        send_paste();
        std::thread::sleep(Duration::from_millis(50));
    }

    if should_press_enter {
        std::thread::sleep(Duration::from_millis(40));
        send_hotkey(&[], VK_RETURN);
    }
}

// --- Gestionnaire d'Atténuation Audio Dynamique (Audio Ducking & Fading) ---

pub const AUDIO_DUCK_DEBOUNCE: Duration = Duration::from_millis(2800);

static DUCK_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static IS_DUCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Demande l'atténuation du volume des autres applications (annule tout rétablissement différé en cours)
pub fn request_audio_duck() {
    DUCK_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if !IS_DUCKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::spawn(|| {
            duck_other_audio_sessions();
        });
    }
}

/// Programme le rétablissement progressif du volume après un délai de debounce (évite les coupures entre phrases)
pub fn release_audio_duck_debounced(debounce: Duration) {
    let epoch = DUCK_EPOCH.load(std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(debounce);
        if DUCK_EPOCH.load(std::sync::atomic::Ordering::SeqCst) == epoch {
            if IS_DUCKED.swap(false, std::sync::atomic::Ordering::SeqCst) {
                unduck_other_audio_sessions();
            }
        }
    });
}

/// Rétablit immédiatement et sans délai le volume d'origine des autres applications
pub fn release_audio_duck_immediate() {
    DUCK_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    IS_DUCKED.store(false, std::sync::atomic::Ordering::SeqCst);
    unduck_other_audio_sessions_immediate();
}

#[cfg(windows)]
#[derive(Clone, Debug)]
struct DuckedSessionEntry {
    process_id: u32,
    original_volume: f32,
}

#[cfg(windows)]
static DUCKED_SESSIONS_STATE: std::sync::Mutex<Option<Vec<DuckedSessionEntry>>> = std::sync::Mutex::new(None);

/// Atténue progressivement le volume des applications multimédias tierces à ~18% (fade-out)
#[cfg(windows)]
pub fn duck_other_audio_sessions() -> usize {
    let mut state_guard = match DUCKED_SESSIONS_STATE.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };

    if state_guard.is_some() {
        return state_guard.as_ref().map(|v| v.len()).unwrap_or(0);
    }

    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(_) => return 0,
    };

    let device: IMMDevice = match unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
        Ok(d) => d,
        Err(_) => return 0,
    };

    let session_mgr: IAudioSessionManager2 = match unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) } {
        Ok(m) => m,
        Err(_) => return 0,
    };

    let session_enumerator = match unsafe { session_mgr.GetSessionEnumerator() } {
        Ok(e) => e,
        Err(_) => return 0,
    };

    let count = unsafe { session_enumerator.GetCount().unwrap_or(0) };
    let my_pid = std::process::id();
    let mut captured_sessions = Vec::new();

    for i in 0..count {
        let Ok(session_control) = (unsafe { session_enumerator.GetSession(i) }) else {
            continue;
        };

        let session_pid = session_control
            .cast::<IAudioSessionControl2>()
            .ok()
            .and_then(|c2| unsafe { c2.GetProcessId().ok() })
            .unwrap_or(0);

        if session_pid == my_pid || session_pid == 0 {
            continue;
        }

        if let Ok(volume) = session_control.cast::<ISimpleAudioVolume>() {
            if let Ok(orig_vol) = unsafe { volume.GetMasterVolume() } {
                if orig_vol > 0.02 {
                    captured_sessions.push((session_pid, volume, orig_vol));
                }
            }
        }
    }

    let duck_target_ratio = 0.18f32;
    const FADE_STEPS: usize = 5;
    let step_dur = Duration::from_millis(15);

    for step in 1..=FADE_STEPS {
        let t = step as f32 / FADE_STEPS as f32;
        for (_, volume, orig_vol) in &captured_sessions {
            let target_vol = *orig_vol * (1.0 - t * (1.0 - duck_target_ratio));
            let _ = unsafe { volume.SetMasterVolume(target_vol.clamp(0.02, 1.0), std::ptr::null()) };
        }
        std::thread::sleep(step_dur);
    }

    let saved_records: Vec<DuckedSessionEntry> = captured_sessions
        .into_iter()
        .map(|(pid, _, orig_vol)| DuckedSessionEntry {
            process_id: pid,
            original_volume: orig_vol,
        })
        .collect();
    let total = saved_records.len();
    *state_guard = Some(saved_records);
    total
}

#[cfg(windows)]
fn unduck_other_audio_sessions_internal(fade: bool) -> usize {
    let mut state_guard = match DUCKED_SESSIONS_STATE.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };

    let Some(records) = state_guard.take() else {
        return 0;
    };
    if records.is_empty() {
        return 0;
    }

    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(_) => return 0,
    };

    let device: IMMDevice = match unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
        Ok(d) => d,
        Err(_) => return 0,
    };

    let session_mgr: IAudioSessionManager2 = match unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) } {
        Ok(m) => m,
        Err(_) => return 0,
    };

    let session_enumerator = match unsafe { session_mgr.GetSessionEnumerator() } {
        Ok(e) => e,
        Err(_) => return 0,
    };

    let count = unsafe { session_enumerator.GetCount().unwrap_or(0) };
    let mut active_to_restore = Vec::new();

    for i in 0..count {
        let Ok(session_control) = (unsafe { session_enumerator.GetSession(i) }) else {
            continue;
        };

        let session_pid = session_control
            .cast::<IAudioSessionControl2>()
            .ok()
            .and_then(|c2| unsafe { c2.GetProcessId().ok() })
            .unwrap_or(0);

        if let Some(record) = records.iter().find(|r| r.process_id == session_pid) {
            if let Ok(volume) = session_control.cast::<ISimpleAudioVolume>() {
                let cur_vol = unsafe { volume.GetMasterVolume() }.unwrap_or(record.original_volume * 0.18);
                active_to_restore.push((volume, cur_vol, record.original_volume));
            }
        }
    }

    if fade {
        const FADE_STEPS: usize = 6;
        let step_dur = Duration::from_millis(20);

        for step in 1..=FADE_STEPS {
            let t = step as f32 / FADE_STEPS as f32;
            for (volume, cur_vol, orig_vol) in &active_to_restore {
                let target_vol = *cur_vol + (*orig_vol - *cur_vol) * t;
                let _ = unsafe { volume.SetMasterVolume(target_vol.clamp(0.0, 1.0), std::ptr::null()) };
            }
            std::thread::sleep(step_dur);
        }
    } else {
        for (volume, _cur_vol, orig_vol) in &active_to_restore {
            let _ = unsafe { volume.SetMasterVolume((*orig_vol).clamp(0.0, 1.0), std::ptr::null()) };
        }
    }

    active_to_restore.len()
}

/// Restaure en fondu doux (fade-in) le volume d'origine des applications tierces
#[cfg(windows)]
pub fn unduck_other_audio_sessions() -> usize {
    unduck_other_audio_sessions_internal(true)
}

/// Restaure immédiatement sans délai le volume d'origine des applications tierces
#[cfg(windows)]
pub fn unduck_other_audio_sessions_immediate() -> usize {
    unduck_other_audio_sessions_internal(false)
}

#[cfg(not(windows))]
static DUCKED_PULSE_INPUTS: std::sync::Mutex<Option<Vec<(u32, String)>>> = std::sync::Mutex::new(None);

#[cfg(not(windows))]
pub fn duck_other_audio_sessions() -> usize {
    #[cfg(target_os = "macos")]
    {
        1
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let mut state = DUCKED_PULSE_INPUTS.lock().unwrap_or_else(|e| e.into_inner());
        if state.is_some() {
            return state.as_ref().map(|v| v.len()).unwrap_or(0);
        }
        let _ = std::process::Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", "18%"])
            .spawn();
        *state = Some(vec![(0, "18%".to_string())]);
        1
    }
}

#[cfg(not(windows))]
pub fn unduck_other_audio_sessions() -> usize {
    #[cfg(target_os = "macos")]
    {
        1
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let mut state = DUCKED_PULSE_INPUTS.lock().unwrap_or_else(|e| e.into_inner());
        if state.take().is_some() {
            let _ = std::process::Command::new("pactl")
                .args(["set-sink-volume", "@DEFAULT_SINK@", "100%"])
                .spawn();
            return 1;
        }
        0
    }
}

#[cfg(not(windows))]
pub fn unduck_other_audio_sessions_immediate() -> usize {
    unduck_other_audio_sessions()
}

#[cfg(windows)]
pub unsafe fn mute_other_audio_sessions() -> usize {
    let ducked = duck_other_audio_sessions();
    if ducked > 0 { ducked } else { 1 }
}

#[cfg(windows)]
pub fn is_external_audio_playing() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(e) => e,
            Err(_) => return false,
        };
        let device: IMMDevice = match enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let session_mgr: IAudioSessionManager2 = match device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
            Ok(m) => m,
            Err(_) => return false,
        };
        let session_enumerator = match session_mgr.GetSessionEnumerator() {
            Ok(e) => e,
            Err(_) => return false,
        };
        let count = session_enumerator.GetCount().unwrap_or(0);
        let my_pid = std::process::id();

        for i in 0..count {
            let Ok(session_control) = session_enumerator.GetSession(i) else {
                continue;
            };
            let session_pid = session_control
                .cast::<IAudioSessionControl2>()
                .ok()
                .and_then(|c2| c2.GetProcessId().ok())
                .unwrap_or(0);

            if session_pid != my_pid {
                // AudioSessionState: Inactive = 0, Active = 1, Expired = 2
                if let Ok(state) = session_control.GetState() {
                    if state.0 == 1 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_external_audio_playing() -> bool {
    #[cfg(target_os = "macos")]
    {
        // Vérification via CoreAudio / pmset si un flux multimédia empêche la mise en veille
        if let Ok(output) = std::process::Command::new("pmset").args(["-g", "assertions"]).output() {
            let s = String::from_utf8_lossy(&output.stdout);
            if s.contains("PreventUserIdleDisplaySleep") || s.contains("coreaudiod") {
                return true;
            }
        }
        false
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // Vérification de flux PulseAudio / PipeWire en lecture
        if let Ok(output) = std::process::Command::new("pactl").args(["list", "sink-inputs"]).output() {
            let s = String::from_utf8_lossy(&output.stdout);
            if s.contains("state: RUNNING") || s.contains("Corked: no") {
                return true;
            }
        }
        // Vérification MPRIS (navigateurs, VLC, Spotify)
        if let Ok(output) = std::process::Command::new("playerctl").args(["status"]).output() {
            let s = String::from_utf8_lossy(&output.stdout).to_lowercase();
            if s.contains("playing") {
                return true;
            }
        }
        false
    }
}

#[cfg(not(windows))]
pub unsafe fn mute_other_audio_sessions() -> usize {
    duck_other_audio_sessions()
}

#[cfg(not(windows))]
pub unsafe fn unmute_other_audio_sessions() -> usize {
    unduck_other_audio_sessions()
}
// --- Fonctions et helpers internes de calcul UIA ---

#[cfg(windows)]
pub fn find_largest_textarea(hwnd: HWND) -> Option<UiaElementInfo> {
    let elements = list_interactive_elements(hwnd);
    if elements.is_empty() {
        return None;
    }

    let has_web = elements.iter().any(|e| e.is_web_content && (e.is_explicit_textarea || e.is_edit_or_textarea || e.is_input));
    let mut textareas: Vec<UiaElementInfo> = elements
        .into_iter()
        .filter(|e| {
            if has_web && e.is_browser_chrome {
                return false;
            }
            e.is_explicit_textarea || e.is_edit_or_textarea || e.is_input
        })
        .collect();

    textareas.sort_by(|a, b| {
        if a.is_web_content != b.is_web_content {
            return b.is_web_content.cmp(&a.is_web_content);
        }
        if a.is_explicit_textarea != b.is_explicit_textarea {
            return b.is_explicit_textarea.cmp(&a.is_explicit_textarea);
        }
        b.area.cmp(&a.area)
    });

    textareas.into_iter().next()
}

#[cfg(not(windows))]
pub fn find_largest_textarea(target: impl AsWindowTarget) -> Option<UiaElementInfo> {
    let elements = list_interactive_elements(target);
    elements
        .into_iter()
        .filter(|e| e.is_edit_or_textarea || e.is_input)
        .max_by_key(|e| e.area)
}

#[cfg(windows)]
pub fn find_largest_textarea_on_screen(
    user_windows: &[(HWND, String)],
    preferred_hwnd: Option<HWND>,
) -> Option<(HWND, UiaElementInfo)> {
    let mut ordered: Vec<HWND> = Vec::new();
    if let Some(pref) = preferred_hwnd {
        ordered.push(pref);
    }
    for &(h, _) in user_windows {
        if !ordered.contains(&h) {
            ordered.push(h);
        }
    }

    for hwnd in ordered.into_iter().take(3) {
        if let Some(target) = find_largest_textarea(hwnd) {
            return Some((hwnd, target));
        }
    }

    None
}

#[cfg(not(windows))]
pub fn find_largest_textarea_on_screen<T: AsWindowTarget + Clone>(
    user_windows: &[(T, String)],
    preferred_target: Option<T>,
) -> Option<(T, UiaElementInfo)> {
    let mut ordered: Vec<T> = Vec::new();
    if let Some(pref) = preferred_target {
        ordered.push(pref);
    }
    for (target, _) in user_windows {
        ordered.push(target.clone());
    }

    for target in ordered.into_iter().take(3) {
        if let Some(elem) = find_largest_textarea(target.clone()) {
            return Some((target, elem));
        }
    }
    None
}

#[cfg(windows)]
pub fn ensure_window_textarea_focus(hwnd: HWND) {
    if !has_focused_textarea(hwnd) {
        refocus_largest_textarea_or_fallback(hwnd);
    }
}

#[cfg(not(windows))]
pub fn ensure_window_textarea_focus(target: impl AsWindowTarget + Copy) {
    if !has_focused_textarea(target) {
        refocus_largest_textarea_or_fallback(target);
    }
}

#[cfg(windows)]
pub fn find_best_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let target_words = clean_words(target);
    let is_target_short = target_words.len() <= 5 && target.len() <= 40;
    let is_chrome_target = is_browser_chrome_target(target);
    let is_win_ctrl = crate::automation::is_window_control_target(target);
    let has_web_content = elements.iter().any(|e| e.is_web_content);
    const MIN_CONFIDENCE_SCORE: f32 = 35.0;

    let mut scored: Vec<(f32, &'a UiaElementInfo)> = elements
        .iter()
        .filter_map(|elem| {
            let mut chrome_bias = 0.0f32;
            if has_web_content {
                if is_win_ctrl {
                    if elem.is_browser_chrome { chrome_bias += 50.0; }
                } else if is_chrome_target {
                    if elem.is_browser_chrome { chrome_bias += 50.0; } else { chrome_bias -= 40.0; }
                } else if elem.is_browser_chrome {
                    chrome_bias -= 45.0;
                }
            }

            let word_count = elem.name.split_whitespace().count();
            if !elem.is_media && is_target_short && (word_count > 12 || elem.name.len() > 90) {
                return None;
            }

            score_element(elem, target).map(|score| {
                let mut final_score = score + chrome_bias;
                if elem.is_tab { final_score += 80.0; }
                else if elem.is_media { final_score += 75.0; }
                else if elem.is_option { final_score += 65.0; }
                else if elem.is_link { final_score += 40.0; }
                else if elem.is_tabindex { final_score += 35.0; }
                else if elem.has_action_pattern { final_score += 20.0; }
                if elem.is_web_content { final_score += 35.0; }
                if !elem.is_offscreen { final_score += 20.0; }
                (final_score, elem)
            })
        })
        .collect();

    scored.retain(|(s, _)| *s >= MIN_CONFIDENCE_SCORE);
    scored.sort_by(|(score_a, elem_a), (score_b, elem_b)| {
        if (score_a - score_b).abs() < 0.5 {
            elem_a.area.cmp(&elem_b.area)
        } else {
            score_b.partial_cmp(score_a).unwrap_or(std::cmp::Ordering::Equal)
        }
    });

    scored.first().map(|(_, elem)| *elem)
}

#[cfg(not(windows))]
pub fn extract_inner_text(_element: &impl AsWindowTarget, _max_chars: usize) -> Option<String> {
    crate::automation::get_active_field_content()
}

#[cfg(not(windows))]
pub fn extract_web_document_text(_element: &impl AsWindowTarget, _max_chars: usize) -> Option<String> {
    crate::automation::get_active_field_content()
}

#[cfg(not(windows))]
pub fn extract_scrollable_viewports_content(_target: impl AsWindowTarget) -> String {
    String::new()
}

#[cfg(not(windows))]
pub fn find_best_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let target_clean = target.trim().to_lowercase();
    let target_words = clean_words(target);
    elements
        .iter()
        .max_by_key(|e| {
            let name_lower = e.name.to_lowercase();
            let mut score = 0usize;
            let role_bonus = if e.is_button || e.is_link { 30 } else { 0 };
            score += role_bonus;
            if name_lower == target_clean {
                score += 200;
            } else if name_lower.contains(&target_clean) {
                score += 80;
            }
            for w in &target_words {
                if name_lower.contains(w) {
                    score += 20;
                }
                let dist = crate::pattern::damerau_levenshtein_distance(w, &name_lower);
                if dist <= 2 && w.len() >= 4 {
                    score += 10;
                }
            }
            score
        })
        .filter(|e| e.name.to_lowercase().contains(&target_clean) || target_words.iter().any(|w| e.name.to_lowercase().contains(w)))
}

#[cfg(windows)]
pub fn find_best_button_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let is_chrome_target = is_browser_chrome_target(target);
    let is_win_ctrl = crate::automation::is_window_control_target(target);
    let has_web_content = elements.iter().any(|e| e.is_web_content);
    const MIN_CONFIDENCE_SCORE: f32 = 40.0;
    let mut scored: Vec<(f32, &'a UiaElementInfo)> = elements
        .iter()
        .filter_map(|elem| {
            let word_count = elem.name.split_whitespace().count();
            if !elem.is_media && (word_count > 15 || elem.name.len() > 120) {
                return None;
            }
            let mut chrome_bias = 0.0f32;
            if has_web_content {
                if is_win_ctrl {
                    if elem.is_browser_chrome { chrome_bias += 50.0; }
                } else if is_chrome_target {
                    if elem.is_browser_chrome { chrome_bias += 50.0; } else { chrome_bias -= 40.0; }
                } else if elem.is_browser_chrome {
                    chrome_bias -= 45.0;
                }
            }

            score_element(elem, target).map(|score| {
                let mut final_score = score + chrome_bias;
                if elem.is_button || elem.is_tabindex || elem.is_media {
                    final_score += 100.0;
                } else if elem.has_action_pattern {
                    final_score += 40.0;
                } else {
                    final_score -= 60.0;
                }
                if elem.is_web_content { final_score += 40.0; }
                if elem.area > 150_000 && !elem.is_media { final_score -= 100.0; }
                (final_score, elem)
            })
        })
        .collect();

    scored.retain(|(s, _)| *s >= MIN_CONFIDENCE_SCORE);
    scored.sort_by(|(score_a, elem_a), (score_b, elem_b)| {
        if (score_a - score_b).abs() < 0.5 {
            elem_a.area.cmp(&elem_b.area)
        } else {
            score_b.partial_cmp(score_a).unwrap_or(std::cmp::Ordering::Equal)
        }
    });

    scored.first().map(|(_, elem)| *elem)
}

#[cfg(not(windows))]
pub fn find_best_button_element<'a>(elements: &'a [UiaElementInfo], target: &str) -> Option<&'a UiaElementInfo> {
    let target_clean = target.trim().to_lowercase();
    let target_words = clean_words(target);
    elements
        .iter()
        .filter(|e| e.is_button || !e.name.is_empty())
        .max_by_key(|e| {
            let name_lower = e.name.to_lowercase();
            let mut score = if e.is_button { 20 } else { 0 };
            if name_lower == target_clean {
                score += 100;
            } else if name_lower.contains(&target_clean) {
                score += 50;
            }
            for w in &target_words {
                if name_lower.contains(w) {
                    score += 10;
                }
            }
            score
        })
        .filter(|e| e.is_button || e.name.to_lowercase().contains(&target_clean) || target_words.iter().any(|w| e.name.to_lowercase().contains(w)))
}

#[cfg(windows)]
fn parse_aria_property_value(aria_properties: &str, target_key: &str) -> Option<String> {
    let target_clean = target_key.strip_prefix("aria-").unwrap_or(target_key).to_ascii_lowercase();
    for part in aria_properties.split(';') {
        let part = part.trim();
        if let Some((key, val)) = part.split_once('=') {
            let k = key.trim().to_ascii_lowercase();
            let k_clean = k.strip_prefix("aria-").unwrap_or(&k);
            if k_clean == target_clean {
                let v = val.trim().trim_matches('\'').trim_matches('"').trim();
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn extract_aria_details(aria_properties: &str) -> (Option<String>, Option<String>, Vec<String>) {
    let label = parse_aria_property_value(aria_properties, "label")
        .or_else(|| parse_aria_property_value(aria_properties, "labelledby"));
    let desc = parse_aria_property_value(aria_properties, "description")
        .or_else(|| parse_aria_property_value(aria_properties, "describedby"))
        .or_else(|| parse_aria_property_value(aria_properties, "details"));

    let mut indications = Vec::new();
    if let Some(roledesc) = parse_aria_property_value(aria_properties, "roledescription") {
        indications.push(format!("rôle: {roledesc}"));
    }
    if let Some(ph) = parse_aria_property_value(aria_properties, "placeholder") {
        indications.push(format!("placeholder: \"{ph}\""));
    }
    if let Some(exp) = parse_aria_property_value(aria_properties, "expanded") {
        if exp == "true" { indications.push("déroulé".to_string()); }
        else if exp == "false" { indications.push("replié".to_string()); }
    }
    if let Some(chk) = parse_aria_property_value(aria_properties, "checked") {
        if chk == "true" { indications.push("coché".to_string()); }
        else if chk == "false" { indications.push("décoché".to_string()); }
    }
    if let Some(sel) = parse_aria_property_value(aria_properties, "selected") {
        if sel == "true" { indications.push("sélectionné".to_string()); }
    }
    if let Some(dis) = parse_aria_property_value(aria_properties, "disabled") {
        if dis == "true" { indications.push("désactivé".to_string()); }
    }
    if let Some(req) = parse_aria_property_value(aria_properties, "required") {
        if req == "true" { indications.push("requis".to_string()); }
    }
    if let Some(inv) = parse_aria_property_value(aria_properties, "invalid") {
        if inv == "true" { indications.push("invalide".to_string()); }
    }
    if let Some(ks) = parse_aria_property_value(aria_properties, "keyshortcuts") {
        indications.push(format!("raccourci: {ks}"));
    }

    (label, desc, indications)
}

#[cfg(windows)]
fn parse_data_attributes_and_json(
    aria_properties: &str,
    item_status: &str,
    help_text: &str,
) -> (Vec<(String, String)>, Option<serde_json::Value>) {
    let mut data_attrs = Vec::new();
    let mut json_val: Option<serde_json::Value> = None;

    for candidate in [item_status, help_text, aria_properties] {
        let trimmed = candidate.trim();
        if (trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']'))
        {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
                json_val = Some(v);
                break;
            }
        }
    }

    if let Some(serde_json::Value::Object(ref map)) = json_val {
        for (k, v) in map {
            let str_val = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => v.to_string(),
            };
            data_attrs.push((k.to_lowercase(), str_val));
        }
    }

    for source in [aria_properties, item_status] {
        for part in source.split(';') {
            let part = part.trim();
            if let Some((key, val)) = part.split_once('=') {
                let k = key.trim().to_ascii_lowercase();
                let v = val.trim().trim_matches('\'').trim_matches('"').trim();
                if !v.is_empty() {
                    let is_target_attr = k.starts_with("data-")
                        || k.starts_with("data_")
                        || k == "testid"
                        || k == "test-id"
                        || k == "target"
                        || k == "action"
                        || k == "tag"
                        || k == "describedby";
                    if is_target_attr && !data_attrs.iter().any(|(dk, _)| dk == &k) {
                        data_attrs.push((k, v.to_string()));
                    }
                }
            }
        }
    }

    (data_attrs, json_val)
}

#[cfg(windows)]
pub fn extract_inner_text(uia: &IUIAutomation, element: &IUIAutomationElement, max_chars: usize) -> Option<String> {
    unsafe {
        if let Ok(pattern_unk) = element.GetCurrentPattern(UIA_TextPatternId) {
            if let Ok(text_pattern) = pattern_unk.cast::<IUIAutomationTextPattern>() {
                if let Ok(range) = text_pattern.DocumentRange() {
                    if let Ok(bstr) = range.GetText(max_chars as i32) {
                        let s = bstr.to_string();
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            return Some(trimmed.chars().take(max_chars).collect());
                        }
                    }
                }
            }
        }

        if let Ok(name_bstr) = element.CurrentName() {
            let s = name_bstr.to_string();
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.chars().take(max_chars).collect());
            }
        }

        if let Ok(pattern_unk) = element.GetCurrentPattern(UIA_ValuePatternId) {
            if let Ok(val_pattern) = pattern_unk.cast::<IUIAutomationValuePattern>() {
                if let Ok(bstr) = val_pattern.CurrentValue() {
                    let s = bstr.to_string();
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.chars().take(max_chars).collect());
                    }
                }
            }
        }

        if let Ok(cond) = uia.ControlViewCondition() {
            if let Ok(children) = element.FindAll(windows::Win32::UI::Accessibility::TreeScope_Children, &cond) {
                let child_count = children.Length().unwrap_or(0).min(8);
                let mut collected = String::new();
                for ci in 0..child_count {
                    if let Ok(child) = children.GetElement(ci) {
                        if let Ok(cname) = child.CurrentName() {
                            let cstr = cname.to_string();
                            let ctrim = cstr.trim();
                            if !ctrim.is_empty() && !collected.contains(ctrim) {
                                if !collected.is_empty() { collected.push(' '); }
                                collected.push_str(ctrim);
                                if collected.chars().count() >= max_chars { break; }
                            }
                        }
                    }
                }
                if !collected.is_empty() {
                    return Some(collected.chars().take(max_chars).collect());
                }
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn extract_web_document_text(element: &IUIAutomationElement, max_chars: usize) -> Option<String> {
    unsafe {
        if let Ok(pattern_unk) = element.GetCurrentPattern(UIA_TextPatternId) {
            if let Ok(text_pattern) = pattern_unk.cast::<IUIAutomationTextPattern>() {
                if let Ok(range) = text_pattern.DocumentRange() {
                    if let Ok(bstr) = range.GetText(max_chars as i32) {
                        let s = bstr.to_string();
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            return Some(trimmed.to_string());
                        }
                    }
                }
            }
        }
        if let Ok(pattern_unk) = element.GetCurrentPattern(UIA_ValuePatternId) {
            if let Ok(val_pattern) = pattern_unk.cast::<IUIAutomationValuePattern>() {
                if let Ok(bstr) = val_pattern.CurrentValue() {
                    let s = bstr.to_string();
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn extract_scrollable_viewports_content(uia: &IUIAutomation, hwnd: HWND) -> String {
    let mut output = String::new();
    unsafe {
        let Ok(window_element) = uia.ElementFromHandle(hwnd) else { return output; };
        let Ok(cond) = uia.ControlViewCondition() else { return output; };
        let Ok(elements) = window_element.FindAll(TreeScope_Descendants, &cond) else { return output; };

        let count = elements.Length().unwrap_or(0).clamp(0, 100);
        for i in 0..count {
            if let Ok(item) = elements.GetElement(i) {
                if let Ok(p_unk) = item.GetCurrentPattern(UIA_ScrollPatternId) {
                    if let Ok(scroll_pattern) = p_unk.cast::<IUIAutomationScrollPattern>() {
                        let is_v_scrollable = scroll_pattern.CurrentVerticallyScrollable().map(|b| b.as_bool()).unwrap_or(false);
                        if is_v_scrollable {
                            let v_percent = scroll_pattern.CurrentVerticalScrollPercent().unwrap_or(0.0);
                            let is_at_max = v_percent >= 99.0 || v_percent == 100.0;
                            let name = item.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                            let loc_type = item.CurrentLocalizedControlType().map(|b| b.to_string()).unwrap_or_default();
                            let label = if !name.trim().is_empty() { name.trim().to_string() } else { loc_type };

                            if let Some(content) = extract_inner_text(uia, &item, 1800) {
                                let clean_md = if content.contains('<') && content.contains('>') {
                                    crate::html_util::sanitize_html_to_markdown(&content)
                                } else {
                                    content
                                };
                                let status = if is_at_max { "Scrollbar au MAXIMUM (100% - fin de liste/chat)" } else { "Viewport défilable actif" };
                                output.push_str(&format!("\n> ### Viewport : {} [{}]\n> Défilement : {:.0}%\n```\n{}\n```\n", label, status, v_percent, clean_md.trim()));
                            }
                        }
                    }
                }
            }
        }
    }
    output
}

/// Trouve le plus grand contenu principal scrollable dans la fenêtre (même non focalisé)
/// et le fait défiler vers le bas ou le haut de manière universelle.
#[cfg(windows)]
pub fn scroll_largest_content_in_window(hwnd: HWND, scroll_down: bool) -> bool {
    if hwnd.0.is_null() || is_window_hung(hwnd) {
        return false;
    }

    let mut r_win = RECT::default();
    let has_win_rect = unsafe { GetWindowRect(hwnd, &mut r_win).is_ok() };
    if !has_win_rect {
        return false;
    }

    let mut best_area: i64 = 0;
    let mut best_rect: Option<RECT> = None;
    let mut best_pattern: Option<IUIAutomationScrollPattern> = None;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
            if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
                let _ = uia2.SetTransactionTimeout(200);
                let _ = uia2.SetConnectionTimeout(200);
            }

            if let Ok(window_elem) = uia.ElementFromHandle(hwnd) {
                // 1. Tester la fenêtre racine elle-même
                if let Ok(p_unk) = window_elem.GetCurrentPattern(UIA_ScrollPatternId) {
                    if let Ok(sp) = p_unk.cast::<IUIAutomationScrollPattern>() {
                        let is_v = sp.CurrentVerticallyScrollable().map(|b| b.as_bool()).unwrap_or(false);
                        let v_sz = sp.CurrentVerticalViewSize().unwrap_or(100.0);
                        if is_v || v_sz < 100.0 {
                            if let Ok(r) = window_elem.CurrentBoundingRectangle() {
                                let w = (r.right - r.left).max(0) as i64;
                                let h = (r.bottom - r.top).max(0) as i64;
                                best_area = w * h;
                                best_rect = Some(r);
                                best_pattern = Some(sp);
                            }
                        }
                    }
                }

                // 2. Parcourir les descendants pour identifier le conteneur scrollable le plus vaste
                if let Ok(cond) = uia.ControlViewCondition() {
                    if let Ok(elements) = window_elem.FindAll(TreeScope_Descendants, &cond) {
                        let count = elements.Length().unwrap_or(0).clamp(0, 180);
                        for i in 0..count {
                            if let Ok(item) = elements.GetElement(i) {
                                let ctype = item.CurrentControlType().unwrap_or_default();
                                if ctype == UIA_ScrollBarControlTypeId {
                                    continue;
                                }

                                let mut is_scrollable = false;
                                let mut sp_opt = None;

                                if let Ok(p_unk) = item.GetCurrentPattern(UIA_ScrollPatternId) {
                                    if let Ok(sp) = p_unk.cast::<IUIAutomationScrollPattern>() {
                                        let is_v = sp.CurrentVerticallyScrollable().map(|b| b.as_bool()).unwrap_or(false);
                                        let v_sz = sp.CurrentVerticalViewSize().unwrap_or(100.0);
                                        if is_v || v_sz < 100.0 {
                                            is_scrollable = true;
                                            sp_opt = Some(sp);
                                        }
                                    }
                                }

                                let is_doc_type = ctype == UIA_DocumentControlTypeId
                                    || ctype == UIA_ListControlTypeId
                                    || ctype == UIA_DataGridControlTypeId;

                                if is_scrollable || is_doc_type {
                                    if let Ok(r) = item.CurrentBoundingRectangle() {
                                        let w = (r.right - r.left).max(0) as i64;
                                        let h = (r.bottom - r.top).max(0) as i64;
                                        let area = w * h;
                                        if area > best_area && w > 80 && h > 80 {
                                            best_area = area;
                                            best_rect = Some(r);
                                            best_pattern = sp_opt;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let (cx, cy) = if let Some(r) = best_rect {
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    } else {
        ((r_win.left + r_win.right) / 2, (r_win.top + r_win.bottom) / 2)
    };

    // 1. Défilement programmatique UIA (fonctionne même sans le focus)
    let mut uia_scrolled = false;
    if let Some(ref sp) = best_pattern {
        let v_amount = if scroll_down {
            windows::Win32::UI::Accessibility::ScrollAmount(4) // SmallIncrement
        } else {
            windows::Win32::UI::Accessibility::ScrollAmount(1) // SmallDecrement
        };
        let no_amount = windows::Win32::UI::Accessibility::ScrollAmount(2); // NoAmount
        unsafe {
            if sp.Scroll(no_amount, v_amount).is_ok() {
                uia_scrolled = true;
            }
        }
    }

    // 2. Envoi du message WM_MOUSEWHEEL directement au contrôle sous (cx, cy)
    let delta: i16 = if scroll_down { -240 } else { 240 };
    let wparam = WPARAM(((delta as u16 as u32) << 16) as usize);
    let lparam = LPARAM(((cy as u16 as u32) << 16 | (cx as u16 as u32)) as i32 as isize);
    let pt = POINT { x: cx, y: cy };
    let child_hwnd = unsafe { WindowFromPoint(pt) };
    let target_w = if !child_hwnd.is_invalid() { child_hwnd } else { hwnd };

    unsafe {
        let _ = PostMessageW(target_w, WM_MOUSEWHEEL, wparam, lparam);
    }

    // 3. Repli physique si nécessaire
    if !uia_scrolled {
        unsafe {
            mouse_event(MOUSEEVENTF_WHEEL, 0, 0, delta as i32, 0);
        }
    }

    true
}

#[cfg(not(windows))]
pub fn scroll_largest_content_in_window(_target: impl AsWindowTarget, scroll_down: bool) -> bool {
    let rect = get_active_window_rect().unwrap_or([100, 100, 1200, 800]);
    let cx = (rect[0] + rect[2]) / 2;
    let cy = (rect[1] + rect[3]) / 2;
    set_global_cursor_pos(cx, cy);

    #[cfg(target_os = "macos")]
    {
        let key_code = if scroll_down { "121" } else { "116" };
        let script = format!("tell application \"System Events\" to key code {key_code}");
        let _ = std::process::Command::new("osascript").args(["-e", &script]).status();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let btn = if scroll_down { "5" } else { "4" };
        let _ = std::process::Command::new("xdotool").args(["click", btn]).status();
    }
    true
}

#[cfg(windows)]
pub fn extract_text_from_zone(
    hwnd: HWND,
    zone_rect: [i32; 4],
    zone_targets: &[crate::automation::NumberedElementTarget],
) -> String {
    let mut collected = Vec::new();
    let mut seen = std::collections::HashSet::new();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
            if let Ok(root) = uia.ElementFromHandle(hwnd) {
                if let Ok(cond) = uia.ControlViewCondition() {
                    if let Ok(elements) = root.FindAll(TreeScope_Descendants, &cond) {
                        let count = elements.Length().unwrap_or(0).min(250);
                        for i in 0..count {
                            if let Ok(item) = elements.GetElement(i) {
                                if let Ok(r) = item.CurrentBoundingRectangle() {
                                    let intersects = r.left < zone_rect[2]
                                        && r.right > zone_rect[0]
                                        && r.top < zone_rect[3]
                                        && r.bottom > zone_rect[1];
                                    if intersects {
                                        if let Some(txt) = extract_inner_text(&uia, &item, 400) {
                                            let trimmed = txt.trim().to_string();
                                            if !trimmed.is_empty() && trimmed.len() >= 2 && seen.insert(trimmed.to_lowercase()) {
                                                collected.push(trimmed);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for t in zone_targets {
        if t.role != "lecture textuelle" && !t.name.is_empty() {
            let clean = t.name.trim().to_string();
            if seen.insert(clean.to_lowercase()) {
                collected.push(clean);
            }
        }
    }

    if collected.is_empty() {
        "Aucun texte détecté dans cette zone.".to_string()
    } else {
        collected.join("\n")
    }
}

#[cfg(not(windows))]
pub fn extract_text_from_zone(
    _target: impl AsWindowTarget,
    _zone_rect: [i32; 4],
    zone_targets: &[crate::automation::NumberedElementTarget],
) -> String {
    let items: Vec<String> = zone_targets.iter().filter(|t| t.role != "lecture textuelle" && !t.name.is_empty()).map(|t| t.name.clone()).collect();
    if items.is_empty() { "Aucun texte détecté dans cette zone.".to_string() } else { items.join("\n") }
}

#[cfg(windows)]
fn is_ecommerce_action_term(term: &str) -> bool {
    let t = term.to_lowercase();
    t.contains("commande") || t.contains("panier") || t.contains("cart") || t.contains("checkout")
        || t.contains("valider") || t.contains("payer") || t.contains("commander")
}

#[cfg(windows)]
fn ecommerce_match_bonus(prop: &str, target_text: &str) -> f32 {
    let p = prop.to_lowercase();
    let t = target_text.to_lowercase();

    if is_ecommerce_action_term(&p) {
        const CART_KEYWORDS: &[&str] = &[
            "panier", "cart", "commander", "commande", "valider", "passer la commande",
            "finaliser", "checkout", "payer", "achat", "payer maintenant", "voir le panier",
        ];
        let p_has = CART_KEYWORDS.iter().any(|k| p.contains(k));
        let t_has = CART_KEYWORDS.iter().any(|k| t.contains(k));
        if p_has && t_has {
            return if (p.contains("valide") || p.contains("commande"))
                && (t.contains("panier") || t.contains("commander") || t.contains("checkout") || t.contains("valider"))
            {
                75.0
            } else {
                45.0
            };
        }
    }
    0.0
}

#[cfg(windows)]
fn is_download_action_term(term: &str) -> bool {
    let t = term.to_lowercase();
    t.contains("telecharg") || t.contains("télécharg") || t.contains("download") || t.contains("install")
}

#[cfg(windows)]
fn download_match_bonus(prop: &str, target_text: &str) -> f32 {
    let p = prop.to_lowercase();
    let t = target_text.to_lowercase();
    if is_download_action_term(&p) {
        const DOWNLOAD_KEYWORDS: &[&str] = &[
            "telecharg", "télécharg", "download", "install", "installer", "obtenir", "get", "release",
        ];
        let p_has = DOWNLOAD_KEYWORDS.iter().any(|k| p.contains(k));
        let t_has = DOWNLOAD_KEYWORDS.iter().any(|k| t.contains(k));
        if p_has && t_has {
            return 80.0;
        }
    }
    0.0
}

#[cfg(windows)]
fn score_single_proposition(elem: &UiaElementInfo, prop: &str) -> Option<f32> {
    let prop_clean = prop.trim();
    let prop_lower = prop_clean.to_lowercase();

    if let Some(id_part) = prop_clean.strip_prefix('#') {
        let id_clean = id_part.trim();
        if !id_clean.is_empty() {
            if let Ok(target_idx) = id_clean.parse::<usize>() {
                if elem.index == target_idx {
                    return Some(520.0);
                }
            }
            if elem.automation_id.eq_ignore_ascii_case(id_clean) {
                return Some(500.0);
            }
            for (k, v) in &elem.data_attributes {
                if (k == "id" || k == "testid" || k.ends_with("id")) && v.eq_ignore_ascii_case(id_clean) {
                    return Some(480.0);
                }
            }
            if elem.name.eq_ignore_ascii_case(id_clean) {
                return Some(420.0);
            }
        }
    }

    if let Ok(target_idx) = prop_clean.parse::<usize>() {
        if elem.index == target_idx {
            return Some(520.0);
        }
    }

    if prop_clean.starts_with('@') && !prop_clean.starts_with("[@") {
        let tag = prop_clean.trim_start_matches('@');
        let num_str = tag
            .strip_prefix("btn:")
            .or_else(|| tag.strip_prefix("link:"))
            .or_else(|| tag.strip_prefix("input:"))
            .or_else(|| tag.strip_prefix("textarea:"))
            .or_else(|| tag.strip_prefix("select:"))
            .or_else(|| tag.strip_prefix("option:"))
            .or_else(|| tag.strip_prefix("item:"))
            .or_else(|| tag.strip_prefix("menu:"))
            .or_else(|| tag.strip_prefix("tree:"))
            .or_else(|| tag.strip_prefix("video:"))
            .or_else(|| tag.strip_prefix("audio:"))
            .or_else(|| tag.strip_prefix("media:"))
            .unwrap_or(tag);

        if let Ok(target_idx) = num_str.trim().parse::<usize>() {
            if elem.index == target_idx {
                return Some(500.0);
            }
        }
    }

    if prop_clean.starts_with("[@") && prop_clean.ends_with(']') {
        let inner = &prop_clean[2..prop_clean.len() - 1];

        let tag_part = inner.split_whitespace().next().unwrap_or("");
        if let Some((_, idx_str)) = tag_part.split_once(':') {
            if let Ok(idx) = idx_str.parse::<usize>() {
                if elem.index == idx {
                    return Some(520.0);
                }
            }
        }

        if let Some(id_val) = crate::html_util::extract_attribute(inner, "id") {
            if !id_val.is_empty() && elem.automation_id.eq_ignore_ascii_case(id_val) {
                return Some(500.0);
            }
        }
        if let Some(testid_val) = crate::html_util::extract_attribute(inner, "data-testid") {
            if !testid_val.is_empty() && (elem.automation_id.eq_ignore_ascii_case(testid_val)
                || elem.data_attributes.iter().any(|(_, v)| v.eq_ignore_ascii_case(testid_val)))
            {
                return Some(490.0);
            }
        }
        if let Some(name_val) = crate::html_util::extract_attribute(inner, "name") {
            if !name_val.is_empty() && (elem.automation_id.eq_ignore_ascii_case(name_val) || elem.name.eq_ignore_ascii_case(name_val)) {
                return Some(460.0);
            }
        }
        if let Some(text_val) = crate::html_util::extract_attribute(inner, "text") {
            if !text_val.is_empty() && (elem.name.eq_ignore_ascii_case(text_val) || elem.aria_label.eq_ignore_ascii_case(text_val)) {
                return Some(450.0);
            }
        }
    }

    let name_trim = elem.name.trim();
    let name_lower = name_trim.to_lowercase();
    let aria_label_trim = elem.aria_label.trim();
    let aria_label_lower = aria_label_trim.to_lowercase();

    if (!name_lower.is_empty() && name_lower == prop_lower)
        || (!aria_label_lower.is_empty() && aria_label_lower == prop_lower)
    {
        return Some(600.0);
    }

    if name_lower.starts_with(&prop_lower) || aria_label_lower.starts_with(&prop_lower) {
        let leftover_words = name_words_count(&name_lower).saturating_sub(name_words_count(&prop_lower));
        let penalty = (leftover_words as f32) * 15.0;
        return Some((500.0 - penalty).max(300.0));
    }

    if elem.is_media {
        let is_media_query = prop_lower.contains("video")
            || prop_lower.contains("vidéo")
            || prop_lower.contains("audio")
            || prop_lower.contains("lecteur")
            || prop_lower.contains("player")
            || prop_lower.contains("play")
            || prop_lower.contains("lecture")
            || prop_lower.contains("jouer")
            || prop_lower.contains("lancer")
            || prop_lower.contains("regarder")
            || prop_lower.contains("ecouter")
            || prop_lower.contains("écouter");
        if is_media_query {
            return Some(540.0);
        }
    }

    let is_elem_cross = elem.name.contains("Fermer la fenêtre")
        || elem.name.contains("Fermer (croix")
        || elem.name.contains("croix")
        || elem.name.contains('✕')
        || elem.name.contains('×')
        || elem.name.eq_ignore_ascii_case("fermer")
        || elem.name.eq_ignore_ascii_case("close")
        || elem.class_name.contains("close")
        || elem.automation_id.to_lowercase().contains("close");
    let is_prop_cross = prop_lower.contains("fermer la fen")
        || prop_lower.contains("close window")
        || prop_lower.contains("croix")
        || prop_lower == "fermer"
        || prop_lower == "close"
        || prop_lower == "x"
        || prop_lower.contains("fermer la notification")
        || prop_lower.contains("fermer le bandeau");
    if is_elem_cross && is_prop_cross {
        return Some(550.0);
    }

    let is_elem_min = elem.name.contains("Réduire la fenêtre")
        || elem.automation_id.to_lowercase().contains("minimize");
    let is_prop_min = prop_lower.contains("réduire la fen")
        || prop_lower.contains("reduire la fen")
        || prop_lower.contains("minimize")
        || prop_lower == "réduire"
        || prop_lower == "reduire";
    if is_elem_min && is_prop_min {
        return Some(560.0);
    }

    let is_elem_max = elem.name.contains("Agrandir")
        || elem.name.contains("Restaurer")
        || elem.automation_id.to_lowercase().contains("maximize")
        || elem.automation_id.to_lowercase().contains("restore");
    let is_prop_max = prop_lower.contains("agrandir")
        || prop_lower.contains("restaurer")
        || prop_lower.contains("maximize")
        || prop_lower.contains("restore");
    if is_elem_max && is_prop_max {
        return Some(560.0);
    }

    let is_search_query = prop_lower.contains("search") || prop_lower.contains("recherch") || prop_lower.contains("query");
    if is_search_query && (elem.is_input || elem.is_edit_or_textarea) {
        let elem_str = format!("{} {} {} {}", elem.name, elem.automation_id, elem.aria_role, elem.class_name).to_lowercase();
        if elem_str.contains("search") || elem_str.contains("recherch") || elem_str.contains("query") || elem_str.contains("find") {
            return Some(480.0);
        }
    }

    let ecom_bonus = ecommerce_match_bonus(prop_clean, &elem.name)
        .max(ecommerce_match_bonus(prop_clean, &elem.aria_label));
    let download_bonus = download_match_bonus(prop_clean, &elem.name)
        .max(download_match_bonus(prop_clean, &elem.aria_label));
    let mut best_score: Option<f32> = None;

    let mut regex_score = 0.0f32;
    if matches_pattern(prop, &elem.name) { regex_score = regex_score.max(180.0); }
    if !elem.aria_label.is_empty() && matches_pattern(prop, &elem.aria_label) { regex_score = regex_score.max(190.0); }
    if !elem.aria_description.is_empty() && matches_pattern(prop, &elem.aria_description) { regex_score = regex_score.max(150.0); }
    if !elem.aria_indications.is_empty() && matches_pattern(prop, &elem.aria_indications) { regex_score = regex_score.max(130.0); }
    if matches_pattern(prop, &elem.help_text) { regex_score = regex_score.max(160.0); }
    if matches_pattern(prop, &elem.automation_id) { regex_score = regex_score.max(150.0); }
    if matches_pattern(prop, &elem.value_text) { regex_score = regex_score.max(140.0); }
    if matches_pattern(prop, &elem.localized_type) { regex_score = regex_score.max(110.0); }
    if matches_pattern(prop, &elem.aria_role) { regex_score = regex_score.max(120.0); }
    if matches_pattern(prop, &elem.class_name) { regex_score = regex_score.max(90.0); }
    if !elem.primary_class.is_empty() && matches_pattern(prop, &elem.primary_class) { regex_score = regex_score.max(140.0); }
    for (k, v) in &elem.data_attributes {
        if matches_pattern(prop, v) { regex_score = regex_score.max(170.0); }
        else if matches_pattern(prop, k) { regex_score = regex_score.max(120.0); }
    }

    if regex_score > 0.0 {
        regex_score += ecom_bonus + download_bonus;
        if !elem.name.is_empty() && prop_clean.len() >= 3 {
            let ratio = (elem.name.len() as f32) / (prop_clean.len() as f32);
            if ratio > 3.0 {
                let len_penalty = ((ratio - 3.0) * 4.0).min(120.0);
                regex_score = (regex_score - len_penalty).max(10.0);
            }
        }
        best_score = Some(regex_score);
    }

    let q_words = clean_words(prop);
    if q_words.is_empty() {
        return best_score;
    }

    let id_lower = elem.automation_id.to_lowercase();
    let help_lower = elem.help_text.to_lowercase();
    let val_lower = elem.value_text.to_lowercase();
    let class_lower = elem.class_name.to_lowercase();
    let type_lower = elem.localized_type.to_lowercase();
    let aria_lower = elem.aria_role.to_lowercase();
    let aria_desc_lower = elem.aria_description.to_lowercase();
    let aria_ind_lower = elem.aria_indications.to_lowercase();

    let name_words = clean_words(&name_lower);
    let aria_label_words = clean_words(&aria_label_lower);
    let aria_desc_words = clean_words(&aria_desc_lower);
    let aria_ind_words = clean_words(&aria_ind_lower);
    let id_words = clean_words(&id_lower);
    let help_words = clean_words(&help_lower);
    let val_words = clean_words(&val_lower);
    let class_words = clean_words(&class_lower);
    let type_words = clean_words(&type_lower);
    let aria_words = clean_words(&aria_lower);

    let mut total_score = 0.0f32;
    let mut matched_words_count = 0usize;

    for qw in &q_words {
        let weight = (qw.len() as f32).max(1.0);

        let check_attr = |attr_full: &str, attr_words: &[String], mult: f32| -> f32 {
            if attr_words.iter().any(|w| w == qw) {
                10.0 * mult
            } else if attr_full.contains(qw) {
                6.0 * mult
            } else if attr_words.iter().any(|w| (w.starts_with(qw) || qw.starts_with(w)) && qw.len() >= 3 && w.len() >= 3) {
                4.0 * mult
            } else {
                0.0
            }
        };

        let s_name = check_attr(&name_lower, &name_words, 3.2);
        let s_aria_label = check_attr(&aria_label_lower, &aria_label_words, 3.4);
        let s_aria_desc = check_attr(&aria_desc_lower, &aria_desc_words, 2.8);
        let s_aria_ind = check_attr(&aria_ind_lower, &aria_ind_words, 2.2);
        let s_help = check_attr(&help_lower, &help_words, 3.0);
        let s_id = check_attr(&id_lower, &id_words, 2.5);
        let s_val = check_attr(&val_lower, &val_words, 2.0);
        let s_type = check_attr(&type_lower, &type_words, 1.8);
        let s_class = check_attr(&class_lower, &class_words, 1.2);
        let s_aria = check_attr(&aria_lower, &aria_words, 2.2);
        let s_primary_class = check_attr(&elem.primary_class, &clean_words(&elem.primary_class), 2.2);
        let mut s_data = 0.0f32;
        for (k, v) in &elem.data_attributes {
            let v_words = clean_words(v);
            let s_val = check_attr(v, &v_words, 2.6);
            let k_words = clean_words(k);
            let s_k = check_attr(k, &k_words, 1.5);
            s_data = s_data.max(s_val).max(s_k);
        }

        let best_match = s_name
            .max(s_aria_label)
            .max(s_aria_desc)
            .max(s_aria_ind)
            .max(s_help)
            .max(s_id)
            .max(s_val)
            .max(s_type)
            .max(s_class)
            .max(s_primary_class)
            .max(s_data)
            .max(s_aria);
        if best_match > 0.0 {
            matched_words_count += 1;
            total_score += best_match * weight;
        }
    }

    if matched_words_count == 0 {
        return best_score;
    }

    if q_words.len() >= 3 && matched_words_count < 2 {
        return None;
    }

    if matched_words_count == q_words.len() {
        total_score += 50.0 * (q_words.len() as f32);
        if !name_words.is_empty() && name_words.len() == q_words.len() {
            total_score += 80.0;
        }
    } else {
        total_score *= (matched_words_count as f32) / (q_words.len() as f32);
    }

    let mut unexpected_words_penalty = 0.0f32;
    for nw in &name_words {
        if !q_words.iter().any(|qw| qw == nw || nw.contains(qw) || qw.contains(nw)) {
            unexpected_words_penalty += 35.0;
        }
    }
    total_score = (total_score - unexpected_words_penalty).max(1.0);

    if !name_words.is_empty() && name_words.len() > q_words.len() * 4 {
        let excess = (name_words.len() - q_words.len() * 4) as f32;
        total_score = (total_score - excess * 2.0).max(5.0);
    }

    if total_score >= 15.0 {
        total_score += ecom_bonus;
        total_score += download_bonus;
    }

    Some(best_score.map_or(total_score, |s| s.max(total_score)))
}

#[cfg(windows)]
fn score_element(elem: &UiaElementInfo, query: &str) -> Option<f32> {
    let propositions = extract_target_propositions(query);
    let mut max_score: Option<f32> = None;

    for (idx, prop) in propositions.iter().enumerate() {
        if let Some(score) = score_single_proposition(elem, prop) {
            let line_priority_penalty = (idx as f32) * 1.5;
            let adjusted = (score - line_priority_penalty).max(1.0);
            max_score = Some(max_score.map_or(adjusted, |s| s.max(adjusted)));
        }
    }

    max_score
}

pub fn is_poor_or_redundant_link(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.len() < 2
}

pub fn score_enriched_link(text: &str) -> f32 {
    let clean = text.trim();
    let char_count = clean.chars().count();
    let lower = clean.to_lowercase();

    let mut score = 10.0f32;

    if (18..=95).contains(&char_count) {
        score += 15.0;
    } else if char_count < 10 {
        score -= 8.0;
    } else if char_count > 120 {
        score -= 5.0;
    }

    if clean.contains("[aria:") { score += 25.0; }
    if clean.contains("[desc:") { score += 15.0; }
    if clean.contains("[data:") || clean.contains("testid:") { score += 20.0; }

    const TECH_KEYWORDS: &[&str] = &[
        "go", "gb", "to", "tb", "ram", "pro", "max", "ultra", "plus", "lite",
        "mini", "ghz", "core", "ssd", "oled", "led", "4k", "5g", "wifi",
        "intel", "amd", "ryzen", "rtx", "gtx", "apple", "samsung", "asus",
        "sony", "dell", "hp", "lenovo",
    ];
    for &kw in TECH_KEYWORDS {
        if lower.split(|c: char| !c.is_alphanumeric()).any(|w| w == kw) {
            score += 8.0;
        }
    }

    if clean.contains('€') || clean.contains('$') || lower.contains("eur") || lower.contains("usd") {
        score += 20.0;
    }
    if clean.contains('★') || clean.contains('☆') || lower.contains("avis") || lower.contains("étoile") || lower.contains("etoile") {
        score += 15.0;
    }

    score
}

pub fn score_enriched_button(text: &str) -> f32 {
    let clean = text.trim();
    let lower = clean.to_lowercase();
    let mut score = 10.0f32;

    const HIGH_VALUE_BUTTONS: &[&str] = &[
        "panier", "cart", "commander", "commande", "valider", "passer la commande",
        "voir le panier", "payer", "checkout", "finaliser", "confirmer", "continuer",
        "suivant", "ajouter", "soumettre", "submit", "acheter", "terminer", "accepter",
        "activer", "autoriser", "fermer", "plus tard", "refuser", "bloquer", "croix", "close", "dismiss",
        "non merci", "ne plus afficher", "ignorer", "pas maintenant",
        "play", "lecture", "jouer", "pause", "vidéo", "video", "audio", "écouter", "regarder",
        "télécharger", "telecharger", "download", "installer", "install", "obtenir", "get",
    ];

    for &kw in HIGH_VALUE_BUTTONS {
        if lower.contains(kw) {
            score += 60.0;
            break;
        }
    }

    if clean.contains('€') || clean.contains('$') || lower.contains("eur") || lower.contains("usd") {
        score += 30.0;
    }
    if clean.contains("[aria:") { score += 15.0; }
    if clean.contains("[desc:") { score += 15.0; }
    if clean.contains("[data:") || clean.contains("testid:") || clean.contains("action:") { score += 20.0; }

    let words = clean.split_whitespace().count();
    if (1..=4).contains(&words) {
        score += 10.0;
    } else if words > 8 {
        score -= 15.0;
    }

    score
}

#[cfg(windows)]
fn name_words_count(s: &str) -> usize {
    s.split_whitespace().count()
}

#[cfg(windows)]
pub fn get_parent_container_rect(
    walker: &IUIAutomationTreeWalker,
    element: &IUIAutomationElement,
    child_rect: &RECT,
) -> Option<RECT> {
    let child_w = child_rect.right - child_rect.left;
    let child_h = child_rect.bottom - child_rect.top;
    let mut current = element.clone();

    for _ in 0..3 {
        if let Ok(parent) = unsafe { walker.GetParentElement(&current) } {
            if let Ok(pr) = unsafe { parent.CurrentBoundingRectangle() } {
                let pw = pr.right - pr.left;
                let ph = pr.bottom - pr.top;
                if pw >= child_w && ph >= child_h && (pw > child_w + 4 || ph > child_h + 4) && pw < 2800 && ph < 2000 {
                    return Some(pr);
                }
            }
            current = parent;
        } else {
            break;
        }
    }
    None
}

/// Calcule la délimitation optimale d'une zone (zone bleue) en se ferrant aux conteneurs
/// parents au lieu de se restreindre à la boîte englobante minimale des éléments enfants.
#[cfg(windows)]
pub fn compute_zone_rect_anchored_to_parents(
    elements: &[UiaElementInfo],
    window_rect: Option<RECT>,
) -> RECT {
    if elements.is_empty() {
        return window_rect.unwrap_or_default();
    }

    let mut min_left = elements.iter().map(|e| e.rect.left).min().unwrap_or(0);
    let mut min_top = elements.iter().map(|e| e.rect.top).min().unwrap_or(0);
    let mut max_right = elements.iter().map(|e| e.rect.right).max().unwrap_or(0);
    let mut max_bottom = elements.iter().map(|e| e.rect.bottom).max().unwrap_or(0);

    let parent_rects: Vec<&RECT> = elements.iter().filter_map(|e| e.parent_rect.as_ref()).collect();
    if !parent_rects.is_empty() {
        let p_min_left = parent_rects.iter().map(|r| r.left).min().unwrap_or(min_left);
        let p_min_top = parent_rects.iter().map(|r| r.top).min().unwrap_or(min_top);
        let p_max_right = parent_rects.iter().map(|r| r.right).max().unwrap_or(max_right);
        let p_max_bottom = parent_rects.iter().map(|r| r.bottom).max().unwrap_or(max_bottom);

        let pw = p_max_right - p_min_left;
        let ph = p_max_bottom - p_min_top;
        if pw > 0 && ph > 0 && pw < 2800 && ph < 2000 {
            min_left = p_min_left;
            min_top = p_min_top;
            max_right = p_max_right;
            max_bottom = p_max_bottom;
        }
    } else {
        const PADDING: i32 = 8;
        min_left -= PADDING;
        min_top -= PADDING;
        max_right += PADDING;
        max_bottom += PADDING;
    }

    if let Some(win) = window_rect {
        min_left = min_left.max(win.left);
        min_top = min_top.max(win.top);
        max_right = max_right.min(win.right);
        max_bottom = max_bottom.min(win.bottom);
    }

    RECT { left: min_left, top: min_top, right: max_right, bottom: max_bottom }
}

/// Fait défiler les fenêtres de manière cyclique stable avec les flèches (-1 ou +1)
/// sans subir le réordonnancement du Z-order de Windows qui cause le va-et-vient.
#[cfg(windows)]
pub fn cycle_user_window(
    user_windows: &[(HWND, String)],
    current_hwnd: Option<HWND>,
    direction: i32,
) -> Option<HWND> {
    if user_windows.is_empty() {
        return None;
    }

    let mut stable_windows = user_windows.to_vec();
    stable_windows.sort_by_key(|&(h, _)| {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(h, &mut r).is_ok() } {
            (r.left, r.top)
        } else {
            (0, 0)
        }
    });

    let current = current_hwnd.unwrap_or_else(|| stable_windows[0].0);
    let cur_idx = stable_windows.iter().position(|&(h, _)| h == current).unwrap_or(0);
    let len = stable_windows.len() as i32;
    let next_idx = ((cur_idx as i32 + direction).rem_euclid(len)) as usize;

    let target_hwnd = stable_windows[next_idx].0;
    force_foreground_window(target_hwnd);
    restore_if_iconic(target_hwnd);

    Some(target_hwnd)
}

/// Fait défiler les fenêtres de manière cyclique sous macOS et Linux
#[cfg(not(windows))]
pub fn cycle_user_window(
    user_windows: &[(String, String)],
    current_target: Option<&str>,
    direction: i32,
) -> Option<String> {
    if user_windows.is_empty() {
        return None;
    }
    let cur_idx = current_target
        .and_then(|cur| user_windows.iter().position(|(id, _)| id == cur))
        .unwrap_or(0);
    let len = user_windows.len() as i32;
    let next_idx = ((cur_idx as i32 + direction).rem_euclid(len)) as usize;
    let (target_id, _) = &user_windows[next_idx];
    force_foreground_window(target_id);
    restore_if_iconic(target_id);
    Some(target_id.clone())
}