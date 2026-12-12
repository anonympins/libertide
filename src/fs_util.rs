use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::OnceLock;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const KEYRING_SERVICE_NAME: &str = "libertide";
pub const KEYRING_VAULT_KEY_NAME: &str = "profile_vault_master_key";

/// Stocke un secret ou une clé API dans le trousseau natif de l'OS (Credential Manager / Keychain / Secret Service).
pub fn store_in_keyring(key: &str, secret: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, key)
        .map_err(|e| format!("Erreur création entrée keyring: {e}"))?;
    entry.set_password(secret)
        .map_err(|e| format!("Erreur écriture keyring: {e}"))
}

/// Lit un secret depuis le trousseau natif de l'OS.
pub fn read_from_keyring(key: &str) -> Option<String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, key).ok()?;
    let password = entry.get_password().ok()?;
    let trimmed = password.trim();
    if !trimmed.is_empty() {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Supprime un secret du trousseau natif de l'OS.
pub fn delete_from_keyring(key: &str) -> Result<(), String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE_NAME, key) {
        let _ = entry.delete_credential();
    }
    Ok(())
}

/// Récupère un secret (clé API, token) de manière sécurisée et hiérarchisée :
/// 1. Trousseau sécurisé natif de l'OS (keyring)
/// 2. Variable d'environnement en mémoire (std::env::var)
/// 3. Profil sécurisé chiffré local (profile.vault)
pub fn get_secret(key: &str) -> Option<String> {
    let clean_key = key.trim();
    if clean_key.is_empty() {
        return None;
    }

    // 1. Consultation prioritaire du trousseau chiffré de l'OS
    if let Some(secret) = read_from_keyring(clean_key) {
        return Some(secret);
    }

    // 2. Repli sur les variables d'environnement de processus
    if let Ok(val) = std::env::var(clean_key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            let _ = store_in_keyring(clean_key, trimmed);
            return Some(trimmed.to_string());
        }
    }

    // 3. Repli sur le profil sécurisé chiffré
    migrate_env_file_if_needed();
    if let Some(val) = read_env_var_from_file(".env", clean_key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            let _ = store_in_keyring(clean_key, trimmed);
            return Some(trimmed.to_string());
        }
    }

    None
}

/// Enregistre un secret de manière sécurisée :
/// - Stocke de façon chiffrée dans le coffre natif de l'OS.
/// - Sauvegarde dans le profil sécurisé chiffré local (profile.vault).
/// - Définit la variable dans l'environnement du processus actif.
/// - N'écrit jamais de secret en clair sur le disque.
pub fn set_secret(key: &str, secret: &str) -> Result<(), String> {
    let clean_key = key.trim();
    let clean_secret = secret.trim();

    if clean_secret.is_empty() {
        return delete_secret(clean_key);
    }

    std::env::set_var(clean_key, clean_secret);

    // Écriture systématique dans le profil chiffré local
    let _ = write_env_var_to_file(".env", clean_key, clean_secret);

    match store_in_keyring(clean_key, clean_secret) {
        Ok(()) => {
            println!("[Security] Clé '{clean_key}' enregistrée dans le trousseau de l'OS et le profil sécurisé.");
            Ok(())
        }
        Err(e) => {
            println!("[Security] Trousseau OS indisponible ({e}). Clé enregistrée dans le profil sécurisé chiffré (profile.vault).");
            Ok(())
        }
    }
}

/// Supprime un secret du trousseau OS, de l'environnement et du profil sécurisé
pub fn delete_secret(key: &str) -> Result<(), String> {
    let clean_key = key.trim();
    let _ = delete_from_keyring(clean_key);
    std::env::remove_var(clean_key);
    let _ = remove_env_var_from_file(".env", clean_key);
    Ok(())
}

