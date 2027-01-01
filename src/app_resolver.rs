use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::SystemTime;
use std::time::{Duration, Instant};

/// Métadonnées d'une application indexée
#[derive(Debug, Clone)]
pub struct InstalledAppInfo {
    pub display_name: String,
    pub launch_target: String,
    pub is_uwp: bool,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub last_modified: SystemTime,
}

/// Cache global des applications indexées
struct AppCache {
    apps: Vec<InstalledAppInfo>,
    last_scanned: Instant,
}

static APP_CACHE: LazyLock<RwLock<Option<AppCache>>> = LazyLock::new(|| RwLock::new(None));
static SCAN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static APP_USAGE_CACHE: LazyLock<RwLock<HashMap<String, u32>>> = LazyLock::new(|| RwLock::new(load_app_usage_cache()));

fn get_app_usage_cache_path() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        cwd.join("app_usage_cache.json")
    } else if let Ok(exe) = std::env::current_exe() {
        exe.parent().map(|p| p.join("app_usage_cache.json")).unwrap_or_else(|| PathBuf::from("app_usage_cache.json"))
    } else {
        PathBuf::from("app_usage_cache.json")
    }
}

fn load_app_usage_cache() -> HashMap<String, u32> {
    let path = get_app_usage_cache_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        serde_json::from_str::<HashMap<String, u32>>(&content).unwrap_or_default()
    } else {
        HashMap::new()
    }
}

fn save_app_usage_cache(cache: &HashMap<String, u32>) {
    let path = get_app_usage_cache_path();
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        let _ = std::fs::write(&path, json);
    }
}

/// Enregistre l'utilisation d'une application pour prioriser le contexte futur
pub fn record_app_usage(app_name: &str) {
    let trimmed = app_name.trim();
    if trimmed.is_empty() {
        return;
    }
    let norm = trimmed.to_lowercase();
    let mut map = APP_USAGE_CACHE.write().unwrap();
    let count = map.entry(norm).or_insert(0);
    *count = count.saturating_add(1);
    save_app_usage_cache(&map);
}

/// Taille d'un lot d'applications soumises au modèle (évite les répétitions et hallucinations)
const BATCH_LLM_SIZE: usize = 3;

/// Durée de validité du cache applicatif (1 heure)
const CACHE_TTL: Duration = Duration::from_secs(3600);

/// Nombre d'applications récentes priorisées pour l'analyse
const RECENT_APPS_LLM_LIMIT: usize = 35;

/// Normalise une chaîne pour le calcul de similarité
fn normalize_token(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Détecte les mots-clés sémantiques et catégories associés à une chaîne
fn derive_semantic_keywords_and_desc(name: &str) -> (Vec<String>, Option<String>) {
    let lower = name.to_lowercase();
    let mut keywords = Vec::new();
    let mut description: Option<String> = None;

    let semantic_dictionary: &[(&[&str], &[&str], &str)] = &[
        (
            &["music", "musique", "audio", "chanson", "son", "lecteur audio", "sound"],
            &["spotify", "deezer", "groove", "zune", "apple music", "itunes", "wmplayer", "foobar", "winamp", "vlc", "music", "musique"],
            "lecteur audio et musique",
        ),
        (
            &["browser", "navigateur", "web", "internet"],
            &["chrome", "firefox", "edge", "brave", "opera", "vivaldi", "safari", "tor"],
            "navigateur web",
        ),
        (
            &["calc", "calculatrice", "calculator", "calcul"],
            &["calc", "calculatrice", "calculator"],
            "calculatrice et calculs",
        ),
        (
            &["mail", "email", "courrier", "messagerie"],
            &["outlook", "thunderbird", "mail", "courrier"],
            "messagerie e-mail",
        ),
        (
            &["terminal", "console", "invite", "shell", "powershell", "cmd"],
            &["powershell", "cmd", "terminal", "wt", "bash", "conemu", "alacritty"],
            "terminal et console de commandes",
        ),
        (
            &["code", "editor", "editeur", "texte", "notepad", "bloc notes"],
            &["code", "notepad", "bloc notes", "sublime", "atom", "rustrover", "clion", "intellij", "pycharm", "webstorm", "rider", "neovim"],
            "éditeur de texte et code",
        ),
        (
            &["video", "film", "lecteur video", "movie"],
            &["vlc", "media player", "mpv", "potplayer", "gomp", "kmplayer", "video"],
            "lecteur vidéo",
        ),
        (
            &["tableur", "calcul", "feuille", "excel", "sheets"],
            &["excel", "calc", "spreadsheet", "sheets"],
            "tableur et feuilles de calcul",
        ),
        (
            &["redaction", "traitement de texte", "word", "document", "documents"],
            &["word", "writer", "docs"],
            "traitement de texte et rédaction",
        ),
        (
            &["communication", "chat", "messagerie", "appel"],
            &["discord", "teams", "slack", "whatsapp", "telegram", "zoom", "skype"],
            "messagerie et communication",
        ),
        (
            &["dessin", "image", "photo", "graphisme"],
            &["photoshop", "gimp", "paint", "illustrator", "inkscape", "krita", "canva"],
            "retouche d'image et dessin",
        ),
        (
            &["jeux", "gaming", "jeu"],
            &["steam", "epic games", "gog", "uplay", "battle.net", "ea app", "riot"],
            "plateforme de jeux vidéo",
        ),
    ];

    for (semantic_tags, identifiers, desc) in semantic_dictionary {
        if identifiers.iter().any(|&id| lower.contains(id)) {
            for &tag in *semantic_tags {
                if !keywords.contains(&tag.to_string()) {
                    keywords.push(tag.to_string());
                }
            }
            if description.is_none() {
                description = Some((*desc).to_string());
            }
        }
    }

    (keywords, description)
}

/// Chemin du fichier de cache JSON persistant des descriptions
fn get_app_descriptions_cache_path() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        cwd.join("app_descriptions_cache.json")
    } else if let Ok(exe) = std::env::current_exe() {
        exe.parent().map(|p| p.join("app_descriptions_cache.json")).unwrap_or_else(|| PathBuf::from("app_descriptions_cache.json"))
    } else {
        PathBuf::from("app_descriptions_cache.json")
    }
}

