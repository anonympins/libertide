use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

/// Métadonnées d'une application indexée
#[derive(Debug, Clone)]
pub struct InstalledAppInfo {
    pub display_name: String,
    pub launch_target: String,
    pub is_uwp: bool,
    pub keywords: Vec<String>,
}

/// Cache global des applications indexées
struct AppCache {
    apps: Vec<InstalledAppInfo>,
    last_scanned: Instant,
}

static APP_CACHE: LazyLock<RwLock<Option<AppCache>>> = LazyLock::new(|| RwLock::new(None));
static SCAN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// Durée de validité du cache applicatif (1 heure)
const CACHE_TTL: Duration = Duration::from_secs(3600);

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
fn derive_semantic_keywords(name: &str) -> Vec<String> {
    let lower = name.to_lowercase();
    let mut keywords = Vec::new();

    let semantic_dictionary: &[(&[&str], &[&str])] = &[
        (
            &["music", "musique", "audio", "chanson", "son", "lecteur audio", "sound"],
            &["spotify", "deezer", "groove", "zune", "apple music", "itunes", "wmplayer", "foobar", "winamp", "vlc", "music", "musique"],
        ),
        (
            &["browser", "navigateur", "web", "internet"],
            &["chrome", "firefox", "edge", "brave", "opera", "vivaldi", "safari", "tor"],
        ),
        (
            &["calc", "calculatrice", "calculator", "calcul"],
            &["calc", "calculatrice", "calculator"],
        ),
        (
            &["mail", "email", "courrier", "messagerie"],
            &["outlook", "thunderbird", "mail", "courrier"],
        ),
        (
            &["terminal", "console", "invite", "shell", "powershell", "cmd"],
            &["powershell", "cmd", "terminal", "wt", "bash", "conemu", "alacritty"],
        ),
        (
            &["code", "editor", "editeur", "texte", "notepad", "bloc notes"],
            &["code", "notepad", "bloc notes", "sublime", "atom", "rustrover", "clion", "intellij"],
        ),
        (
            &["video", "film", "lecteur video", "movie"],
            &["vlc", "media player", "mpv", "potplayer", "gomp", "kmplayer", "video"],
        ),
    ];

    for (semantic_tags, identifiers) in semantic_dictionary {
        if identifiers.iter().any(|&id| lower.contains(id)) {
            for &tag in *semantic_tags {
                keywords.push(tag.to_string());
            }
        }
    }

    keywords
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
                    let keywords = derive_semantic_keywords(&display_name);
                    apps.push(InstalledAppInfo {
                        display_name,
                        launch_target: path.to_string_lossy().to_string(),
                        is_uwp: false,
                        keywords,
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

    let mut discovered = Vec::new();

    #[cfg(windows)]
    {
        discovered.extend(scan_windows_start_menu());

        // Enregistrement des applications système Windows courantes
        discovered.push(InstalledAppInfo {
            display_name: "Spotify".to_string(),
            launch_target: "spotify:".to_string(),
            is_uwp: true,
            keywords: vec!["music".into(), "musique".into(), "audio".into(), "chanson".into(), "stream".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Lecteur multimédia".to_string(),
            launch_target: "explorer.exe shell:AppsFolder\\Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".to_string(),
            is_uwp: true,
            keywords: vec!["music".into(), "musique".into(), "audio".into(), "lecteur".into(), "groove".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Calculatrice".to_string(),
            launch_target: "calc.exe".to_string(),
            is_uwp: false,
            keywords: vec!["calc".into(), "calcul".into(), "calculator".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Bloc-notes".to_string(),
            launch_target: "notepad.exe".to_string(),
            is_uwp: false,
            keywords: vec!["text".into(), "texte".into(), "notepad".into(), "editeur".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Explorateur de fichiers".to_string(),
            launch_target: "explorer.exe".to_string(),
            is_uwp: false,
            keywords: vec!["fichiers".into(), "explorer".into(), "dossier".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Terminal".to_string(),
            launch_target: "wt.exe".to_string(),
            is_uwp: false,
            keywords: vec!["terminal".into(), "console".into(), "cmd".into(), "powershell".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Paramètres".to_string(),
            launch_target: "ms-settings:".to_string(),
            is_uwp: true,
            keywords: vec!["settings".into(), "parametres".into(), "configuration".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Nettoyage de disque".to_string(),
            launch_target: "cleanmgr.exe".to_string(),
            is_uwp: false,
            keywords: vec!["nettoyage".into(), "clean".into(), "disque".into(), "cleanmgr".into(), "espace".into()],
        });
    }

    #[cfg(target_os = "macos")]
    {
        discovered.push(InstalledAppInfo {
            display_name: "Music".to_string(),
            launch_target: "Music".to_string(),
            is_uwp: false,
            keywords: vec!["music".into(), "musique".into(), "audio".into()],
        });
    }

    #[cfg(target_os = "linux")]
    {
        discovered.push(InstalledAppInfo {
            display_name: "Rhythmbox".to_string(),
            launch_target: "rhythmbox".to_string(),
            is_uwp: false,
            keywords: vec!["music".into(), "musique".into(), "audio".into()],
        });
    }

    let mut cache_write = APP_CACHE.write().unwrap();
    *cache_write = Some(AppCache {
        apps: discovered.clone(),
        last_scanned: Instant::now(),
    });

    discovered
}

/// Génère la liste des applications installées et détectées pour injection dans le prompt du LLM
pub fn get_detected_apps_prompt_context() -> String {
    let apps = get_or_scan_installed_apps();
    if apps.is_empty() {
        return String::new();
    }
    let mut names: Vec<String> = apps.into_iter().map(|a| a.display_name).collect();
    names.sort_by_key(|a| a.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

    format!(
        "\n[Applications installées et détectées sur ce système] :\n{}\n",
        names.join(", ")
    )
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
        }
    }

    Err(format!("Aucune application installée ne correspond à « {category} »."))
}

/// Résout et exécute l'application la plus certaine
pub fn resolve_and_launch_app(query: &str) -> Result<String, String> {
    let query_clean = normalize_token(query);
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
                return Ok(format!("Application « {} » lancée.", best_app.display_name));
            }
        }
    }

    // Si aucune application indexée n'a abouti, passage aux replis usuels par catégorie
    launch_os_category_fallback(query)
}