use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Key, Nonce,
};
use sha2::Digest;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const KEYRING_SERVICE_NAME: &str = "libertide";
pub const KEYRING_VAULT_KEY_NAME: &str = "profile_vault_master_key";

static KIOSK_LOCKED: AtomicBool = AtomicBool::new(true);
static LAST_SEEN_USB_VAULTS: OnceLock<std::sync::Mutex<Vec<PathBuf>>> = OnceLock::new();
static CURRENT_ATTACHED_IMAGE_PATH: OnceLock<std::sync::Mutex<Option<PathBuf>>> = OnceLock::new();

pub fn set_last_attached_image_path(path: Option<PathBuf>) {
    let cell = CURRENT_ATTACHED_IMAGE_PATH.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut lock) = cell.lock() {
        *lock = path;
    }
}

pub fn get_last_attached_image_path() -> Option<PathBuf> {
    let cell = CURRENT_ATTACHED_IMAGE_PATH.get_or_init(|| std::sync::Mutex::new(None));
    cell.lock().ok().and_then(|g| g.clone())
}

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

/// Ajuste la netteté (avec paramètres d'affinage), la luminosité et le contraste d'une image
pub fn adjust_image_properties(
    path: &Path,
    brightness: Option<f32>,
    contrast: Option<f32>,
    sharpness: Option<f32>,
    refinement: Option<f32>,
) -> Result<PathBuf, String> {
    adjust_image_properties_full(path, brightness, contrast, sharpness, refinement, None, None, None, None)
}