/// Descriptifs de référence pré-remplis pour les logiciels utilitaires fréquents
fn get_default_preseeded_descriptions() -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert(
        "CCleaner".to_string(),
        "nettoyage de disque, suppression des caches et fichiers temporaires, optimisation système".to_string(),
    );
    m.insert(
        "BleachBit".to_string(),
        "nettoyage de disque, suppression des traces et libération d'espace".to_string(),
    );
    m.insert(
        "VLC media player".to_string(),
        "lecteur multimédia universel, lecture de vidéos et musiques".to_string(),
    );
    m.insert(
        "Google Chrome".to_string(),
        "navigateur web et recherche internet".to_string(),
    );
    m.insert(
        "Mozilla Firefox".to_string(),
        "navigateur web et navigation internet privée".to_string(),
    );
    m.insert(
        "Spotify".to_string(),
        "lecteur audio de musique en streaming et podcasts".to_string(),
    );
    m.insert(
        "Discord".to_string(),
        "messagerie instantanée, salons vocaux et communication".to_string(),
    );
    m.insert(
        "7-Zip".to_string(),
        "compression et décompression d'archives et fichiers zip".to_string(),
    );
    m.insert(
        "GIMP".to_string(),
        "retouche d'image, dessin et manipulation photo".to_string(),
    );
    m.insert(
        "Audacity".to_string(),
        "enregistrement audio et montage sonore".to_string(),
    );
    m
}

/// Charge le cache persistant des descriptions depuis le disque
fn load_app_descriptions_cache() -> HashMap<String, String> {
    let path = get_app_descriptions_cache_path();
    let mut map = if let Ok(content) = std::fs::read_to_string(&path) {
        serde_json::from_str::<HashMap<String, String>>(&content).unwrap_or_default()
    } else {
        HashMap::new()
    };

    let defaults = get_default_preseeded_descriptions();
    let mut updated = false;
    for (k, v) in defaults {
        if !map.contains_key(&k) {
            map.insert(k, v);
            updated = true;
        }
    }

    if updated || !path.exists() {
        save_app_descriptions_cache(&map);
    }
    println!("[App resolver] Cache des descriptions chargé depuis {} ({} entrées).", path.display(), map.len());

    map
}

/// Sauvegarde le cache persistant des descriptions sur disque
fn save_app_descriptions_cache(cache: &HashMap<String, String>) {
    let path = get_app_descriptions_cache_path();
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        let _ = std::fs::write(&path, json);
        println!("[App resolver] Cache des descriptions sauvegardé sur disque : {} ({} entrées).", path.display(), cache.len());
    }
}