/// Résout l'emplacement réel du fichier .env sur le disque
pub fn find_env_file() -> PathBuf {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    if manifest_path.is_file() {
        return manifest_path;
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut curr = exe.parent();
        for _ in 0..6 {
            if let Some(dir) = curr {
                let p = dir.join(".env");
                if p.is_file() {
                    return p;
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut curr = Some(cwd.as_path());
        for _ in 0..5 {
            if let Some(dir) = curr {
                let p = dir.join(".env");
                if p.is_file() {
                    return p;
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }
    PathBuf::from(".env")
}

/// Résout l'emplacement du fichier de profil sécurisé chiffré (profile.vault)
pub fn find_profile_vault_file() -> PathBuf {
    let env_file = find_env_file();
    env_file
        .parent()
        .map(|p| p.join("profile.vault"))
        .unwrap_or_else(|| PathBuf::from("profile.vault"))
}

/// Résout l'emplacement du fichier des espaces de travail sauvegardés (workspaces.json)
pub fn find_workspaces_file() -> PathBuf {
    let env_file = find_env_file();
    env_file
        .parent()
        .map(|p| p.join("workspaces.json"))
        .unwrap_or_else(|| PathBuf::from("workspaces.json"))
}

/// Résout l'emplacement du fichier de configuration des macros (macros.json)
pub fn find_macros_file() -> PathBuf {
    let env_file = find_env_file();
    env_file
        .parent()
        .map(|p| p.join("macros.json"))
        .unwrap_or_else(|| PathBuf::from("macros.json"))
}

/// Résout l'emplacement du fichier de configuration des remappages de touches (key_remaps.json)
pub fn find_key_remaps_file() -> PathBuf {
    let direct = PathBuf::from("key_remaps.json");
    if direct.is_file() {
        return direct;
    }
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("key_remaps.json");
    if manifest_path.is_file() {
        return manifest_path;
    }
    let env_file = find_env_file();
    if let Some(parent) = env_file.parent() {
        let p = parent.join("key_remaps.json");
        if p.is_file() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut curr = exe.parent();
        for _ in 0..6 {
            if let Some(dir) = curr {
                let p = dir.join("key_remaps.json");
                if p.is_file() {
                    return p;
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut curr = Some(cwd.as_path());
        for _ in 0..5 {
            if let Some(dir) = curr {
                let p = dir.join("key_remaps.json");
                if p.is_file() {
                    return p;
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }
    PathBuf::from("key_remaps.json")
}

/// Ouvre une boîte de dialogue native pour sélectionner un fichier ou une image
#[cfg(windows)]
pub fn pick_file_dialog() -> Option<PathBuf> {
    #[allow(non_snake_case)]
    #[repr(C)]
    struct OPENFILENAMEW {
        lStructSize: u32,
        hwndOwner: *mut std::ffi::c_void,
        hInstance: *mut std::ffi::c_void,
        lpstrFilter: *const u16,
        lpstrCustomFilter: *mut u16,
        nMaxCustFilter: u32,
        nFilterIndex: u32,
        lpstrFile: *mut u16,
        nMaxFile: u32,
        lpstrFileTitle: *mut u16,
        nMaxFileTitle: u32,
        lpstrInitialDir: *const u16,
        lpstrTitle: *const u16,
        Flags: u32,
        nFileOffset: u16,
        nFileExtension: u16,
        lpstrDefExt: *const u16,
        lCustData: usize,
        lpfnHook: *const (),
        lpTemplateName: *const u16,
        pvReserved: *mut std::ffi::c_void,
        dwReserved: u32,
        FlagsEx: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> windows::Win32::Foundation::BOOL;
    }

    let mut file_buf = vec![0u16; 1024];
    let filter: Vec<u16> = "Fichiers multimédias et documents\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.svg;*.pdf;*.txt;*.md;*.json;*.rs;*.py;*.c;*.cpp;*.toml;*.csv\0Tous les fichiers (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Sélectionner un fichier ou une image\0".encode_utf16().collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: std::ptr::null_mut(),
        hInstance: std::ptr::null_mut(),
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: std::ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: std::ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: std::ptr::null(),
        lpstrTitle: title.as_ptr(),
        Flags: 0x00080000 | 0x00001000 | 0x00000800 | 0x00000004, // OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: std::ptr::null(),
        lCustData: 0,
        lpfnHook: std::ptr::null(),
        lpTemplateName: std::ptr::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok.as_bool() {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        if len > 0 {
            let path_str = String::from_utf16_lossy(&file_buf[..len]);
            let p = PathBuf::from(path_str.trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }

    // Repli de secours via PowerShell configuré avec l'appartement STA
    let ps_script = r#"[System.Reflection.Assembly]::LoadWithPartialName('System.Windows.Forms') | Out-Null; $f = New-Object System.Windows.Forms.OpenFileDialog; $f.Title = 'Sélectionner un fichier ou une image'; $f.Filter = 'Fichiers multimédias et documents (*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.svg;*.pdf;*.txt;*.md;*.json;*.rs;*.py)|*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.svg;*.pdf;*.txt;*.md;*.json;*.rs;*.py|Tous les fichiers (*.*)|*.*'; if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $f.FileName }"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if out.status.success() {
        let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path_str.is_empty() {
            let p = PathBuf::from(path_str);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Ouvre une boîte de dialogue native pour sélectionner un dossier (code, documents de recherche)
#[cfg(windows)]
pub fn pick_folder_dialog() -> Option<PathBuf> {
    let ps_script = r#"[System.Reflection.Assembly]::LoadWithPartialName('System.Windows.Forms') | Out-Null; $f = New-Object System.Windows.Forms.FolderBrowserDialog; $f.Description = 'Sélectionner un dossier de code ou de documents de recherche'; $f.ShowNewFolderButton = $false; if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $f.SelectedPath }"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if out.status.success() {
        let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path_str.is_empty() {
            let p = PathBuf::from(path_str);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

/// Inspecte récursivement un dossier de code ou de documents de recherche et génère une synthèse structurée avec le contenu des fichiers clés
pub fn read_folder_summary_and_files(
    folder: &Path,
    max_total_chars: usize,
) -> (String, Vec<PathBuf>) {
    if !folder.is_dir() {
        return (String::new(), Vec::new());
    }

    let mut out = String::new();
    out.push_str(&format!("### Arborescence et contenu du dossier : \"{}\"\n", folder.display()));

    let mut tree_lines = Vec::new();
    let mut files_to_read = Vec::new();
    let mut image_files = Vec::new();

    let mut stack = vec![(folder.to_path_buf(), 0usize)];
    let ignored_dirs = [
        ".git", ".svn", ".hg", "target", "node_modules", "bower_components",
        ".idea", ".vscode", "__pycache__", ".pytest_cache", ".mypy_cache",
        ".ruff_cache", "dist", "build", "out", ".cache", ".next", ".nuxt",
        "vendor", ".venv", "venv", "env", "coverage", ".gradle", ".cargo",
        "site-packages", ".turbo", ".parcel-cache", "bin", "obj",
        "models", "weights", "checkpoints", "artifacts", "tmp", "temp",
    ];

    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 {
            continue;
        }
        let mut entries = match std::fs::read_dir(&dir) {
            Ok(e) => e.flatten().collect::<Vec<_>>(),
            Err(_) => continue,
        };
        entries.sort_by_key(|e| e.path());

        for entry in entries {
            let p = entry.path();
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname.starts_with('.') && fname != ".env" {
                continue;
            }

            let indent = "  ".repeat(depth + 1);
            if p.is_dir() {
                if ignored_dirs.iter().any(|&ig| fname.eq_ignore_ascii_case(ig)) {
                    tree_lines.push(format!("{indent}📁 {fname}/ (ignoré)"));
                    continue;
                }
                tree_lines.push(format!("{indent}📁 {fname}/"));
                stack.push((p, depth + 1));
            } else if p.is_file() {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                let fname_lower = fname.to_lowercase();

                // Ignorer les fichiers minifiés, source-maps et verrous volumineux
                if fname_lower.ends_with(".min.js")
                    || fname_lower.ends_with(".min.css")
                    || fname_lower.ends_with(".map")
                    || fname_lower == "package-lock.json"
                    || fname_lower == "pnpm-lock.yaml"
                {
                    continue;
                }

                let is_img = matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "webp" | "bmp" | "svg" | "gif" | "tiff" | "ico"
                );
                if is_img {
                    tree_lines.push(format!("{indent}🖼️ {fname}"));
                    image_files.push(p);
                } else {
                    let is_readable = matches!(
                        ext.as_str(),
                        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp"
                            | "java" | "go" | "html" | "css" | "json" | "toml" | "yaml" | "yml"
                            | "md" | "txt" | "pdf" | "sh" | "sql" | "env" | "xml" | "csv"
                    );
                    if is_readable {
                        tree_lines.push(format!("{indent}📄 {fname}"));
                        files_to_read.push(p);
                    } else {
                        tree_lines.push(format!("{indent}📦 {fname}"));
                    }
                }
            }
        }
    }

    out.push_str("#### Arborescence des fichiers :\n");
    let tree_preview: Vec<String> = tree_lines.into_iter().take(50).collect();
    out.push_str(&tree_preview.join("\n"));
    out.push_str("\n\n#### Contenu extrait des fichiers du dossier :\n");

    let mut current_chars = out.len();
    let mut files_included = 0;

    for file_path in &files_to_read {
        if current_chars >= max_total_chars {
            out.push_str(&format!("\n[... {} autre(s) fichier(s) omis pour préserver le contexte]\n", files_to_read.len().saturating_sub(files_included)));
            break;
        }

        let fname = file_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();

        // Ignorer les fichiers trop volumineux (> 500 Ko) pour préserver le contexte et la RAM
        if let Ok(meta) = file_path.metadata() {
            if meta.len() > 500 * 1024 {
                continue;
            }
        }

        let content_opt = if ext == "pdf" {
            read_pdf_text(file_path)
        } else {
            std::fs::read_to_string(file_path).ok()
        };

        if let Some(content) = content_opt {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                let max_per_file = 3500;
                let file_text = if trimmed.len() > max_per_file {
                    let mut end = max_per_file;
                    while end > 0 && !trimmed.is_char_boundary(end) {
                        end -= 1;
                    }
                    format!("{}\n[...tronqué...]", &trimmed[..end])
                } else {
                    trimmed.to_string()
                };

                let block = format!("\n##### Fichier : `{fname}`\n```{ext}\n{file_text}\n```\n");
                out.push_str(&block);
                current_chars += block.len();
                files_included += 1;
            }
        }
    }

    (out, image_files)
}

// ============================================================================
// Gestion des environnements de travail sauvegardés (Workspace Layouts)
// ============================================================================

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SavedWindowEntry {
    pub title: String,
    pub exe_name: String,
    pub exe_path: Option<String>,
    pub rect: [i32; 4],
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub url_or_doc: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SavedWorkspace {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub windows: Vec<SavedWindowEntry>,
    pub thumbnail_bmp_b64: Option<String>,
    pub live_subtitles_active: bool,
}

/// Charge la liste des environnements de travail enregistrés
pub fn load_saved_workspaces() -> Vec<SavedWorkspace> {
    let path = find_workspaces_file();
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(list) = serde_json::from_str::<Vec<SavedWorkspace>>(&content) {
            return list;
        }
    }
    Vec::new()
}

/// Sauvegarde la liste complète des environnements de travail sur disque
pub fn save_all_workspaces_to_disk(list: &[SavedWorkspace]) -> std::io::Result<()> {
    let path = find_workspaces_file();
    let json = serde_json::to_string_pretty(list).unwrap_or_default();
    std::fs::write(path, json)
}

/// Supprime un environnement de travail sauvegardé par son identifiant
pub fn delete_saved_workspace(id: &str) -> Result<(), String> {
    let mut list = load_saved_workspaces();
    let before = list.len();
    list.retain(|w| w.id != id);
    if list.len() < before {
        save_all_workspaces_to_disk(&list).map_err(|e| e.to_string())
    } else {
        Err("Espace de travail introuvable.".to_string())
    }
}

/// Capture l'intégralité de l'agencement actuel des fenêtres et des services d'arrière-plan
pub fn capture_current_workspace(name_override: Option<&str>) -> SavedWorkspace {
    let now_str = crate::current_time_str();
    let user_wins = crate::window_util::list_user_windows();
    let mut windows_entries = Vec::new();

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, WINDOWPLACEMENT};

        for &(hwnd, ref title) in &user_wins {
            let (_pid, exe_name) = crate::window_util::get_window_process_info(hwnd);
            let is_min = unsafe { IsIconic(hwnd).as_bool() };
            let is_max = unsafe { IsZoomed(hwnd).as_bool() };

            let mut r = RECT::default();
            let rect = if is_min {
                let mut wp = WINDOWPLACEMENT::default();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                if unsafe { GetWindowPlacement(hwnd, &mut wp).is_ok() } {
                    let nr = wp.rcNormalPosition;
                    [nr.left, nr.top, nr.right, nr.bottom]
                } else {
                    [100, 100, 1000, 700]
                }
            } else if unsafe { GetWindowRect(hwnd, &mut r).is_ok() } {
                [r.left, r.top, r.right, r.bottom]
            } else {
                [100, 100, 1000, 700]
            };

            let exe_path = find_executable_in_path(&exe_name).map(|p| p.to_string_lossy().to_string());
            let url_or_doc = crate::window_util::extract_filename_from_title(title);

            windows_entries.push(SavedWindowEntry {
                title: title.clone(),
                exe_name,
                exe_path,
                rect,
                is_minimized: is_min,
                is_maximized: is_max,
                url_or_doc,
            });
        }
    }

    #[cfg(not(windows))]
    {
        for (id, title) in &user_wins {
            let rect = crate::window_util::get_active_window_rect().unwrap_or([100, 100, 1200, 800]);
            windows_entries.push(SavedWindowEntry {
                title: title.clone(),
                exe_name: id.clone(),
                exe_path: None,
                rect,
                is_minimized: false,
                is_maximized: false,
                url_or_doc: crate::window_util::extract_filename_from_title(title),
            });
        }
    }

    let generated_name = match name_override {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => {
            // Nom sémantique automatique déduit du faisceau d'applications actives
            let titles: Vec<&str> = user_wins.iter().map(|(_, t)| t.as_str()).take(3).collect();
            if titles.is_empty() {
                "Espace de travail".to_string()
            } else {
                let mut names = Vec::new();
                for t in titles {
                    let clean = crate::window_util::clean_process_name(t);
                    let n = if !clean.is_empty() { clean } else { t.chars().take(22).collect() };
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
                format!("Espace : {}", names.join(" & "))
            }
        }
    };

    let id = format!("ws_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
    let live_subtitles_active = crate::audio::is_live_subtitles_active();

    SavedWorkspace {
        id,
        name: generated_name,
        created_at: now_str,
        windows: windows_entries,
        thumbnail_bmp_b64: None,
        live_subtitles_active,
    }
}

/// Restaure fidèlement chaque fenêtre d'un agencement sauvegardé
pub fn restore_workspace_layout_entry(ws: &SavedWorkspace) -> Result<String, String> {
    println!("[Workspace] Restauration de l'espace de travail \"{}\" ({} fenêtre(s))...", ws.name, ws.windows.len());

    for win in &ws.windows {
        #[cfg(windows)]
        {
            let user_windows = crate::window_util::list_user_windows();
            let matched = crate::window_util::find_windows_matching(&win.title, &user_windows, None);
            if let Some(&hwnd) = matched.first() {
                let [x, y, r, b] = win.rect;
                let w = (r - x).max(200);
                let h = (b - y).max(150);
                crate::window_util::apply_window_rect(hwnd, x, y, w, h);
                if win.is_maximized {
                    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE); }
                } else if win.is_minimized {
                    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE); }
                }
            }
        }
        #[cfg(not(windows))]
        {
            crate::window_util::apply_window_rect(&win.title, win.rect[0], win.rect[1], win.rect[2] - win.rect[0], win.rect[3] - win.rect[1]);
        }
    }

    Ok(format!("Espace de travail « {} » restauré.", ws.name))
}

// ============================================================================
// Profil sécurisé local chiffré (profile.vault)
// ============================================================================

static VAULT_MUTEX: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

fn vault_mutex() -> &'static std::sync::Mutex<()> {
    VAULT_MUTEX.get_or_init(|| std::sync::Mutex::new(()))
}

fn get_machine_fallback_key() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "default_user".to_string());
    let machine = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "local_machine".to_string());
    let raw = format!("libertide_{user}@{machine}_fallback_vault_key");
    let digest = sha256_digest(raw.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}

fn get_or_create_vault_master_key() -> String {
    if let Some(k) = read_from_keyring(KEYRING_VAULT_KEY_NAME) {
        if !k.trim().is_empty() {
            return k;
        }
    }

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let raw = format!("{seed}_{pid}_libertide_secure_profile_master");
    let digest = sha256_digest(raw.as_bytes());
    let mut key_hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(key_hex, "{:02x}", b);
    }

    if store_in_keyring(KEYRING_VAULT_KEY_NAME, &key_hex).is_ok() {
        key_hex
    } else {
        get_machine_fallback_key()
    }
}

fn load_vault_map() -> HashMap<String, String> {
    let path = find_profile_vault_file();
    if !path.is_file() {
        return HashMap::new();
    }

    let master_key = get_or_create_vault_master_key();
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(_) => return HashMap::new(),
    };

    if data.len() < 8 + 1 + 16 + 12 + 16 || &data[0..8] != VAULT_MAGIC {
        return HashMap::new();
    }

    let salt: [u8; 16] = match data[9..25].try_into() {
        Ok(s) => s,
        Err(_) => return HashMap::new(),
    };
    let nonce: [u8; 12] = match data[25..37].try_into() {
        Ok(n) => n,
        Err(_) => return HashMap::new(),
    };
    let tag: [u8; 16] = match data[37..53].try_into() {
        Ok(t) => t,
        Err(_) => return HashMap::new(),
    };
    let ciphertext = &data[53..];

    let key = pbkdf2_sha256(master_key.as_bytes(), &salt, PBKDF2_ROUNDS);
    if let Ok(plaintext) = aes_256_gcm_decrypt(&key, &nonce, ciphertext, VAULT_MAGIC, &tag) {
        if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(&plaintext) {
            return map;
        }
    }

    let fallback = get_machine_fallback_key();
    let key_fb = pbkdf2_sha256(fallback.as_bytes(), &salt, PBKDF2_ROUNDS);
    if let Ok(plaintext) = aes_256_gcm_decrypt(&key_fb, &nonce, ciphertext, VAULT_MAGIC, &tag) {
        if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(&plaintext) {
            return map;
        }
    }

    HashMap::new()
}

fn save_vault_map(map: &HashMap<String, String>) -> Result<(), String> {
    let path = find_profile_vault_file();
    let master_key = get_or_create_vault_master_key();

    let json_bytes = serde_json::to_vec(map).map_err(|e| format!("Erreur sérialisation vault: {e}"))?;

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    for i in 0..16 {
        salt[i] = ((seed >> (i * 7)) ^ (seed.wrapping_mul(1664525) >> (i * 3))) as u8;
    }
    for i in 0..12 {
        nonce[i] = ((seed >> (i * 9 + 5)) ^ 0xA5) as u8;
    }

    let key = pbkdf2_sha256(master_key.as_bytes(), &salt, PBKDF2_ROUNDS);
    let (ciphertext, tag) = aes_256_gcm_encrypt(&key, &nonce, &json_bytes, VAULT_MAGIC);

    let mut file_payload = Vec::with_capacity(8 + 1 + 16 + 12 + 16 + ciphertext.len());
    file_payload.extend_from_slice(VAULT_MAGIC);
    file_payload.push(VAULT_VERSION);
    file_payload.extend_from_slice(&salt);
    file_payload.extend_from_slice(&nonce);
    file_payload.extend_from_slice(&tag);
    file_payload.extend_from_slice(&ciphertext);

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, file_payload).map_err(|e| format!("Échec d'écriture du coffre: {e}"))
}

fn migrate_env_file_if_needed() {
    static MIGRATION_ONCE: OnceLock<()> = OnceLock::new();
    MIGRATION_ONCE.get_or_init(|| {
        let env_path = find_env_file();
        if !env_path.is_file() {
            return;
        }

        let content = match std::fs::read_to_string(&env_path) {
            Ok(c) => c,
            Err(_) => return,
        };

        let mut extracted = Vec::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let clean_k = k.trim().to_string();
                let clean_v = v.trim().trim_matches('"').trim_matches('\'').to_string();
                if !clean_k.is_empty() && !clean_v.is_empty() {
                    extracted.push((clean_k, clean_v));
                }
            }
        }

        if !extracted.is_empty() {
            let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
            let mut map = load_vault_map();
            for (k, v) in extracted {
                let _ = store_in_keyring(&k, &v);
                map.insert(k, v);
            }
            let _ = save_vault_map(&map);
            println!("[Security] Variables d'environnement migrées automatiquement vers profile.vault.");

            let notice = "# [Security] Les variables d'environnement et secrets ont été migrés vers le profil sécurisé chiffré (profile.vault).\n# Ce fichier a été purgé pour éviter toute fuite sur le disque.\n";
            let _ = std::fs::write(&env_path, notice);
        }
    });
}

fn purge_env_file_if_exists() {
    let env_path = find_env_file();
    if env_path.is_file() {
        if let Ok(content) = std::fs::read_to_string(&env_path) {
            let has_plaintext = content.lines().any(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#') && t.contains('=')
            });
            if has_plaintext {
                let notice = "# [Security] Les variables d'environnement et secrets ont été migrés vers le profil sécurisé chiffré (profile.vault).\n# Ce fichier a été purgé pour éviter toute fuite sur le disque.\n";
                let _ = std::fs::write(&env_path, notice);
            }
        }
    }
}

/// Initialise le profil sécurisé chiffré local au démarrage et charge les variables dans l'environnement.
pub fn init_secure_profile() {
    let _ = get_or_create_vault_master_key();
    migrate_env_file_if_needed();
    let map = {
        let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
        load_vault_map()
    };
    for (k, v) in map {
        if std::env::var(&k).is_err() {
            std::env::set_var(&k, &v);
        }
    }
}

// ============================================================================
// Coffre-Fort Portable Chiffré & Profils Utilisateurs Mobiles (Zero-Cloud Vault)
// AES-256-GCM + PBKDF2-HMAC-SHA256 (Pur Rust)
// ============================================================================

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct UserProfilePackage {
    pub profile_name: String,
    pub created_at: String,
    pub env_vars: HashMap<String, String>,
    pub macros: Vec<(String, String)>,
    pub key_remaps: Vec<crate::keyboard_hook::CustomKeyRemap>,
    pub eye_calibration_json: Option<String>,
    pub voice_sample_wav_b64: Option<String>,
    pub knx_aliases: Vec<(String, String)>,
    #[serde(default)]
    pub saved_workspaces: Vec<SavedWorkspace>,
}

const VAULT_MAGIC: &[u8; 8] = b"LBTVAULT";
const VAULT_VERSION: u8 = 1;
const PBKDF2_ROUNDS: u32 = 10_000;

// --- SHA-256 & HMAC Primitives ---
fn sha256_digest(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h = [
        0x6a09e667u32, 0xbb67ae85u32, 0x3c6ef372u32, 0xa54ff53au32,
        0x510e527fu32, 0x9b05688cu32, 0x1f83d9abu32, 0x5be0cd19u32,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
        }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }

        let mut a = h[0]; let mut b = h[1]; let mut c = h[2]; let mut d = h[3];
        let mut e = h[4]; let mut f = h[5]; let mut g = h[6]; let mut h_val = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h_val.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h_val = g; g = f; f = e;
            e = d.wrapping_add(temp1);
            d = c; c = b; b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(h_val);
    }

    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i*4..(i+1)*4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let hash = sha256_digest(key);
        k[..32].copy_from_slice(&hash);
    } else {
        k[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0u8; 64];
    let mut i_key_pad = [0u8; 64];
    for i in 0..64 {
        o_key_pad[i] = k[i] ^ 0x5c;
        i_key_pad[i] = k[i] ^ 0x36;
    }

    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&i_key_pad);
    inner.extend_from_slice(data);
    let inner_hash = sha256_digest(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&o_key_pad);
    outer.extend_from_slice(&inner_hash);
    sha256_digest(&outer)
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut salt_extended = Vec::with_capacity(salt.len() + 4);
    salt_extended.extend_from_slice(salt);
    salt_extended.extend_from_slice(&1u32.to_be_bytes());

    let mut u = hmac_sha256(password, &salt_extended);
    let mut result = u;

    for _ in 1..rounds {
        u = hmac_sha256(password, &u);
        for i in 0..32 {
            result[i] ^= u[i];
        }
    }
    result
}