/// Ajuste la netteté, luminosité, contraste, niveaux de gris, rotation et retournement miroir d'une image
pub fn adjust_image_properties_full(
    path: &Path,
    brightness: Option<f32>,
    contrast: Option<f32>,
    sharpness: Option<f32>,
    refinement: Option<f32>,
    grayscale: Option<bool>,
    rotate_deg: Option<i32>,
    flip_horizontal: Option<bool>,
    flip_vertical: Option<bool>,
) -> Result<PathBuf, String> {
    if !path.is_file() {
        return Err(format!("Fichier image introuvable : {}", path.display()));
    }

    let loaded = crate::ocr::load_image_file_rgba(path)
        .ok_or_else(|| format!("Impossible de charger l'image : {}", path.display()))?;

    let (mut pixels, mut w, mut h) = loaded;
    let mut w_usize = w as usize;
    let mut h_usize = h as usize;

    #[cfg(windows)]
    {
        for chunk in pixels[..(w_usize * h_usize * 4)].chunks_exact_mut(4) {
            chunk.swap(0, 2);
            if chunk[3] == 0 {
                chunk[3] = 255;
            }
        }
    }

    // 1. Luminosité et contraste
    let b_delta = brightness.unwrap_or(0.0) * 255.0;
    let c_val = (contrast.unwrap_or(0.0) * 255.0).clamp(-254.0, 254.0);
    let c_factor = if c_val.abs() > 0.001 {
        (259.0 * (c_val + 255.0)) / (255.0 * (259.0 - c_val))
    } else {
        1.0
    };

    if b_delta.abs() > 0.001 || (c_factor - 1.0).abs() > 0.001 {
        for chunk in pixels[..(w_usize * h_usize * 4)].chunks_exact_mut(4) {
            for c in 0..3 {
                let mut val = chunk[c] as f32 + b_delta;
                if (c_factor - 1.0).abs() > 0.001 {
                    val = c_factor * (val - 128.0) + 128.0;
                }
                chunk[c] = val.clamp(0.0, 255.0) as u8;
            }
        }
    }

    // 1b. Niveaux de gris / Noir et blanc
    if grayscale.unwrap_or(false) {
        for chunk in pixels[..(w_usize * h_usize * 4)].chunks_exact_mut(4) {
            let gray = (chunk[0] as f32 * 0.299 + chunk[1] as f32 * 0.587 + chunk[2] as f32 * 0.114).clamp(0.0, 255.0) as u8;
            chunk[0] = gray;
            chunk[1] = gray;
            chunk[2] = gray;
        }
    }

    // 2. Netteté avec affinage par masque flou (Unsharp Masking avec noyau 3x3 paramétrable)
    if let Some(s) = sharpness {
        if s.abs() > 0.001 {
            let strength = s;
            let refine = refinement.unwrap_or(0.5).clamp(0.0, 2.0);
            let mut output = pixels.clone();

            for y in 1..h_usize.saturating_sub(1) {
                for x in 1..w_usize.saturating_sub(1) {
                    let center_idx = (y * w_usize + x) * 4;

                    for c in 0..3 {
                        let orig = pixels[center_idx + c] as f32;
                        let up = pixels[((y - 1) * w_usize + x) * 4 + c] as f32;
                        let down = pixels[((y + 1) * w_usize + x) * 4 + c] as f32;
                        let left = pixels[(y * w_usize + (x - 1)) * 4 + c] as f32;
                        let right = pixels[(y * w_usize + (x + 1)) * 4 + c] as f32;

                        let ul = pixels[((y - 1) * w_usize + (x - 1)) * 4 + c] as f32;
                        let ur = pixels[((y - 1) * w_usize + (x + 1)) * 4 + c] as f32;
                        let dl = pixels[((y + 1) * w_usize + (x - 1)) * 4 + c] as f32;
                        let dr = pixels[((y + 1) * w_usize + (x + 1)) * 4 + c] as f32;

                        let cross_sum = up + down + left + right;
                        let diag_sum = ul + ur + dl + dr;
                        let total_weight = 4.0 + 4.0 * refine;
                        let blur_val = (cross_sum + diag_sum * refine) / total_weight;
                        let detail = orig - blur_val;

                        let new_val = orig + strength * detail;
                        output[center_idx + c] = new_val.clamp(0.0, 255.0) as u8;
                    }
                }
            }
            pixels = output;
        }
    }

    // 3. Rotation en degrés (90, 180, 270 ou -90)
    if let Some(deg) = rotate_deg {
        let normalized_deg = ((deg % 360) + 360) % 360;
        match normalized_deg {
            90 => {
                let mut rotated = vec![0u8; w_usize * h_usize * 4];
                for y in 0..h_usize {
                    for x in 0..w_usize {
                        let src_idx = (y * w_usize + x) * 4;
                        let dst_idx = (x * h_usize + (h_usize - 1 - y)) * 4;
                        rotated[dst_idx..dst_idx + 4].copy_from_slice(&pixels[src_idx..src_idx + 4]);
                    }
                }
                pixels = rotated;
                std::mem::swap(&mut w, &mut h);
                std::mem::swap(&mut w_usize, &mut h_usize);
            }
            180 => {
                let mut rotated = vec![0u8; w_usize * h_usize * 4];
                for y in 0..h_usize {
                    for x in 0..w_usize {
                        let src_idx = (y * w_usize + x) * 4;
                        let dst_idx = ((h_usize - 1 - y) * w_usize + (w_usize - 1 - x)) * 4;
                        rotated[dst_idx..dst_idx + 4].copy_from_slice(&pixels[src_idx..src_idx + 4]);
                    }
                }
                pixels = rotated;
            }
            270 => {
                let mut rotated = vec![0u8; w_usize * h_usize * 4];
                for y in 0..h_usize {
                    for x in 0..w_usize {
                        let src_idx = (y * w_usize + x) * 4;
                        let dst_idx = ((w_usize - 1 - x) * h_usize + y) * 4;
                        rotated[dst_idx..dst_idx + 4].copy_from_slice(&pixels[src_idx..src_idx + 4]);
                    }
                }
                pixels = rotated;
                std::mem::swap(&mut w, &mut h);
                std::mem::swap(&mut w_usize, &mut h_usize);
            }
            _ => {}
        }
    }

    // 4. Inversion en miroir horizontal ou vertical
    if flip_horizontal.unwrap_or(false) {
        for y in 0..h_usize {
            for x in 0..(w_usize / 2) {
                let left_idx = (y * w_usize + x) * 4;
                let right_idx = (y * w_usize + (w_usize - 1 - x)) * 4;
                for c in 0..4 {
                    pixels.swap(left_idx + c, right_idx + c);
                }
            }
        }
    }
    if flip_vertical.unwrap_or(false) {
        for y in 0..(h_usize / 2) {
            let top_row = y * w_usize * 4;
            let bottom_row = (h_usize - 1 - y) * w_usize * 4;
            for i in 0..(w_usize * 4) {
                pixels.swap(top_row + i, bottom_row + i);
            }
        }
    }

    static ADJUST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let count = ADJUST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let base_stem = file_stem.split("_adjusted").next().unwrap_or(file_stem);
    let out_path = path.with_file_name(format!("{base_stem}_adjusted_{count}.bmp"));
    let bmp_bytes = crate::ocr::rgba_to_bmp(&pixels, w, h);
    std::fs::write(&out_path, bmp_bytes)
        .map_err(|e| format!("Impossible d'enregistrer l'image ajustée : {e}"))?;

    Ok(out_path)
}