/// Interroge l'agent pour produire des résumés fonctionnels concis
fn query_agent_for_app_descriptions(apps: &[String]) -> Result<HashMap<String, String>, String> {
    if apps.is_empty() {
        return Ok(HashMap::new());
    }
    let config = crate::overlay::resolve_llm_config();
    let app_list_str = apps.iter().map(|a| format!("\"{}\"", a)).collect::<Vec<_>>().join(", ");
    let prompt = format!(
        "Pour chaque application de la liste suivante, indique son utilité concrète en 5 à 10 mots en français :\n\
         [{app_list_str}]\n\n\
         Exemple de format attendu :\n\
         {{\n  \"Bloc-notes\": \"éditeur de texte brut et mémos rapides\"\n}}\n\n\
         Réponds STRICTEMENT par cet objet JSON complet, sans explications ni balises Markdown."
    );

    let raw_text = if config.provider == crate::types::LlmProvider::Local {
        crate::local_llm::LocalLlamaEngine::generate_local_json(&prompt, 384)?
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(12))
                .build()
                .map_err(|e| e.to_string())?;
            let messages = vec![crate::types::ChatMessage {
                role: "user".to_string(),
                content: prompt.clone(),
            }];
            let resp = crate::agent_backend::send_llm_chat_completion(
                &client,
                &config,
                "Tu es un assistant qui génère uniquement du JSON valide.",
                &messages,
                0.2,
                384,
                true,
                false,
            ).await.map_err(|e| e.to_string())?;
            crate::agent_backend::parse_llm_response_text(resp, config.provider).await
        })?
    };

    let sanitized = crate::local_llm::sanitize_json_output(&raw_text);
    let parsed_val: serde_json::Value = serde_json::from_str(&sanitized)
        .or_else(|_| {
            let cleaned = raw_text.trim();
            let start = cleaned.find('{').unwrap_or(0);
            let end = cleaned.rfind('}').map(|idx| idx + 1).unwrap_or(cleaned.len());
            let slice = if start < end { &cleaned[start..end] } else { cleaned };
            serde_json::from_str(slice)
        })
        .map_err(|e| format!("{e} (sortie brute: {raw_text:?})"))?;

    let mut result = HashMap::new();
    if let Some(obj) = parsed_val.as_object() {
        for (k, v) in obj {
            let desc_str = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Object(inner) => inner
                    .get("description")
                    .or_else(|| inner.get("role"))
                    .or_else(|| inner.values().next())
                    .and_then(|val| val.as_str())
                    .unwrap_or("")
                    .to_string(),
                _ => v.to_string(),
            };
            let trimmed = desc_str.trim().to_string();
            if !trimmed.is_empty() {
                result.insert(k.clone(), trimmed);
            }
        }
    } else {
        return Err(format!("Le format JSON retourné n'est pas un objet (sortie: {raw_text:?})"));
    }

    // Filtrage anti-hallucination : élimine les descriptions dupliquées mot pour mot au sein d'un même lot
    let mut seen_descriptions = std::collections::HashSet::new();
    result.retain(|_app, desc| {
        let trimmed = desc.trim();
        if trimmed.is_empty() {
            return false;
        }
        let norm = trimmed.to_lowercase();
        if seen_descriptions.contains(&norm) {
            return false;
        }
        seen_descriptions.insert(norm);
        true
    });
    Ok(result)
}

/// Associe un descriptif issu du cache persistant ou du dictionnaire sémantique
fn attach_description_from_cache_or_derive(
    app: &mut InstalledAppInfo,
    desc_cache: &HashMap<String, String>,
    missing: &mut Vec<String>,
    force_llm: bool,
) {
    if force_llm {
        missing.push(app.display_name.clone());
    }

    let lower_name = app.display_name.to_lowercase();
    let found_desc = desc_cache
        .get(&app.display_name)
        .or_else(|| desc_cache.get(&lower_name))
        .or_else(|| {
            desc_cache.iter().find_map(|(k, v)| {
                let k_low = k.to_lowercase();
                if lower_name.contains(&k_low) || k_low.contains(&lower_name) {
                    Some(v)
                } else {
                    None
                }
            })
        })
        .cloned();

    if let Some(desc) = found_desc {
        app.description = Some(desc.clone());
        let (kw, _) = derive_semantic_keywords_and_desc(&desc);
        for k in kw {
            if !app.keywords.contains(&k) {
                app.keywords.push(k);
            }
        }
    } else if app.description.is_none() {
        let (kw, desc_opt) = derive_semantic_keywords_and_desc(&app.display_name);
        app.keywords = kw;
        app.description = desc_opt;
        if app.description.is_none() && !force_llm {
            missing.push(app.display_name.clone());
        }
    }
}

/// Déclenche la génération en arrière-plan par micro-lots sur le temps libre du processeur
fn spawn_agent_description_generation(missing_apps: Vec<String>) {
    if missing_apps.is_empty() {
        return;
    }
    if SCAN_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(move || {
        println!("[App resolver] Traitement en tâche de fond par lots de {} pour {} application(s)...", BATCH_LLM_SIZE, missing_apps.len());
        for _ in 0..30 {
            if crate::local_llm::is_local_llm_ready() || crate::overlay::resolve_llm_config().provider != crate::types::LlmProvider::Local {
                break;
            }
            std::thread::sleep(Duration::from_millis(1000));
        }

        for chunk in missing_apps.chunks(BATCH_LLM_SIZE) {
            // Respect du temps libre du CPU : temporisation polie entre chaque micro-lot
            std::thread::sleep(Duration::from_millis(1800));

            // Si l'utilisateur est en train de formuler une requête ou dicter du texte, laisser la priorité au CPU
            while crate::automation::IS_USER_TYPING.load(Ordering::Relaxed)
                || crate::automation::IS_DICTATION_ACTIVE.load(Ordering::Relaxed)
            {
                std::thread::sleep(Duration::from_millis(2500));
            }

            println!("[App resolver] Analyse en lot pour {} application(s) : {:?}", chunk.len(), chunk);
            match query_agent_for_app_descriptions(chunk) {
                Ok(map) if !map.is_empty() => {
                    let mut cache = load_app_descriptions_cache();
                    let mut added = false;
                    for (k, v) in map {
                        let v_trimmed = v.trim().to_string();
                        if !v_trimmed.is_empty() {
                            println!("[App resolver] Description retenue pour '{}' : {}", k, v_trimmed);
                            cache.insert(k, v_trimmed);
                            added = true;
                        }
                    }
                    if added {
                        save_app_descriptions_cache(&cache);
                        if let Ok(mut lock) = APP_CACHE.write() {
                            if let Some(ref mut c) = *lock {
                                for app in &mut c.apps {
                                    attach_description_from_cache_or_derive(app, &cache, &mut Vec::new(), false);
                                }
                            }
                        }
                    }
                }
                Ok(_) => {
                    println!("[App resolver] Aucune description retournée pour ce lot.");
                }
                Err(err) => {
                    eprintln!("[App resolver] Échec de génération des descriptions : {err}");
                }
            }
        }
        println!("[App resolver] Fin de la génération des descriptions.");
        SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
    });
}