// --- AES-256 Core & Galois/Counter Mode (GCM) ---
const AES_SBOX: [u8; 256] = [
    0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
    0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
    0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
    0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
    0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
    0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
    0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
    0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
    0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
    0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
    0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5e,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
    0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
    0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
    0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
    0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
    0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

struct Aes256 {
    round_keys: [u32; 60],
}

impl Aes256 {
    fn new(key: &[u8; 32]) -> Self {
        let mut w = [0u32; 60];
        for i in 0..8 {
            w[i] = u32::from_be_bytes([key[i*4], key[i*4+1], key[i*4+2], key[i*4+3]]);
        }
        for i in 8..60 {
            let mut temp = w[i - 1];
            if i % 8 == 0 {
                let rot = temp.rotate_left(8);
                let b = rot.to_be_bytes();
                let sub = u32::from_be_bytes([
                    AES_SBOX[b[0] as usize],
                    AES_SBOX[b[1] as usize],
                    AES_SBOX[b[2] as usize],
                    AES_SBOX[b[3] as usize],
                ]);
                temp = sub ^ ((RCON[(i / 8) - 1] as u32) << 24);
            } else if i % 8 == 4 {
                let b = temp.to_be_bytes();
                temp = u32::from_be_bytes([
                    AES_SBOX[b[0] as usize],
                    AES_SBOX[b[1] as usize],
                    AES_SBOX[b[2] as usize],
                    AES_SBOX[b[3] as usize],
                ]);
            }
            w[i] = w[i - 8] ^ temp;
        }
        Self { round_keys: w }
    }

    fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut state = [0u8; 16];
        for i in 0..4 {
            let k = self.round_keys[i].to_be_bytes();
            state[i*4] = input[i*4] ^ k[0];
            state[i*4+1] = input[i*4+1] ^ k[1];
            state[i*4+2] = input[i*4+2] ^ k[2];
            state[i*4+3] = input[i*4+3] ^ k[3];
        }

        for round in 1..14 {
            for b in state.iter_mut() {
                *b = AES_SBOX[*b as usize];
            }
            // ShiftRows
            let t1 = state[1]; state[1] = state[5]; state[5] = state[9]; state[9] = state[13]; state[13] = t1;
            let t2 = state[2]; let t6 = state[6]; state[2] = state[10]; state[6] = state[14]; state[10] = t2; state[14] = t6;
            let t3 = state[15]; state[15] = state[11]; state[11] = state[7]; state[7] = state[3]; state[3] = t3;

            // MixColumns
            for col in 0..4 {
                let idx = col * 4;
                let a = state[idx];
                let b = state[idx + 1];
                let c = state[idx + 2];
                let d = state[idx + 3];
                let gmul2 = |x: u8| (x << 1) ^ (if (x & 0x80) != 0 { 0x1b } else { 0 });
                let gmul3 = |x: u8| gmul2(x) ^ x;
                state[idx]     = gmul2(a) ^ gmul3(b) ^ c ^ d;
                state[idx + 1] = a ^ gmul2(b) ^ gmul3(c) ^ d;
                state[idx + 2] = a ^ b ^ gmul2(c) ^ gmul3(d);
                state[idx + 3] = gmul3(a) ^ b ^ c ^ gmul2(d);
            }

            // AddRoundKey
            for col in 0..4 {
                let k = self.round_keys[round * 4 + col].to_be_bytes();
                state[col*4]     ^= k[0];
                state[col*4 + 1] ^= k[1];
                state[col*4 + 2] ^= k[2];
                state[col*4 + 3] ^= k[3];
            }
        }

        // Final Round 14 (no MixColumns)
        for b in state.iter_mut() {
            *b = AES_SBOX[*b as usize];
        }
        let t1 = state[1]; state[1] = state[5]; state[5] = state[9]; state[9] = state[13]; state[13] = t1;
        let t2 = state[2]; let t6 = state[6]; state[2] = state[10]; state[6] = state[14]; state[10] = t2; state[14] = t6;
        let t3 = state[15]; state[15] = state[11]; state[11] = state[7]; state[7] = state[3]; state[3] = t3;

        for col in 0..4 {
            let k = self.round_keys[14 * 4 + col].to_be_bytes();
            state[col*4]     ^= k[0];
            state[col*4 + 1] ^= k[1];
            state[col*4 + 2] ^= k[2];
            state[col*4 + 3] ^= k[3];
        }

        state
    }
}