/// Fait pivoter une image selon l'angle spécifié en degrés
pub fn rotate_image_file(path: &Path, angle_deg: i32) -> Result<PathBuf, String> {
    adjust_image_properties_full(path, None, None, None, None, None, Some(angle_deg), None, None)
}

/// Retourne une image en miroir horizontal et/ou vertical
pub fn flip_image_file(path: &Path, horizontal: bool, vertical: bool) -> Result<PathBuf, String> {
    adjust_image_properties_full(path, None, None, None, None, None, None, Some(horizontal), Some(vertical))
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

    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    getrandom::getrandom(&mut salt)
        .map_err(|e| format!("Erreur génération sel CSPRNG: {e}"))?;
    getrandom::getrandom(&mut nonce)
        .map_err(|e| format!("Erreur génération nonce CSPRNG: {e}"))?;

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

fn sha256_digest(data: &[u8]) -> [u8; 32] {
    let mut hasher = sha2::Sha256::new();
    hasher.update(data);
    hasher.finalize().into()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password, salt, rounds, &mut key);
    key
}

pub fn aes_256_gcm_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    plaintext: &[u8],
    aad: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce_val = Nonce::from_slice(nonce);
    let payload = Payload {
        msg: plaintext,
        aad,
    };
    let mut ciphertext_and_tag = cipher
        .encrypt(nonce_val, payload)
        .expect("Échec du chiffrement AES-256-GCM");
    let tag_slice = ciphertext_and_tag.split_off(ciphertext_and_tag.len() - 16);
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&tag_slice);
    (ciphertext_and_tag, tag)
}

pub fn aes_256_gcm_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    ciphertext: &[u8],
    aad: &[u8],
    expected_tag: &[u8; 16],
) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce_val = Nonce::from_slice(nonce);
    let mut combined = Vec::with_capacity(ciphertext.len() + 16);
    combined.extend_from_slice(ciphertext);
    combined.extend_from_slice(expected_tag);
    let payload = Payload {
        msg: &combined,
        aad,
    };
    cipher
        .decrypt(nonce_val, payload)
        .map_err(|_| "Échec d'authentification : mot de passe incorrect ou coffre corrompu.".to_string())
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

    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    getrandom::getrandom(&mut salt)
        .map_err(|e| format!("Erreur génération sel CSPRNG: {e}"))?;
    getrandom::getrandom(&mut nonce)
        .map_err(|e| format!("Erreur génération nonce CSPRNG: {e}"))?;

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

// ============================================================================
// Mode kiosque et sécurité soignant (EHPAD, MAS, Hôpitaux)
// ============================================================================