/// Vérifie si un fichier de raccourci possède une icône associée valide
#[cfg(windows)]
fn has_associated_icon(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct ShFileInfoW {
        h_icon: isize,
        i_icon: i32,
        dw_attributes: u32,
        sz_display_name: [u16; 260],
        sz_type_name: [u16; 80],
    }
    extern "system" {
        fn SHGetFileInfoW(
            pszPath: *const u16,
            dwFileAttributes: u32,
            psfi: *mut ShFileInfoW,
            cbFileInfo: u32,
            uFlags: u32,
        ) -> usize;
        fn DestroyIcon(hIcon: isize) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut info = ShFileInfoW {
        h_icon: 0,
        i_icon: 0,
        dw_attributes: 0,
        sz_display_name: [0; 260],
        sz_type_name: [0; 80],
    };
    const SHGFI_ICON: u32 = 0x000000100;
    let res = unsafe {
        SHGetFileInfoW(wide.as_ptr(), 0, &mut info, std::mem::size_of::<ShFileInfoW>() as u32, SHGFI_ICON)
    };
    if res != 0 && info.h_icon != 0 {
        unsafe { DestroyIcon(info.h_icon); }
        true
    } else {
        false
    }
}

/// Analyse le menu Démarrer et les raccourcis .lnk sous Windows
#[cfg(windows)]
fn scan_windows_start_menu() -> Vec<InstalledAppInfo> {
    let mut apps = Vec::new();
    let mut search_dirs = Vec::new();

    if let Ok(appdata) = std::env::var("APPDATA") {
        search_dirs.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(progdata) = std::env::var("ProgramData") {
        search_dirs.push(PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(localappdata) = std::env::var("LOCALAPPDATA") {
        search_dirs.push(PathBuf::from(localappdata).join("Programs"));
    }

    for base_dir in search_dirs {
        if !base_dir.is_dir() {
            continue;
        }
        for entry in walkdir_flat_or_shallow(&base_dir, 4) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()).map_or(false, |ext| ext.eq_ignore_ascii_case("lnk")) {
                if !has_associated_icon(&path) {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let lower_stem = stem.to_lowercase();
                    if lower_stem.contains("uninstall")
                        || lower_stem.contains("desinstall")
                        || lower_stem.contains("désinstall")
                        || lower_stem.contains("aide")
                        || lower_stem.contains("help")
                        || lower_stem.contains("readme")
                        || lower_stem.contains("documentation")
                        || lower_stem.contains("release notes")
                    {
                        continue;
                    }
                    let display_name = stem.trim().to_string();
                    let (keywords, description) = derive_semantic_keywords_and_desc(&display_name);
                    let last_modified = path.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    apps.push(InstalledAppInfo {
                        display_name,
                        launch_target: path.to_string_lossy().to_string(),
                        is_uwp: false,
                        description,
                        keywords,
                        last_modified,
                    });
                }
            }
        }
    }

    apps
}

/// Parcours récursif borné
#[cfg(windows)]
fn walkdir_flat_or_shallow(dir: &Path, max_depth: usize) -> Vec<std::fs::DirEntry> {
    let mut entries = Vec::new();
    fn collect_recursive(dir: &Path, current_depth: usize, max_depth: usize, entries: &mut Vec<std::fs::DirEntry>) {
        if current_depth > max_depth {
            return;
        }
        if let Ok(read_dir) = std::fs::read_dir(dir) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_recursive(&path, current_depth + 1, max_depth, entries);
                } else {
                    entries.push(entry);
                }
            }
        }
    }
    collect_recursive(dir, 0, max_depth, &mut entries);
    entries
}