fn ghash_multiply(x: &mut [u8; 16], y: &[u8; 16]) {
    let mut z = [0u8; 16];
    let mut v = *y;

    for i in 0..128 {
        let bit = (x[i / 8] >> (7 - (i % 8))) & 1;
        if bit == 1 {
            for k in 0..16 {
                z[k] ^= v[k];
            }
        }
        let lsb = v[15] & 1;
        let mut carry = 0u8;
        for b in v.iter_mut() {
            let next_carry = *b & 1;
            *b = (*b >> 1) | (carry << 7);
            carry = next_carry;
        }
        if lsb == 1 {
            v[0] ^= 0xe1; // Réduction polynomiale GF(2^128)
        }
    }
    *x = z;
}

pub fn aes_256_gcm_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    plaintext: &[u8],
    aad: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let cipher = Aes256::new(key);
    let h = cipher.encrypt_block(&[0u8; 16]);

    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;

    let tag_mask = cipher.encrypt_block(&j0);

    let mut ciphertext = vec![0u8; plaintext.len()];
    let mut counter = 2u32;

    for (chunk_idx, chunk) in plaintext.chunks(16).enumerate() {
        let mut cb = [0u8; 16];
        cb[..12].copy_from_slice(nonce);
        cb[12..16].copy_from_slice(&counter.to_be_bytes());
        let keystream = cipher.encrypt_block(&cb);
        let dst_offset = chunk_idx * 16;
        for (i, &b) in chunk.iter().enumerate() {
            ciphertext[dst_offset + i] = b ^ keystream[i];
        }
        counter = counter.wrapping_add(1);
    }

    let mut ghash = [0u8; 16];
    for chunk in aad.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        for i in 0..16 { ghash[i] ^= block[i]; }
        ghash_multiply(&mut ghash, &h);
    }
    for chunk in ciphertext.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        for i in 0..16 { ghash[i] ^= block[i]; }
        ghash_multiply(&mut ghash, &h);
    }

    let mut len_block = [0u8; 16];
    len_block[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    len_block[8..16].copy_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
    for i in 0..16 { ghash[i] ^= len_block[i]; }
    ghash_multiply(&mut ghash, &h);

    let mut tag = [0u8; 16];
    for i in 0..16 {
        tag[i] = ghash[i] ^ tag_mask[i];
    }

    (ciphertext, tag)
}