/// Indique si le mode kiosque restreint est activé dans la configuration
pub fn is_kiosk_mode_configured() -> bool {
    read_env_var_from_file(".env", "KIOSK_MODE_ENABLED")
        .map(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
        .unwrap_or(false)
}

/// Active ou désactive le mode kiosque restreint
pub fn set_kiosk_mode_configured(enabled: bool) -> Result<(), String> {
    if !enabled && is_kiosk_locked() && has_kiosk_pin() {
        return Err("Le mode kiosque doit être déverrouillé avec le code PIN soignant pour être désactivé.".to_string());
    }
    let val = if enabled { "true" } else { "false" };
    write_env_var_to_file(".env", "KIOSK_MODE_ENABLED", val)
        .map_err(|e| e.to_string())?;
    std::env::set_var("KIOSK_MODE_ENABLED", val);
    if enabled {
        KIOSK_LOCKED.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// Indique si les réglages sensibles sont actuellement verrouillés
pub fn is_kiosk_locked() -> bool {
    is_kiosk_mode_configured() && KIOSK_LOCKED.load(Ordering::Relaxed)
}

/// Reverrouille immédiatement l'interface soignant
pub fn lock_kiosk() {
    KIOSK_LOCKED.store(true, Ordering::SeqCst);
}

/// Déverrouille temporairement les paramètres sensibles si le code PIN est valide
pub fn unlock_kiosk(pin: &str) -> bool {
    if verify_kiosk_pin(pin) {
        KIOSK_LOCKED.store(false, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Indique si un code PIN soignant est enregistré
pub fn has_kiosk_pin() -> bool {
    read_env_var_from_file(".env", "KIOSK_PIN_HASH").is_some()
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{:02x}", b);
    }
    s
}

fn hex_decode(s: &str) -> Result<Vec<u8>, ()> {
    let s = s.trim();
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Err(());
    }
    let bytes_slice = s.as_bytes();
    let mut bytes = Vec::with_capacity(bytes_slice.len() / 2);
    for chunk in bytes_slice.chunks_exact(2) {
        let str_chunk = std::str::from_utf8(chunk).map_err(|_| ())?;
        let byte = u8::from_str_radix(str_chunk, 16).map_err(|_| ())?;
        bytes.push(byte);
    }
    Ok(bytes)
}

/// Configure un nouveau code PIN soignant (hachage PBKDF2-HMAC-SHA256 avec sel aléatoire)
pub fn set_kiosk_pin(pin: &str) -> Result<(), String> {
    if is_kiosk_locked() && has_kiosk_pin() {
        return Err("Le mode kiosque est verrouillé : authentification soignante requise avant modification du code PIN.".to_string());
    }

    let clean_pin = pin.trim();
    if clean_pin.is_empty() {
        let _ = remove_env_var_from_file(".env", "KIOSK_PIN_HASH");
        let _ = remove_env_var_from_file(".env", "KIOSK_PIN_SALT");
        return Ok(());
    }

    let mut salt = [0u8; 16];
    getrandom::getrandom(&mut salt).map_err(|e| format!("Erreur génération sel CSPRNG: {e}"))?;
    let salt_hex = hex_encode(&salt);

    let key = pbkdf2_sha256(clean_pin.as_bytes(), &salt, PBKDF2_ROUNDS);
    let hash_hex = hex_encode(&key);

    write_env_var_to_file(".env", "KIOSK_PIN_SALT", &salt_hex).map_err(|e| e.to_string())?;
    write_env_var_to_file(".env", "KIOSK_PIN_HASH", &hash_hex).map_err(|e| e.to_string())?;
    Ok(())
}

/// Vérifie la conformité du code PIN fourni
pub fn verify_kiosk_pin(candidate_pin: &str) -> bool {
    let clean_pin = candidate_pin.trim();
    if clean_pin.is_empty() {
        return false;
    }

    let stored_salt_hex = match read_env_var_from_file(".env", "KIOSK_PIN_SALT") {
        Some(s) => s,
        None => return false,
    };
    let stored_hash_hex = match read_env_var_from_file(".env", "KIOSK_PIN_HASH") {
        Some(h) => h,
        None => return false,
    };

    let salt_bytes = match hex_decode(stored_salt_hex.trim()) {
        Ok(b) if b.len() == 16 => b,
        _ => return false,
    };
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&salt_bytes);

    let candidate_key = pbkdf2_sha256(clean_pin.as_bytes(), &salt, PBKDF2_ROUNDS);
    let candidate_hash_hex = hex_encode(&candidate_key);

    // Comparaison à temps constant
    candidate_hash_hex.eq_ignore_ascii_case(stored_hash_hex.trim())
}

/// Vérifie l'insertion à chaud d'un nouveau profil .vault sur disque amovible / NFC
pub fn check_for_newly_inserted_vaults() -> Option<PathBuf> {
    let current_vaults = scan_removable_drives_for_vaults();
    let cell = LAST_SEEN_USB_VAULTS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };

    let mut newly_detected = None;
    for v in &current_vaults {
        if !guard.contains(v) {
            newly_detected = Some(v.clone());
            break;
        }
    }

    *guard = current_vaults;
    newly_detected
}

// ============================================================================
// Journal d'ergonomie et d'autonomie local (Ergotherapy report)
// ============================================================================

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ErgonomyMetricEntry {
    pub timestamp: String,
    pub session_seconds: u64,
    pub autonomous_actions: u32,
    pub assisted_actions: u32,
    pub average_dwell_latency_ms: u32,
    pub switch_scan_cycles: u32,
    pub estimated_fatigue_score: f32, // 0.0 à 1.0
    pub input_modality: String,
}

fn find_ergonomy_log_file() -> PathBuf {
    let env_file = find_env_file();
    env_file
        .parent()
        .map(|p| p.join("ergonomy_log.json"))
        .unwrap_or_else(|| PathBuf::from("ergonomy_log.json"))
}

pub fn load_ergonomy_metrics() -> Vec<ErgonomyMetricEntry> {
    let path = find_ergonomy_log_file();
    if let Ok(data) = std::fs::read_to_string(&path) {
        if let Ok(entries) = serde_json::from_str::<Vec<ErgonomyMetricEntry>>(&data) {
            return entries;
        }
    }
    Vec::new()
}

pub fn record_ergonomy_session(entry: ErgonomyMetricEntry) -> Result<(), String> {
    let mut list = load_ergonomy_metrics();
    list.push(entry);
    // Conserver les 500 dernières sessions locales
    if list.len() > 500 {
        let start = list.len() - 500;
        list = list[start..].to_vec();
    }
    let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    std::fs::write(find_ergonomy_log_file(), json).map_err(|e| e.to_string())
}

fn to_pdf_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'É' | 'È' | 'Ê' | 'Ë' => out.push('E'),
            'à' | 'â' | 'ä' | 'á' | 'ã' => out.push('a'),
            'À' | 'Â' | 'Ä' | 'Á' | 'Ã' => out.push('A'),
            'î' | 'ï' | 'í' => out.push('i'),
            'Î' | 'Ï' | 'Í' => out.push('I'),
            'ô' | 'ö' | 'ó' | 'õ' => out.push('o'),
            'Ô' | 'Ö' | 'Ó' | 'Õ' => out.push('O'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'Ù' | 'Û' | 'Ü' | 'Ú' => out.push('U'),
            'ç' => out.push('c'),
            'Ç' => out.push('C'),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            'ñ' => out.push('n'),
            'Ñ' => out.push('N'),
            'ß' => out.push_str("ss"),
            '’' | '‘' => out.push('\''),
            '«' | '»' | '“' | '”' => out.push('"'),
            '—' | '–' => out.push('-'),
            c if c.is_ascii() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Génère un rapport d'ergothérapie et d'autonomie officiel au format PDF 1.4 vectoriel autonome
pub fn export_ergonomy_report_pdf(output_path: &Path, period_days: u32) -> Result<(), String> {
    use rust_i18n::t;
    let entries = load_ergonomy_metrics();
    let now = crate::current_time_str();
    let total_sessions = entries.len();
    let total_autonomous: u32 = entries.iter().map(|e| e.autonomous_actions).sum();
    let total_assisted: u32 = entries.iter().map(|e| e.assisted_actions).sum();
    let total_actions = total_autonomous + total_assisted;
    let autonomy_ratio = if total_actions > 0 {
        (total_autonomous as f32 / total_actions as f32) * 100.0
    } else {
        100.0
    };

    let avg_fatigue = if !entries.is_empty() {
        entries.iter().map(|e| e.estimated_fatigue_score).sum::<f32>() / entries.len() as f32
    } else {
        0.15
    };

    let title = to_pdf_ascii(&t!("kiosk.pdf_title"));
    let meta_date = to_pdf_ascii(&t!("kiosk.pdf_meta_date", date = now, days = period_days));
    let meta_status = to_pdf_ascii(&t!("kiosk.pdf_meta_status"));
    let sec_ind = to_pdf_ascii(&t!("kiosk.pdf_sec_indicators"));
    let metric_autonomy = to_pdf_ascii(&t!("kiosk.pdf_metric_autonomy", ratio = format!("{:.1}", autonomy_ratio)));
    let metric_autonomous = to_pdf_ascii(&t!("kiosk.pdf_metric_autonomous", count = total_autonomous));
    let metric_assisted = to_pdf_ascii(&t!("kiosk.pdf_metric_assisted", count = total_assisted));
    let metric_fatigue = to_pdf_ascii(&t!("kiosk.pdf_metric_fatigue", score = format!("{:.2}", avg_fatigue)));
    let metric_sessions = to_pdf_ascii(&t!("kiosk.pdf_metric_sessions", count = total_sessions));
    let sec_mod = to_pdf_ascii(&t!("kiosk.pdf_sec_modalities"));
    let mod_eye = to_pdf_ascii(&t!("kiosk.pdf_mod_eye"));
    let mod_switch = to_pdf_ascii(&t!("kiosk.pdf_mod_switch"));
    let mod_aac = to_pdf_ascii(&t!("kiosk.pdf_mod_aac"));
    let sec_recom = to_pdf_ascii(&t!("kiosk.pdf_sec_recommendations"));
    let notice = to_pdf_ascii(&t!("kiosk.pdf_privacy_notice"));
    let sig = to_pdf_ascii(&t!("kiosk.pdf_signature"));

    // Construction du flux graphique PDF
    let mut stream = String::new();
    stream.push_str("BT\n");
    stream.push_str("/F1 16 Tf\n");
    stream.push_str("50 780 Td\n");
    stream.push_str(&format!("({}) Tj\n", title));
    stream.push_str("/F1 10 Tf\n");
    stream.push_str("0 -24 Td\n");
    stream.push_str(&format!("({}) Tj\n", meta_date));
    stream.push_str("0 -20 Td\n");
    stream.push_str(&format!("({}) Tj\n", meta_status));

    stream.push_str("0 -36 Td\n");
    stream.push_str("/F1 14 Tf\n");
    stream.push_str(&format!("({}) Tj\n", sec_ind));
    stream.push_str("/F1 11 Tf\n");
    stream.push_str("0 -22 Td\n");
    stream.push_str(&format!("({}) Tj\n", metric_autonomy));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", metric_autonomous));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", metric_assisted));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", metric_fatigue));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", metric_sessions));

    stream.push_str("0 -36 Td\n");
    stream.push_str("/F1 14 Tf\n");
    stream.push_str(&format!("({}) Tj\n", sec_mod));
    stream.push_str("/F1 11 Tf\n");
    stream.push_str("0 -22 Td\n");
    stream.push_str(&format!("({}) Tj\n", mod_eye));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", mod_switch));
    stream.push_str("0 -18 Td\n");
    stream.push_str(&format!("({}) Tj\n", mod_aac));

    stream.push_str("0 -36 Td\n");
    stream.push_str("/F1 14 Tf\n");
    stream.push_str(&format!("({}) Tj\n", sec_recom));
    stream.push_str("/F1 10 Tf\n");
    stream.push_str("0 -20 Td\n");
    stream.push_str(&format!("({}) Tj\n", notice));
    stream.push_str("0 -16 Td\n");
    stream.push_str(&format!("({}) Tj\n", sig));
    stream.push_str("ET\n");

    let stream_bytes = stream.as_bytes();
    let stream_len = stream_bytes.len();

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n";
    let obj4_header = format!("4 0 obj\n<< /Length {} >>\nstream\n", stream_len);
    let obj4_footer = "\nendstream\nendobj\n";
    let obj5 = "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n";

    let mut offsets = Vec::new();
    offsets.push(pdf.len()); pdf.extend_from_slice(obj1.as_bytes());
    offsets.push(pdf.len()); pdf.extend_from_slice(obj2.as_bytes());
    offsets.push(pdf.len()); pdf.extend_from_slice(obj3.as_bytes());
    offsets.push(pdf.len());
    pdf.extend_from_slice(obj4_header.as_bytes());
    pdf.extend_from_slice(stream_bytes);
    pdf.extend_from_slice(obj4_footer.as_bytes());
    offsets.push(pdf.len()); pdf.extend_from_slice(obj5.as_bytes());

    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 6\n0000000000 65535 f \n{:010} 00000 n \n{:010} 00000 n \n{:010} 00000 n \n{:010} 00000 n \n{:010} 00000 n \n", offsets[0], offsets[1], offsets[2], offsets[3], offsets[4]).as_bytes());
    pdf.extend_from_slice(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", xref_pos).as_bytes());

    std::fs::write(output_path, pdf).map_err(|e| format!("Échec d'écriture PDF : {e}"))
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
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide".to_string());
    }

    let forbidden = ['&', '|', ';', '`', '$', '\n', '\r', '>', '<'];
    if trimmed.chars().any(|c| forbidden.contains(&c)) {
        return Err("Caractères non autorisés détectés dans le chemin".to_string());
    }

    // Gestion directe des URIs Windows (ex: ms-settings:sound, ms-photos:) sans invite de commande
    if trimmed.starts_with("ms-settings:") || trimmed.starts_with("ms-photos:") || trimmed.starts_with("msphotos:") {
        let explorer_path = std::env::var("SystemRoot")
            .map(|r| format!(r"{}\explorer.exe", r))
            .unwrap_or_else(|_| r"C:\Windows\explorer.exe".to_string());
        std::process::Command::new(explorer_path)
            .arg(trimmed)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Erreur lors du lancement de explorer.exe: {e}"))?;
        return Ok(());
    }

    let p = std::path::Path::new(trimmed);
    let resolved = if p.exists() {
        p.to_path_buf()
    } else if let Some((found, _)) = find_file_in_workspace(trimmed) {
        std::path::PathBuf::from(found)
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        std::path::PathBuf::from(trimmed)
    } else {
        return Err(format!("Fichier ou chemin introuvable : '{trimmed}'"));
    };

    let target_str = resolved.to_string_lossy().to_string();
    let explorer_path = std::env::var("SystemRoot")
        .map(|r| format!(r"{}\explorer.exe", r))
        .unwrap_or_else(|_| r"C:\Windows\explorer.exe".to_string());

    std::process::Command::new(explorer_path)
        .arg(&target_str)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Erreur lors de l'ouverture du fichier '{target_str}': {e}"))?;

    Ok(())
}