/// Récupère ou met à jour le catalogue des applications
pub fn get_or_scan_installed_apps() -> Vec<InstalledAppInfo> {
    {
        let cache_lock = APP_CACHE.read().unwrap();
        if let Some(ref cache) = *cache_lock {
            if cache.last_scanned.elapsed() < CACHE_TTL {
                return cache.apps.clone();
            }
        }
    }

    println!("[App resolver] Indexation des applications installées...");
    let desc_cache = load_app_descriptions_cache();
    let mut missing_descriptions = Vec::new();
    let mut discovered = Vec::new();

    #[cfg(windows)]
    {
        discovered.extend(scan_windows_start_menu());

        discovered.push(InstalledAppInfo {
            display_name: "Lecteur multimédia".to_string(),
            launch_target: "explorer.exe shell:AppsFolder\\Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".to_string(),
            is_uwp: true,
            description: Some("lecteur audio et vidéo local".to_string()),
            keywords: vec!["music".into(), "musique".into(), "audio".into(), "lecteur".into(), "groove".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Calculatrice".to_string(),
            launch_target: "calc.exe".to_string(),
            is_uwp: false,
            description: Some("calculs mathématiques et conversions".to_string()),
            keywords: vec!["calc".into(), "calcul".into(), "calculator".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Bloc-notes".to_string(),
            launch_target: "notepad.exe".to_string(),
            is_uwp: false,
            description: Some("éditeur de texte brut".to_string()),
            keywords: vec!["text".into(), "texte".into(), "notepad".into(), "editeur".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Explorateur de fichiers".to_string(),
            launch_target: "explorer.exe".to_string(),
            is_uwp: false,
            description: Some("gestion des dossiers et fichiers".to_string()),
            keywords: vec!["fichiers".into(), "explorer".into(), "dossier".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Gestionnaire des tâches".to_string(),
            launch_target: "taskmgr.exe".to_string(),
            is_uwp: false,
            description: Some("surveillance des performances, processeur, mémoire vive et arrêt forcé des processus".to_string()),
            keywords: vec!["processus".into(), "taches".into(), "taskmgr".into(), "performances".into(), "cpu".into(), "ram".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Terminal".to_string(),
            launch_target: "wt.exe".to_string(),
            is_uwp: false,
            description: Some("commandes windows".to_string()),
            keywords: vec!["terminal".into(), "console".into(), "cmd".into(), "powershell".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Paramètres".to_string(),
            launch_target: "ms-settings:".to_string(),
            is_uwp: true,
            description: Some("configuration du système, réseau, affichage et périphériques".to_string()),
            keywords: vec!["settings".into(), "parametres".into(), "configuration".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Photos".to_string(),
            launch_target: "ms-photos:".to_string(),
            is_uwp: true,
            description: Some("visualiseur d'images et galerie photos".to_string()),
            keywords: vec!["photo".into(), "photos".into(), "image".into(), "images".into(), "galerie".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Caméra".to_string(),
            launch_target: "microsoft.windows.camera:".to_string(),
            is_uwp: true,
            description: Some("webcam et enregistrement vidéo".to_string()),
            keywords: vec!["camera".into(), "camera".into(), "webcam".into(), "video".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Nettoyage de disque".to_string(),
            launch_target: "cleanmgr.exe".to_string(),
            is_uwp: false,
            description: Some("libération d'espace de stockage et purge des fichiers temporaires (outil système Windows par défaut en repli)".to_string()),
            keywords: vec!["nettoyage".into(), "clean".into(), "disque".into(), "cleanmgr".into(), "espace".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Outil Capture".to_string(),
            launch_target: "ms-screenclip:".to_string(),
            is_uwp: true,
            description: Some("capture d'écran et annotations".to_string()),
            keywords: vec!["capture".into(), "screenshot".into(), "ecran".into(), "snip".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Courrier".to_string(),
            launch_target: "outlookmail:".to_string(),
            is_uwp: true,
            description: Some("messagerie e-mail et courriels".to_string()),
            keywords: vec!["mail".into(), "email".into(), "courrier".into(), "outlook".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Calendrier".to_string(),
            launch_target: "outlookcal:".to_string(),
            is_uwp: true,
            description: Some("agenda et calendrier d'événements".to_string()),
            keywords: vec!["agenda".into(), "calendrier".into(), "calendar".into(), "planning".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Météo".to_string(),
            launch_target: "bingweather:".to_string(),
            is_uwp: true,
            description: Some("prévisions météorologiques".to_string()),
            keywords: vec!["meteo".into(), "weather".into(), "temperature".into(), "previsions".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Horloge".to_string(),
            launch_target: "ms-clock:".to_string(),
            is_uwp: true,
            description: Some("alarmes, minuteurs, chronomètre et horloge".to_string()),
            keywords: vec!["alarme".into(), "horloge".into(), "minuteur".into(), "timer".into(), "chronometre".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Pense-bêtes".to_string(),
            launch_target: "ms-stickynotes:".to_string(),
            is_uwp: true,
            description: Some("notes adhésives et mémos rapides".to_string()),
            keywords: vec!["notes".into(), "pense-betes".into(), "memo".into(), "post-it".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Enregistreur de son".to_string(),
            launch_target: "ms-soundrecorder:".to_string(),
            is_uwp: true,
            description: Some("enregistrement audio et vocal au microphone".to_string()),
            keywords: vec!["dictaphone".into(), "enregistreur".into(), "audio".into(), "micro".into(), "voix".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Microsoft Store".to_string(),
            launch_target: "ms-windows-store:".to_string(),
            is_uwp: true,
            description: Some("téléchargement et installation d'applications et jeux".to_string()),
            keywords: vec!["store".into(), "magasin".into(), "applications".into(), "jeux".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Cartes".to_string(),
            launch_target: "bingmaps:".to_string(),
            is_uwp: true,
            description: Some("itinéraires, navigation GPS et cartes géographiques".to_string()),
            keywords: vec!["cartes".into(), "gps".into(), "itineraire".into(), "plan".into(), "maps".into()],
            last_modified: SystemTime::now(),
        });
    }

    #[cfg(target_os = "macos")]
    {
        discovered.push(InstalledAppInfo {
            display_name: "Music".to_string(),
            launch_target: "Music".to_string(),
            is_uwp: false,
            description: Some("lecteur audio et musique".to_string()),
            keywords: vec!["music".into(), "musique".into(), "audio".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Moniteur d'activité".to_string(),
            launch_target: "Activity Monitor".to_string(),
            is_uwp: false,
            description: Some("surveillance des processus, processeur, mémoire vive et arrêt des applications".to_string()),
            keywords: vec!["processus".into(), "taches".into(), "performances".into(), "cpu".into(), "ram".into()],
            last_modified: SystemTime::now(),
        });
    }

    #[cfg(target_os = "linux")]
    {
        discovered.push(InstalledAppInfo {
            display_name: "Rhythmbox".to_string(),
            launch_target: "rhythmbox".to_string(),
            is_uwp: false,
            description: Some("lecteur audio et musique".to_string()),
            keywords: vec!["music".into(), "musique".into(), "audio".into()],
            last_modified: SystemTime::now(),
        });
        discovered.push(InstalledAppInfo {
            display_name: "Photos".to_string(),
            launch_target: "Photos".to_string(),
            is_uwp: false,
            description: Some("visualiseur d'images et galerie photos".to_string()),
            keywords: vec!["photo".into(), "photos".into(), "image".into(), "images".into()],
            last_modified: SystemTime::now(),
        });
    }

    // Tri décroissant par date de modification pour privilégier les applications récentes
    discovered.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));

    for (idx, app) in discovered.iter_mut().enumerate() {
        let is_recent = idx < RECENT_APPS_LLM_LIMIT && !app.is_uwp;
        attach_description_from_cache_or_derive(app, &desc_cache, &mut missing_descriptions, is_recent);
    }

    let mut cache_write = APP_CACHE.write().unwrap();
    *cache_write = Some(AppCache {
        apps: discovered.clone(),
        last_scanned: Instant::now(),
    });
    drop(cache_write);

    let with_desc = discovered.iter().filter(|a| a.description.is_some()).count();
    println!(
        "[App resolver] {} application(s) avec icône trouvée(s) ({} avec description, {} soumise(s) au LLM).",
        discovered.len(),
        with_desc,
        missing_descriptions.len()
    );

    if !missing_descriptions.is_empty() {
        missing_descriptions.sort();
        missing_descriptions.dedup();
        println!("[App resolver] Génération forcée des descriptions par le LLM pour les {} application(s) les plus récentes...", missing_descriptions.len());
        spawn_agent_description_generation(missing_descriptions);
    }

    discovered
}

/// Initialise la détection et l'indexation des applications en arrière-plan
pub fn init_app_resolver_background() {
    std::thread::Builder::new()
        .name("app_resolver_scan".to_string())
        .spawn(|| {
            println!("[App resolver] Démarrage du scan des applications installées au démarrage...");
            let apps = get_or_scan_installed_apps();
            println!("[App resolver] Scan initial terminé : {} application(s) répertoriée(s).", apps.len());
        })
        .expect("Échec lancement worker app_resolver_scan");
}

/// Génère la liste des applications installées et détectées avec descriptions pour injection dans le prompt du LLM
pub fn get_detected_apps_prompt_context() -> String {
    let apps = get_or_scan_installed_apps();
    if apps.is_empty() {
        return String::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();

    for app in &apps {
        let key = app.display_name.to_lowercase();
        if seen.insert(key) {
            if let Some(ref desc) = app.description {
                if !desc.trim().is_empty() {
                    entries.push(format!("{} ({})", app.display_name, desc.trim()));
                    continue;
                }
            }
            if !app.keywords.is_empty() {
                entries.push(format!("{} ({})", app.display_name, app.keywords.join(", ")));
            } else {
                entries.push(app.display_name.clone());
            }
        }
    }

    format!(
        "\n[Applications installées et détectées sur ce système] :\n{}\n",
        entries.join(", ")
    )
}

/// Génère la liste des applications les plus utilisées pour injection ciblée dans le prompt
pub fn get_frequent_apps_prompt_context() -> String {
    get_frequent_apps_prompt_context_with_limit(60)
}

/// Génère la liste des applications fréquentes avec limite configurable
pub fn get_frequent_apps_prompt_context_with_limit(limit: usize) -> String {
    let apps = get_or_scan_installed_apps();
    if apps.is_empty() {
        return String::new();
    }

    let usage_map = APP_USAGE_CACHE.read().unwrap();
    let mut scored_apps: Vec<(&InstalledAppInfo, u32)> = apps
        .iter()
        .map(|app| {
            let count = usage_map.get(&app.display_name.to_lowercase()).copied().unwrap_or(0);
            (app, count)
        })
        .collect();

    // Tri par fréquence d'utilisation puis par récence de modification
    scored_apps.sort_by(|(a, count_a), (b, count_b)| {
        count_b.cmp(count_a).then_with(|| b.last_modified.cmp(&a.last_modified))
    });

    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();

    for (app, _) in scored_apps {
        let key = app.display_name.to_lowercase();
        if seen.insert(key) {
            if let Some(ref desc) = app.description {
                if !desc.trim().is_empty() {
                    entries.push(format!("{} ({})", app.display_name, desc.trim()));
                } else if !app.keywords.is_empty() {
                    entries.push(format!("{} ({})", app.display_name, app.keywords.join(", ")));
                } else {
                    entries.push(app.display_name.clone());
                }
            } else if !app.keywords.is_empty() {
                entries.push(format!("{} ({})", app.display_name, app.keywords.join(", ")));
            } else {
                entries.push(app.display_name.clone());
            }
            if entries.len() >= limit {
                break;
            }
        }
    }

    if entries.is_empty() {
        String::new()
    } else {
        format!(
            "\n[Applications fréquentes sur ce système] :\n{}\n",
            entries.join(", ")
        )
    }
}

/// Évalue la pertinence d'une application pour une requête donnée (score de 0 à 100)
fn compute_match_score(app: &InstalledAppInfo, query_clean: &str) -> u32 {
    let app_clean = normalize_token(&app.display_name);
    if app_clean == query_clean {
        return 100;
    }

    if app_clean.starts_with(query_clean) || query_clean.starts_with(&app_clean) {
        return 85;
    }

    if app.keywords.iter().any(|k| k == query_clean || query_clean.contains(k)) {
        return 80;
    }

    if app_clean.contains(query_clean) {
        return 70;
    }

    let query_words: Vec<&str> = query_clean.split_whitespace().collect();
    let matched_words = query_words.iter().filter(|&&w| app_clean.contains(w)).count();
    if matched_words > 0 {
        return (50 * matched_words / query_words.len()) as u32;
    }

    0
}

/// Déclenche un repli spécifique selon l'OS pour les catégories fondamentales
fn launch_os_category_fallback(category: &str) -> Result<String, String> {
    let cat = normalize_token(category);

    #[cfg(windows)]
    {
        use std::process::Command;
        if cat.contains("music") || cat.contains("musique") || cat.contains("audio") {
            // 1. Essai Spotify protocole
            if Command::new("cmd").args(["/C", "start", "", "spotify:"]).spawn().is_ok() {
                return Ok("Lancement du lecteur de musique (Spotify).".to_string());
            }
            // 2. Application Windows Media Player / Groove moderne
            if Command::new("cmd").args(["/C", "start", "", "explorer.exe", "shell:AppsFolder\\Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"]).spawn().is_ok() {
                return Ok("Lancement du lecteur multimédia Windows.".to_string());
            }
            // 3. wmplayer classique
            if Command::new("wmplayer.exe").spawn().is_ok() {
                return Ok("Lancement du Lecteur Windows Media.".to_string());
            }
        } else if cat.contains("calc") {
            if Command::new("calc.exe").spawn().is_ok() {
                return Ok("Lancement de la calculatrice.".to_string());
            }
        } else if cat.contains("nettoyage") || cat.contains("clean") || cat.contains("maintenance") {
            if Command::new("cleanmgr.exe").spawn().is_ok() {
                return Ok("Lancement de l'outil de nettoyage de disque Windows.".to_string());
            }
        } else if cat.contains("photo") || cat.contains("image") {
            if Command::new("cmd").args(["/C", "start", "", "ms-photos:"]).spawn().is_ok() {
                return Ok("Lancement de l'application Photos.".to_string());
            }
        } else if cat.contains("meteo") || cat.contains("weather") {
            if Command::new("cmd").args(["/C", "start", "", "bingweather:"]).spawn().is_ok() {
                return Ok("Lancement de l'application Météo.".to_string());
            }
        } else if cat.contains("mail") || cat.contains("courrier") || cat.contains("email") {
            if Command::new("cmd").args(["/C", "start", "", "outlookmail:"]).spawn().is_ok() {
                return Ok("Lancement de l'application Courrier.".to_string());
            }
        } else if cat.contains("calendar") || cat.contains("agenda") || cat.contains("calendrier") {
            if Command::new("cmd").args(["/C", "start", "", "outlookcal:"]).spawn().is_ok() {
                return Ok("Lancement du Calendrier.".to_string());
            }
        } else if cat.contains("horloge") || cat.contains("alarme") || cat.contains("minuteur") || cat.contains("clock") {
            if Command::new("cmd").args(["/C", "start", "", "ms-clock:"]).spawn().is_ok() {
                return Ok("Lancement de l'Horloge.".to_string());
            }
        } else if cat.contains("capture") || cat.contains("screenshot") || cat.contains("snip") {
            if Command::new("cmd").args(["/C", "start", "", "ms-screenclip:"]).spawn().is_ok() {
                return Ok("Lancement de l'Outil Capture.".to_string());
            }
        } else if cat.contains("notes") || cat.contains("pense-bete") || cat.contains("pense-bête") || cat.contains("memo") {
            if Command::new("cmd").args(["/C", "start", "", "ms-stickynotes:"]).spawn().is_ok() {
                return Ok("Lancement des Pense-bêtes.".to_string());
            }
        } else if cat.contains("enregistreur") || cat.contains("dictaphone") {
            if Command::new("cmd").args(["/C", "start", "", "ms-soundrecorder:"]).spawn().is_ok() {
                return Ok("Lancement de l'Enregistreur de son.".to_string());
            }
        } else if cat.contains("store") || cat.contains("magasin") {
            if Command::new("cmd").args(["/C", "start", "", "ms-windows-store:"]).spawn().is_ok() {
                return Ok("Lancement du Microsoft Store.".to_string());
            }
        } else if cat.contains("cartes") || cat.contains("maps") || cat.contains("gps") {
            if Command::new("cmd").args(["/C", "start", "", "bingmaps:"]).spawn().is_ok() {
                return Ok("Lancement des Cartes.".to_string());
            }
        } else if cat.contains("browser") || cat.contains("navigateur") || cat.contains("web") {
            if Command::new("cmd").args(["/C", "start", "", "https://www.google.com"]).spawn().is_ok() {
                return Ok("Lancement du navigateur par défaut.".to_string());
            }
        } else if cat.contains("terminal") || cat.contains("cmd") || cat.contains("console") {
            if Command::new("cmd").args(["/C", "start", "", "wt.exe"]).spawn().is_ok()
                || Command::new("cmd").args(["/C", "start", "", "powershell.exe"]).spawn().is_ok()
            {
                return Ok("Lancement du terminal système.".to_string());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        if cat.contains("music") || cat.contains("musique") {
            if Command::new("open").args(["-a", "Music"]).spawn().is_ok() {
                return Ok("Lancement de l'application Musique.".to_string());
            }
        } else if cat.contains("browser") || cat.contains("navigateur") {
            if Command::new("open").arg("https://www.google.com").spawn().is_ok() {
                return Ok("Lancement du navigateur Safari.".to_string());
            }
        } else if cat.contains("photo") || cat.contains("image") {
            if Command::new("open").args(["-a", "Photos"]).spawn().is_ok() {
                return Ok("Lancement de l'application Photos.".to_string());
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        if cat.contains("music") || cat.contains("musique") {
            for cmd in &["rhythmbox", "spotify", "vlc"] {
                if Command::new(cmd).spawn().is_ok() {
                    return Ok(format!("Lancement de {cmd}."));
                }
            }
        } else if cat.contains("browser") || cat.contains("navigateur") {
            if Command::new("xdg-open").arg("https://www.google.com").spawn().is_ok() {
                return Ok("Lancement du navigateur web.".to_string());
            }
        } else if cat.contains("photo") || cat.contains("image") {
            for cmd in &["eog", "gwenview", "shotwell", "gthumb"] {
                if Command::new(cmd).spawn().is_ok() {
                    return Ok(format!("Lancement de {cmd}."));
                }
            }
        }
    }

    Err(format!("Aucune application installée ne correspond à « {category} »."))
}

/// Résout et exécute l'application la plus certaine
pub fn resolve_and_launch_app(query: &str) -> Result<String, String> {
    let clean_query = if let Some((before, _)) = query.split_once('(') {
        before.trim()
    } else {
        query.trim()
    };
    let query_clean = normalize_token(clean_query);
    if query_clean.is_empty() {
        return Err("Nom d'application vide.".to_string());
    }

    let apps = get_or_scan_installed_apps();
    let mut scored_apps: Vec<(&InstalledAppInfo, u32)> = apps
        .iter()
        .map(|app| (app, compute_match_score(app, &query_clean)))
        .filter(|(_, score)| *score >= 50)
        .collect();

    scored_apps.sort_by(|a, b| b.1.cmp(&a.1));

    if let Some((best_app, best_score)) = scored_apps.first() {
        println!(
            "[App Resolver] Application retenue : « {} » (cible: {}, score: {}/100)",
            best_app.display_name, best_app.launch_target, best_score
        );

        #[cfg(windows)]
        {
            use std::process::Command;
            let target = &best_app.launch_target;
            let spawn_res = if target.starts_with("explorer.exe") {
                let args: Vec<&str> = target.split_whitespace().skip(1).collect();
                Command::new("explorer.exe").args(&args).spawn()
            } else if target.ends_with(':') {
                Command::new("cmd").args(["/C", "start", "", target]).spawn()
            } else if target.ends_with(".lnk") {
                Command::new("cmd").args(["/C", "start", "", target]).spawn()
            } else {
                Command::new(target).spawn()
            };

            if spawn_res.is_ok() {
                record_app_usage(&best_app.display_name);
                return Ok(format!("Application « {} » lancée.", best_app.display_name));
            }
        }
    }

    // Si aucune application indexée n'a abouti, passage aux replis usuels par catégorie
    launch_os_category_fallback(query)
}