pub fn aes_256_gcm_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    ciphertext: &[u8],
    aad: &[u8],
    expected_tag: &[u8; 16],
) -> Result<Vec<u8>, String> {
    let cipher = Aes256::new(key);
    let h = cipher.encrypt_block(&[0u8; 16]);

    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;

    let tag_mask = cipher.encrypt_block(&j0);

    let mut ghash = [0u8; 16];
    for chunk in aad.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        for i in 0..16 { ghash[i] ^= block[i]; }
        ghash_multiply(&mut ghash, &h);
    }
    for chunk in ciphertext.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        for i in 0..16 { ghash[i] ^= block[i]; }
        ghash_multiply(&mut ghash, &h);
    }

    let mut len_block = [0u8; 16];
    len_block[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    len_block[8..16].copy_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
    for i in 0..16 { ghash[i] ^= len_block[i]; }
    ghash_multiply(&mut ghash, &h);

    let mut calc_tag = [0u8; 16];
    for i in 0..16 {
        calc_tag[i] = ghash[i] ^ tag_mask[i];
    }

    // Comparaison en temps constant pour éviter les attaques temporelles
    let mut diff = 0u8;
    for i in 0..16 {
        diff |= calc_tag[i] ^ expected_tag[i];
    }
    if diff != 0 {
        return Err("Échec d'authentification : mot de passe incorrect ou coffre corrompu.".to_string());
    }

    let mut plaintext = vec![0u8; ciphertext.len()];
    let mut counter = 2u32;
    for (chunk_idx, chunk) in ciphertext.chunks(16).enumerate() {
        let mut cb = [0u8; 16];
        cb[..12].copy_from_slice(nonce);
        cb[12..16].copy_from_slice(&counter.to_be_bytes());
        let keystream = cipher.encrypt_block(&cb);
        let dst_offset = chunk_idx * 16;
        for (i, &b) in chunk.iter().enumerate() {
            plaintext[dst_offset + i] = b ^ keystream[i];
        }
        counter = counter.wrapping_add(1);
    }

    Ok(plaintext)
}

/// Collecte l'intégralité du profil utilisateur actif dans un package structuré
pub fn bundle_current_user_profile(profile_name: &str) -> UserProfilePackage {
    migrate_env_file_if_needed();
    let env_map = {
        let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
        load_vault_map()
    };

    let macros = load_macros();
    let key_remaps = crate::keyboard_hook::load_custom_key_remaps();

    let eye_calib = std::fs::read_to_string(PathBuf::from("models").join("eyetracking").join("calibration.json")).ok();
    let voice_sample = std::fs::read(PathBuf::from("models").join("voice_reference.wav")).ok()
        .or_else(|| std::fs::read("models/speaker.wav").ok())
        .map(|bytes| crate::ocr::base64_encode(&bytes));

    let knx_aliases = crate::home_automation::get_knx_aliases();
    let saved_workspaces = load_saved_workspaces();

    UserProfilePackage {
        profile_name: profile_name.to_string(),
        created_at: crate::current_time_str(),
        env_vars: env_map,
        macros,
        key_remaps,
        eye_calibration_json: eye_calib,
        voice_sample_wav_b64: voice_sample,
        knx_aliases,
        saved_workspaces,
    }
}

/// Exporte et chiffre un profil complet en AES-256-GCM (.vault)
pub fn export_profile_to_vault_file(package: &UserProfilePackage, password: &str, dest_path: &Path) -> Result<(), String> {
    let json_bytes = serde_json::to_vec(package).map_err(|e| format!("Erreur sérialisation profil: {e}"))?;

    // Génération pseudo-aléatoire du sel (16 octets) et du nonce (12 octets)
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    for i in 0..16 {
        salt[i] = ((seed >> (i * 7)) ^ (seed.wrapping_mul(1664525) >> (i * 3))) as u8;
    }
    for i in 0..12 {
        nonce[i] = ((seed >> (i * 9 + 5)) ^ 0xA5) as u8;
    }

    let key = pbkdf2_sha256(password.as_bytes(), &salt, PBKDF2_ROUNDS);
    let (ciphertext, tag) = aes_256_gcm_encrypt(&key, &nonce, &json_bytes, VAULT_MAGIC);

    let mut file_payload = Vec::with_capacity(8 + 1 + 16 + 12 + 16 + ciphertext.len());
    file_payload.extend_from_slice(VAULT_MAGIC);
    file_payload.push(VAULT_VERSION);
    file_payload.extend_from_slice(&salt);
    file_payload.extend_from_slice(&nonce);
    file_payload.extend_from_slice(&tag);
    file_payload.extend_from_slice(&ciphertext);

    if let Some(parent) = dest_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(dest_path, file_payload).map_err(|e| format!("Échec d'écriture du fichier coffre: {e}"))
}

/// Déchiffre et charge un profil complet depuis un fichier (.vault)
pub fn import_profile_from_vault_file(src_path: &Path, password: &str) -> Result<UserProfilePackage, String> {
    let data = std::fs::read(src_path).map_err(|e| format!("Impossible de lire le fichier: {e}"))?;
    if data.len() < 8 + 1 + 16 + 12 + 16 {
        return Err("Format de fichier coffre invalide ou tronqué.".to_string());
    }
    if &data[0..8] != VAULT_MAGIC {
        return Err("Ce fichier n'est pas un profil chiffré Libertide (.vault).".to_string());
    }

    let salt: [u8; 16] = data[9..25].try_into().unwrap();
    let nonce: [u8; 12] = data[25..37].try_into().unwrap();
    let tag: [u8; 16] = data[37..53].try_into().unwrap();
    let ciphertext = &data[53..];

    let key = pbkdf2_sha256(password.as_bytes(), &salt, PBKDF2_ROUNDS);
    let plaintext = aes_256_gcm_decrypt(&key, &nonce, ciphertext, VAULT_MAGIC, &tag)?;

    serde_json::from_slice::<UserProfilePackage>(&plaintext)
        .map_err(|e| format!("Erreur d'analyse du profil déchiffré: {e}"))
}

/// Applique directement un profil déchiffré sur le système actif
pub fn apply_imported_user_profile(profile: &UserProfilePackage) -> Result<(), String> {
    println!("[Vault] Application du profil importé : \"{}\"...", profile.profile_name);

    // 1. Sauvegarde des variables dans le profil sécurisé et le trousseau
    for (k, v) in &profile.env_vars {
        std::env::set_var(k, v);
        let _ = write_env_var_to_file(".env", k, v);
        let _ = store_in_keyring(k, v);
    }

    // 2. Macros
    if !profile.macros.is_empty() {
        let _ = save_macros(&profile.macros);
    }

    // 3. Remappages clavier
    if !profile.key_remaps.is_empty() {
        let _ = crate::keyboard_hook::save_custom_key_remaps(&profile.key_remaps);
    }

    // 4. Calibration oculaire
    if let Some(ref cal_json) = profile.eye_calibration_json {
        let dest = PathBuf::from("models").join("eyetracking").join("calibration.json");
        if let Some(p) = dest.parent() { let _ = std::fs::create_dir_all(p); }
        let _ = std::fs::write(dest, cal_json);
    }

    // 5. Échantillon de voix de référence
    if let Some(ref b64_wav) = profile.voice_sample_wav_b64 {
        if let Ok(wav_bytes) = base64_decode_simple(b64_wav) {
            let dest = PathBuf::from("models").join("voice_reference.wav");
            if let Some(p) = dest.parent() { let _ = std::fs::create_dir_all(p); }
            let _ = std::fs::write(dest, wav_bytes);
        }
    }

    // 6. Alias KNX
    if !profile.knx_aliases.is_empty() {
        let _ = crate::home_automation::save_knx_aliases(&profile.knx_aliases);
    }

    // 7. Espaces de travail
    if !profile.saved_workspaces.is_empty() {
        let _ = save_all_workspaces_to_disk(&profile.saved_workspaces);
    }

    println!("[Vault] Profil \"{}\" appliqué avec succès !", profile.profile_name);
    Ok(())
}