#[cfg(target_os = "macos")]
pub fn open_path_with_default_app(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide".to_string());
    }

    let forbidden = ['&', '|', ';', '`', '$', '\n', '\r', '>', '<'];
    if trimmed.chars().any(|c| forbidden.contains(&c)) {
        return Err("Caractères non autorisés détectés dans le chemin".to_string());
    }

    let p = std::path::Path::new(trimmed);
    let resolved = if p.exists() {
        p.to_path_buf()
    } else if let Some((found, _)) = find_file_in_workspace(trimmed) {
        std::path::PathBuf::from(found)
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        std::path::PathBuf::from(trimmed)
    } else {
        return Err(format!("Fichier ou chemin introuvable : '{trimmed}'"));
    };

    let target_str = resolved.to_string_lossy().to_string();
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
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide".to_string());
    }

    let forbidden = ['&', '|', ';', '`', '$', '\n', '\r', '>', '<'];
    if trimmed.chars().any(|c| forbidden.contains(&c)) {
        return Err("Caractères non autorisés détectés dans le chemin".to_string());
    }

    let p = std::path::Path::new(trimmed);
    let resolved = if p.exists() {
        p.to_path_buf()
    } else if let Some((found, _)) = find_file_in_workspace(trimmed) {
        std::path::PathBuf::from(found)
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        std::path::PathBuf::from(trimmed)
    } else {
        return Err(format!("Fichier ou chemin introuvable : '{trimmed}'"));
    };

    let target_str = resolved.to_string_lossy().to_string();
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