/// Analyse les clés USB et disques amovibles connectés pour détecter les fichiers de profil (.vault)
pub fn scan_removable_drives_for_vaults() -> Vec<PathBuf> {
    let mut vaults = Vec::new();

    #[cfg(windows)]
    {
        extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(lpRootPathName: *const u16) -> u32;
        }
        const DRIVE_REMOVABLE: u32 = 2;
        let drives_mask = unsafe { GetLogicalDrives() };
        for i in 0..26 {
            if (drives_mask & (1 << i)) != 0 {
                let drive_letter = (b'A' + i as u8) as char;
                let root_str = format!("{}:\\\0", drive_letter);
                let wide: Vec<u16> = root_str.encode_utf16().collect();
                let dtype = unsafe { GetDriveTypeW(wide.as_ptr()) };
                if dtype == DRIVE_REMOVABLE {
                    let drive_path = PathBuf::from(format!("{}:\\", drive_letter));
                    scan_directory_for_vaults(&drive_path, &mut vaults);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        scan_directory_for_vaults(&PathBuf::from("/Volumes"), &mut vaults);
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        scan_directory_for_vaults(&PathBuf::from("/media"), &mut vaults);
        if let Ok(user) = std::env::var("USER") {
            scan_directory_for_vaults(&PathBuf::from(format!("/run/media/{user}")), &mut vaults);
        }
        scan_directory_for_vaults(&PathBuf::from("/mnt"), &mut vaults);
    }

    // Recherche additionnelle dans le dossier Téléchargements et Documents locaux
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let dl = PathBuf::from(&home).join("Downloads");
        scan_directory_for_vaults(&dl, &mut vaults);
        let docs = PathBuf::from(&home).join("Documents");
        scan_directory_for_vaults(&docs, &mut vaults);
    }

    vaults
}

fn scan_directory_for_vaults(dir: &Path, found: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if ext == "vault" || ext == "libertide" {
                    found.push(p);
                }
            } else if p.is_dir() {
                // Scan du premier niveau de sous-dossier (ex: /Volumes/USB_KEY/Libertide/)
                if let Ok(sub_entries) = std::fs::read_dir(&p) {
                    for sub_entry in sub_entries.flatten() {
                        let sp = sub_entry.path();
                        if sp.is_file() {
                            let ext = sp.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                            if ext == "vault" || ext == "libertide" {
                                found.push(sp);
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn base64_decode_simple(input: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut val = 0u32;
    let mut bits = 0i32;
    for byte in input.bytes() {
        let d = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => continue,
        };
        val = (val << 6) | (d as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push(((val >> bits) & 0xFF) as u8);
        }
    }
    Ok(buf)
}
#[cfg(target_os = "macos")]
pub fn pick_file_dialog() -> Option<PathBuf> {
    let script = "POSIX path of (choose file with prompt \"Sélectionner un fichier ou une image\")";
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    if out.status.success() {
        let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path_str.is_empty() {
            let p = PathBuf::from(path_str);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn pick_file_dialog() -> Option<PathBuf> {
    if let Ok(out) = std::process::Command::new("zenity")
        .args(["--file-selection", "--title=Sélectionner un fichier ou une image"])
        .output()
    {
        if out.status.success() {
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path_str.is_empty() {
                let p = PathBuf::from(path_str);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
pub fn pick_folder_dialog() -> Option<PathBuf> {
    let script = "POSIX path of (choose folder with prompt \"Sélectionner un dossier de code ou de recherche\")";
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    if out.status.success() {
        let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path_str.is_empty() {
            let p = PathBuf::from(path_str);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn pick_folder_dialog() -> Option<PathBuf> {
    if let Ok(out) = std::process::Command::new("zenity")
        .args(["--file-selection", "--directory", "--title=Sélectionner un dossier de code ou de recherche"])
        .output()
    {
        if out.status.success() {
            let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path_str.is_empty() {
                let p = PathBuf::from(path_str);
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Extrait le texte d'un fichier PDF (documents vectoriels, attestations CPAM, France Travail, factures)
#[cfg(windows)]
pub fn read_pdf_text(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let path_str = path.to_string_lossy().to_string();

    // 1. Essai ultra-rapide avec pdftotext si présent dans le PATH
    if let Ok(out) = std::process::Command::new("pdftotext")
        .args(["-layout", "-enc", "UTF-8", &path_str, "-"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if s.len() > 10 {
                return Some(s);
            }
        }
    }

    // 2. Décompression native des flux /FlateDecode PDF via PowerShell et .NET DeflateStream
    let ps_script = r#"
$p = if ($args[0]) { $args[0] } else { [Console]::In.ReadLine() }
$ErrorActionPreference = 'SilentlyContinue'
if (-not (Test-Path -LiteralPath $p)) { exit 1 }
$bytes = [System.IO.File]::ReadAllBytes($p)
$latin1 = [System.Text.Encoding]::GetEncoding(28591)
$raw = $latin1.GetString($bytes)
$sb = New-Object System.Text.StringBuilder

$pos = 0
while (($sIdx = $raw.IndexOf('stream', $pos)) -ge 0) {
    $start = $sIdx + 6
    if ($start -lt $bytes.Length -and $bytes[$start] -eq 13) { $start++ }
    if ($start -lt $bytes.Length -and $bytes[$start] -eq 10) { $start++ }
    $eIdx = $raw.IndexOf('endstream', $start)
    if ($eIdx -lt 0) { break }
    $len = $eIdx - $start
    while ($len -gt 0 -and ($bytes[$start + $len - 1] -eq 10 -or $bytes[$start + $len - 1] -eq 13)) { $len-- }
    if ($len -gt 0) {
        $sBytes = New-Object byte[] $len
        [System.Array]::Copy($bytes, $start, $sBytes, 0, $len)
        $text = $null
        if ($len -gt 2 -and $sBytes[0] -eq 120) {
            try {
                $ms = New-Object System.IO.MemoryStream($sBytes, 2, $len - 2)
                $ds = New-Object System.IO.Compression.DeflateStream($ms, [System.IO.Compression.CompressionMode]::Decompress)
                $outMs = New-Object System.IO.MemoryStream
                $ds.CopyTo($outMs)
                $text = $latin1.GetString($outMs.ToArray())
            } catch {}
        } else {
            $text = $latin1.GetString($sBytes)
        }
        if ($text -and ($text.Contains('BT') -or $text.Contains('Tj') -or $text.Contains('TJ'))) {
            $mList = [regex]::Matches($text, '(?s)\((?:[^()\\]|\\.)*\)\s*(?:Tj|\'')|\[(.*?)\]\s*TJ|<([0-9a-fA-F\s]+)>\s*(?:Tj|TJ)')
            foreach ($m in $mList) {
                if ($m.Groups[1].Success) {
                    $subs = [regex]::Matches($m.Groups[1].Value, '\((?:[^()\\]|\\.)*\)')
                    foreach ($sm in $subs) {
                        $v = $sm.Value
                        $v = $v.Substring(1, $v.Length - 2)
                        $v = [regex]::Replace($v, '\\([0-7]{1,3})', { param($o) [char][Convert]::ToInt32($o.Groups[1].Value, 8) })
                        $v = $v.Replace('\(', '(').Replace('\)', ')').Replace('\\', '\').Replace('\n', ' ').Replace('\r', '').Replace('\t', ' ')
                        [void]$sb.Append($v)
                    }
                    [void]$sb.Append(' ')
                } elseif ($m.Groups[2].Success) {
                    $h = $m.Groups[2].Value -replace '\s',''
                    if ($h.Length -ge 4 -and ($h.Length % 4 -eq 0) -and ($h.StartsWith('FEFF') -or $h.StartsWith('00'))) {
                        for ($k=0; $k -lt $h.Length; $k+=4) {
                            $code = [Convert]::ToUInt16($h.Substring($k, 4), 16)
                            if ($code -ne 0xFEFF) { [void]$sb.Append([char]$code) }
                        }
                        [void]$sb.Append(' ')
                    } elseif ($h.Length -ge 2 -and ($h.Length % 2 -eq 0)) {
                        for ($k=0; $k -lt $h.Length; $k+=2) {
                            [void]$sb.Append([char][Convert]::ToByte($h.Substring($k, 2), 16))
                        }
                        [void]$sb.Append(' ')
                    }
                } else {
                    $v = $m.Value
                    $ep = $v.LastIndexOf(')')
                    if ($ep -gt 0) {
                        $v = $v.Substring(1, $ep - 1)
                        $v = [regex]::Replace($v, '\\([0-7]{1,3})', { param($o) [char][Convert]::ToInt32($o.Groups[1].Value, 8) })
                        $v = $v.Replace('\(', '(').Replace('\)', ')').Replace('\\', '\').Replace('\n', ' ').Replace('\r', '').Replace('\t', ' ')
                        [void]$sb.Append($v)
                        [void]$sb.Append(' ')
                    }
                }
            }
            [void]$sb.AppendLine()
        }
    }
    $pos = $eIdx + 9
}
$res = $sb.ToString().Trim()
if ($res.Length -gt 10) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $res
    exit 0
}
if (Get-Command python -ErrorAction SilentlyContinue) {
    try {
        $pyCmd = "import pypdf, sys; r=pypdf.PdfReader(sys.argv[1]); print('\n'.join(p.extract_text() or '' for p in r.pages))"
        $pyRes = & python -c $pyCmd $p
        if ($pyRes -and $pyRes.Trim().Length -gt 10) {
            [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
            Write-Output $pyRes.Trim()
            exit 0
        }
    } catch {}
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_script, &path_str])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.len() > 10 {
            return Some(s);
        }
    }
    None
}

#[cfg(target_os = "macos")]
pub fn read_pdf_text(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let path_str = path.to_string_lossy();
    let script = format!(
        "ObjC.import('PDFKit'); var url = $.NSURL.fileURLWithPath('{}'); var doc = $.PDFDocument.alloc.initWithURL(url); doc ? doc.string.js : '';",
        path_str.replace('\'', "\\'")
    );
    let out = std::process::Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !s.is_empty() { Some(s) } else { None }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn read_pdf_text(path: &Path) -> Option<String> {
    let out = std::process::Command::new("pdftotext").args(["-layout", "-enc", "UTF-8"]).arg(path).arg("-").output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !s.is_empty() { Some(s) } else { None }
}

/// Charge la liste des macros enregistrées ('raccourci' => 'texte complet') en fusionnant .env et macros.json
pub fn load_macros() -> Vec<(String, String)> {
    let path = find_macros_file();
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(list) = serde_json::from_str::<Vec<(String, String)>>(&content) {
            return list;
        }
        if let Ok(map) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&content) {
            return map.into_iter().collect();
        }
    }

    // Lecture de macros par défaut configurées dans le fichier .env (DEFAULT_MACROS ou MACROS)
    if let Ok(env_macros) = std::env::var("DEFAULT_MACROS")
        .or_else(|_| read_env_var_from_file(".env", "DEFAULT_MACROS").ok_or(()))
        .or_else(|_| std::env::var("MACROS"))
        .or_else(|_| read_env_var_from_file(".env", "MACROS").ok_or(()))
    {
        if let Ok(list) = serde_json::from_str::<Vec<(String, String)>>(&env_macros) {
            return list;
        }
        if let Ok(map) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&env_macros) {
            return map.into_iter().collect();
        }
    }

    vec![
        ("actu".to_string(), "Donne les actualités et titres majeurs du jour sous forme de synthèse concise.".to_string()),
        ("colis".to_string(), "Vérifie le statut de ma commande ou le suivi de livraison à l'écran.".to_string()),
        ("aide".to_string(), "Explique clairement ce qui est affiché à l'écran et guide-moi sur les actions possibles.".to_string()),
        ("resume".to_string(), "Fais un résumé clair et accessible de la page ou du document actif.".to_string()),
        ("meteo".to_string(), "Donne la météo actuelle et les prévisions de la journée.".to_string()),
        ("panier".to_string(), "Consulte mon panier d'achat et présente les articles avant toute validation.".to_string()),
    ]
}

/// Enregistre les macros dans macros.json
pub fn save_macros(macros: &[(String, String)]) -> std::io::Result<()> {
    let path = find_macros_file();
    let json = serde_json::to_string_pretty(macros).unwrap_or_default();
    std::fs::write(path, json)
}

/// Déploie un raccourci de macro en son texte complet si une correspondance existe
pub fn expand_macro_text(input: &str, macros: &[(String, String)]) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return input.to_string();
    }
    for (shortcut, expansion) in macros {
        let sc = shortcut.trim();
        if sc.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case(sc)
            || (trimmed.starts_with('!') && trimmed[1..].trim().eq_ignore_ascii_case(sc))
            || (trimmed.starts_with('/') && trimmed[1..].trim().eq_ignore_ascii_case(sc))
            || (trimmed.starts_with('#') && trimmed[1..].trim().eq_ignore_ascii_case(sc))
        {
            return expansion.clone();
        }
    }
    input.to_string()
}

/// Lit une variable d'environnement depuis le profil sécurisé chiffré (profile.vault).
pub fn read_env_var_from_file(_file_path: &str, key: &str) -> Option<String> {
    migrate_env_file_if_needed();
    let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let map = load_vault_map();
    map.get(key.trim()).cloned().filter(|v| !v.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_expand_macro_only_when_exact() {
        let macros = vec![("actu".to_string(), "Donne les actualités.".to_string())];
        assert_eq!(expand_macro_text("actu", &macros), "Donne les actualités.");
        assert_eq!(expand_macro_text("!actu", &macros), "Donne les actualités.");
        assert_eq!(expand_macro_text("/actu", &macros), "Donne les actualités.");
        assert_eq!(expand_macro_text("#actu", &macros), "Donne les actualités.");

        // Pas d'expansion si du texte supplémentaire est présent
        assert_eq!(expand_macro_text("actu du jour", &macros), "actu du jour");
        assert_eq!(expand_macro_text("!actu de demain", &macros), "!actu de demain");
    }
}

/// Collecte et met en cache l'ensemble des exécutables disponibles dans le PATH et le système
pub fn get_available_applications() -> &'static [String] {
    static APPS: OnceLock<Vec<String>> = OnceLock::new();
    APPS.get_or_init(|| {
        let mut apps = Vec::new();
        let mut seen = std::collections::HashSet::new();

        // Applications système et utilitaires courants indispensables
        let builtins = [
            "calc", "notepad", "chrome", "firefox", "edge", "brave", "explorer",
            "cmd", "powershell", "wt", "code", "spotify", "discord", "vlc",
            "steam", "taskmgr", "settings", "mspaint", "terminal", "obs",
        ];
        for b in builtins {
            if seen.insert(b.to_lowercase()) {
                apps.push(b.to_string());
            }
        }

        #[cfg(windows)]
        {
            let dirs = get_system_search_dirs();
            for dir in dirs {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_file() {
                            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                                if ext.eq_ignore_ascii_case("exe")
                                    || ext.eq_ignore_ascii_case("cmd")
                                    || ext.eq_ignore_ascii_case("bat")
                                {
                                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                        let clean = stem.trim();
                                        let lower = clean.to_lowercase();
                                        if clean.len() >= 2
                                            && !clean.starts_with('.')
                                            && !clean.starts_with('_')
                                            && !lower.contains("uninstall")
                                            && !lower.starts_with("vcruntime")
                                            && !lower.starts_with("d3dcompiler")
                                            && seen.insert(lower)
                                        {
                                            apps.push(clean.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Découverte des raccourcis du menu Démarrer (.lnk)
            let mut start_menu_dirs = Vec::new();
            if let Ok(program_data) = std::env::var("ProgramData") {
                start_menu_dirs.push(PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs"));
            }
            if let Ok(app_data) = std::env::var("APPDATA") {
                start_menu_dirs.push(PathBuf::from(app_data).join(r"Microsoft\Windows\Start Menu\Programs"));
            }

            for start_dir in start_menu_dirs {
                if let Ok(entries) = std::fs::read_dir(&start_dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_file() {
                            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                                if ext.eq_ignore_ascii_case("lnk") {
                                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                        let clean = stem.trim();
                                        let lower = clean.to_lowercase();
                                        if clean.len() >= 2 && !lower.contains("uninstall") && seen.insert(lower) {
                                            apps.push(clean.to_string());
                                        }
                                    }
                                }
                            }
                        } else if path.is_dir() {
                            if let Ok(sub_entries) = std::fs::read_dir(&path) {
                                for sub in sub_entries.flatten() {
                                    let sub_p = sub.path();
                                    if let Some(ext) = sub_p.extension().and_then(|e| e.to_str()) {
                                        if ext.eq_ignore_ascii_case("lnk") {
                                            if let Some(stem) = sub_p.file_stem().and_then(|s| s.to_str()) {
                                                let clean = stem.trim();
                                                let lower = clean.to_lowercase();
                                                if clean.len() >= 2 && !lower.contains("uninstall") && seen.insert(lower) {
                                                    apps.push(clean.to_string());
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

        #[cfg(not(windows))]
        {
            if let Some(path_var) = std::env::var_os("PATH") {
                for dir in std::env::split_paths(&path_var) {
                    if let Ok(entries) = std::fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_file() {
                                if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                                    let clean = fname.trim();
                                    let lower = clean.to_lowercase();
                                    if clean.len() >= 2 && !clean.starts_with('.') && seen.insert(lower) {
                                        apps.push(clean.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        apps
    })
}

/// Recherche les suggestions d'applications correspondant au texte saisi avec distance de Damerau-Levenshtein
pub fn find_matching_applications(input: &str, limit: usize) -> Vec<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let lower_trimmed = trimmed.to_lowercase();
    let prefixes = ["ouvre ", "ouvrir ", "lance ", "lancer ", "open ", "run ", "demarre ", "démarre "];
    let mut query = lower_trimmed.as_str();
    for p in prefixes {
        if query.starts_with(p) {
            query = &query[p.len()..];
            break;
        }
    }
    let q = query.trim();
    if q.len() < 2 {
        return Vec::new();
    }

    let all_apps = get_available_applications();
    let mut scored: Vec<(f32, &String)> = Vec::new();

    for app in all_apps {
        let app_lower = app.to_lowercase();
        if app_lower == q {
            scored.push((1000.0, app));
        } else if app_lower.starts_with(q) {
            let score = 500.0 + (q.len() as f32 / app_lower.len() as f32) * 50.0;
            scored.push((score, app));
        } else if app_lower.contains(q) {
            let score = 300.0 + (q.len() as f32 / app_lower.len() as f32) * 30.0;
            scored.push((score, app));
        } else if q.len() >= 3 {
            let dist = crate::pattern::damerau_levenshtein_distance(q, &app_lower);
            let max_len = q.chars().count().max(app_lower.chars().count());
            let sim = 1.0 - (dist as f32 / max_len as f32);

            let prefix_sim = if app_lower.chars().count() > q.chars().count() {
                let prefix: String = app_lower.chars().take(q.chars().count()).collect();
                let p_dist = crate::pattern::damerau_levenshtein_distance(q, &prefix);
                1.0 - (p_dist as f32 / q.chars().count() as f32)
            } else {
                0.0
            };

            if sim >= 0.60 {
                let score = 200.0 * sim;
                scored.push((score, app));
            } else if prefix_sim >= 0.70 && q.len() >= 4 {
                let score = 150.0 * prefix_sim;
                scored.push((score, app));
            }
        }
    }

    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_, app) in scored {
        if seen.insert(app.to_lowercase()) {
            result.push(app.clone());
            if result.len() >= limit {
                break;
            }
        }
    }
    result
}

/// Enregistre une variable dans le profil sécurisé chiffré (profile.vault) sans écrire dans .env.
pub fn write_env_var_to_file(_file_path: &str, key: &str, value: &str) -> std::io::Result<()> {
    migrate_env_file_if_needed();
    let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load_vault_map();
    map.insert(key.trim().to_string(), value.trim().to_string());
    save_vault_map(&map).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    purge_env_file_if_exists();
    Ok(())
}

/// Supprime une variable du profil sécurisé chiffré (profile.vault).
pub fn remove_env_var_from_file(_file_path: &str, key: &str) -> std::io::Result<()> {
    migrate_env_file_if_needed();
    let _guard = vault_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load_vault_map();
    map.remove(key.trim());
    save_vault_map(&map).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    purge_env_file_if_exists();
    Ok(())
}

#[cfg(windows)]
pub fn open_path_with_default_app(path: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    let trimmed = path.trim();

    // Gestion directe des URIs Windows (ex: ms-settings:sound) sans invite de commande
    if trimmed.starts_with("ms-settings:") {
        let explorer_path = r"C:\Windows\explorer.exe";
        let status = std::process::Command::new(explorer_path)
            .arg(trimmed)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Erreur lors du lancement de explorer.exe : {e}"))?;
        return if status.success() { Ok(()) } else { Err("Code retour non nul".into()) };
    }

    let resolved = if p.exists() {
        p.to_path_buf()
    } else if let Some((found, _)) = find_file_in_workspace(path) {
        std::path::PathBuf::from(found)
    } else {
        std::path::PathBuf::from(path)
    };

    let target_str = resolved.to_string_lossy().to_string();
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", "", &target_str])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Erreur lors de l'ouverture du fichier : {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("Code de retour non nul lors de l'ouverture de '{target_str}'"))
    }
}

#[cfg(target_os = "macos")]
pub fn open_path_with_default_app(path: &str) -> Result<(), String> {
    let status = std::process::Command::new("open")
        .arg(path)
        .status()
        .map_err(|e| format!("Erreur lors de l'ouverture du fichier : {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Code de retour non nul pour open '{path}'"))
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn open_path_with_default_app(path: &str) -> Result<(), String> {
    let status = std::process::Command::new("xdg-open")
        .arg(path)
        .status()
        .map_err(|e| format!("Erreur lors de l'ouverture du fichier : {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Code de retour non nul pour xdg-open '{path}'"))
    }
}

/// Crée un fichier texte temporaire contenant le texte fourni.
pub fn create_temp_note_file(content: &str) -> std::io::Result<PathBuf> {
    let temp_dir = std::env::temp_dir();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let temp_path = temp_dir.join(format!("note_{timestamp}.txt"));
    std::fs::write(&temp_path, content)?;
    Ok(temp_path)
}

/// Cherche un fichier cible dans le projet ou le répertoire courant (avec repli récursif).
pub fn find_file_in_workspace(target: &str) -> Option<(String, String)> {
    let t_trim = target.trim();
    if t_trim.is_empty() {
        return None;
    }

    let t_path = Path::new(t_trim);
    if t_path.is_file() {
        if let Ok(s) = std::fs::read_to_string(t_path) {
            let trim = s.trim();
            if !trim.is_empty() {
                return Some((t_path.display().to_string(), s));
            }
        }
    }

    let src_path = PathBuf::from("src").join(t_trim);
    if src_path.is_file() {
        if let Ok(s) = std::fs::read_to_string(&src_path) {
            let trim = s.trim();
            if !trim.is_empty() {
                return Some((src_path.display().to_string(), s));
            }
        }
    }

    let target_file_name = t_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(t_trim)
        .to_lowercase();

    let current_dir = std::env::current_dir().ok()?;
    let mut stack = vec![(current_dir, 0usize)];

    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if dir_name.starts_with('.') || dir_name == "target" || dir_name == "node_modules" {
                    continue;
                }
                stack.push((path, depth + 1));
            } else if path.is_file() {
                let is_match = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_lowercase() == target_file_name)
                    .unwrap_or(false);

                if is_match {
                    if let Ok(s) = std::fs::read_to_string(&path) {
                        let trim = s.trim();
                        if !trim.is_empty() {
                            return Some((path.display().to_string(), s));
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(windows)]
pub fn get_system_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }

    if let Ok(sysroot) = std::env::var("SystemRoot") {
        let p = PathBuf::from(&sysroot);
        dirs.push(p.join("System32"));
        dirs.push(p.clone());
        dirs.push(p.join("SysWOW64"));
    } else {
        dirs.push(PathBuf::from(r"C:\Windows\System32"));
        dirs.push(PathBuf::from(r"C:\Windows"));
    }

    if let Ok(localappdata) = std::env::var("LOCALAPPDATA") {
        dirs.push(PathBuf::from(localappdata).join(r"Microsoft\WindowsApps"));
    }

    dirs
}

#[cfg(windows)]
pub fn find_in_program_dirs(name: &str, extensions: &[String]) -> Option<PathBuf> {
    let mut base_dirs = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        base_dirs.push(PathBuf::from(pf));
    }
    if let Some(pfx86) = std::env::var_os("ProgramFiles(x86)") {
        base_dirs.push(PathBuf::from(pfx86));
    }
    if let Some(pfw64) = std::env::var_os("ProgramW6432") {
        base_dirs.push(PathBuf::from(pfw64));
    }
    if let Ok(localappdata) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(localappdata);
        base_dirs.push(p.join("Programs"));
        base_dirs.push(p);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata);
        base_dirs.push(p.join("Programs"));
        base_dirs.push(p);
    }

    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .to_lowercase();
    let no_spaces = stem.replace(' ', "").replace('-', "").replace('_', "");
    let mut clean_stems = vec![stem.clone()];
    if no_spaces != stem {
        clean_stems.push(no_spaces);
    }

    for base in &base_dirs {
        let entries = match std::fs::read_dir(base) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            for stem in &clean_stems {
                for ext in extensions {
                    let ext_clean = if ext.starts_with('.') { ext.clone() } else { format!(".{ext}") };
                    let candidate_file = path.join(format!("{stem}{ext_clean}"));
                    if candidate_file.is_file() {
                        return Some(candidate_file);
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let name_trimmed = name.trim();
    if name_trimmed.is_empty() {
        return None;
    }

    let pathext = std::env::var_os("PATHEXT").unwrap_or_else(|| std::ffi::OsString::from(".EXE;.CMD;.BAT;.COM"));
    let mut extensions: Vec<String> = pathext
        .to_str()
        .unwrap_or(".EXE;.CMD;.BAT;.COM")
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    if !extensions.iter().any(|e| e.eq_ignore_ascii_case(".exe")) {
        extensions.push(".EXE".to_string());
    }

    let dirs = get_system_search_dirs();
    let p = Path::new(name_trimmed);
    if p.is_absolute() && p.exists() {
        return Some(p.to_path_buf());
    }
    let has_ext = p.extension().is_some();
    for dir in &dirs {
        let direct = dir.join(name_trimmed);
        if direct.exists() {
            return Some(direct);
        }
        if !has_ext {
            for ext in &extensions {
                let ext_clean = if ext.starts_with('.') { ext.clone() } else { format!(".{ext}") };
                let full_candidate = dir.join(format!("{name_trimmed}{ext_clean}"));
                if full_candidate.exists() {
                    return Some(full_candidate);
                }
            }
        }
    }

    find_in_program_dirs(name_trimmed, &extensions)
}

#[cfg(not(windows))]
pub fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let name_trimmed = name.trim();
    if name_trimmed.is_empty() {
        return None;
    }
    let p = Path::new(name_trimmed);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name_trimmed);
        if candidate.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = candidate.metadata() {
                    if meta.permissions().mode() & 0o111 != 0 {
                        return Some(candidate);
                    }
                }
            }
            #[cfg(not(unix))]
            return Some(candidate);
        }
    }
    None
}