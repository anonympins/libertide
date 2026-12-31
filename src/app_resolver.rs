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
    pub description: Option<String>,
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
                    let (keywords, description) = derive_semantic_keywords_and_desc(&display_name);
                    apps.push(InstalledAppInfo {
                        display_name,
                        launch_target: path.to_string_lossy().to_string(),
                        is_uwp: false,
                        description,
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

        discovered.push(InstalledAppInfo {
            display_name: "Lecteur multimédia".to_string(),
            launch_target: "explorer.exe shell:AppsFolder\\Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".to_string(),
            is_uwp: true,
            description: Some("lecteur audio et vidéo local".to_string()),
            keywords: vec!["music".into(), "musique".into(), "audio".into(), "lecteur".into(), "groove".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Calculatrice".to_string(),
            launch_target: "calc.exe".to_string(),
            is_uwp: false,
            description: Some("calculs mathématiques et conversions".to_string()),
            keywords: vec!["calc".into(), "calcul".into(), "calculator".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Bloc-notes".to_string(),
            launch_target: "notepad.exe".to_string(),
            is_uwp: false,
            description: Some("éditeur de texte brut".to_string()),
            keywords: vec!["text".into(), "texte".into(), "notepad".into(), "editeur".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Explorateur de fichiers".to_string(),
            launch_target: "explorer.exe".to_string(),
            is_uwp: false,
            description: Some("gestion des dossiers et fichiers".to_string()),
            keywords: vec!["fichiers".into(), "explorer".into(), "dossier".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Terminal".to_string(),
            launch_target: "wt.exe".to_string(),
            is_uwp: false,
            description: Some("commandes windows".to_string()),
            keywords: vec!["terminal".into(), "console".into(), "cmd".into(), "powershell".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Paramètres".to_string(),
            launch_target: "ms-settings:".to_string(),
            is_uwp: true,
            description: Some("configuration du système, réseau, affichage et périphériques".to_string()),
            keywords: vec!["settings".into(), "parametres".into(), "configuration".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Photos".to_string(),
            launch_target: "ms-photos:".to_string(),
            is_uwp: true,
            description: Some("visualiseur d'images et galerie photos".to_string()),
            keywords: vec!["photo".into(), "photos".into(), "image".into(), "images".into(), "galerie".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Caméra".to_string(),
            launch_target: "microsoft.windows.camera:".to_string(),
            is_uwp: true,
            description: Some("webcam et enregistrement vidéo".to_string()),
            keywords: vec!["camera".into(), "camera".into(), "webcam".into(), "video".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Nettoyage de disque".to_string(),
            launch_target: "cleanmgr.exe".to_string(),
            is_uwp: false,
            description: Some("libération d'espace de stockage et purge des fichiers temporaires".to_string()),
            keywords: vec!["nettoyage".into(), "clean".into(), "disque".into(), "cleanmgr".into(), "espace".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Outil Capture".to_string(),
            launch_target: "ms-screenclip:".to_string(),
            is_uwp: true,
            description: Some("capture d'écran et annotations".to_string()),
            keywords: vec!["capture".into(), "screenshot".into(), "ecran".into(), "snip".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Courrier".to_string(),
            launch_target: "outlookmail:".to_string(),
            is_uwp: true,
            description: Some("messagerie e-mail et courriels".to_string()),
            keywords: vec!["mail".into(), "email".into(), "courrier".into(), "outlook".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Calendrier".to_string(),
            launch_target: "outlookcal:".to_string(),
            is_uwp: true,
            description: Some("agenda et calendrier d'événements".to_string()),
            keywords: vec!["agenda".into(), "calendrier".into(), "calendar".into(), "planning".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Météo".to_string(),
            launch_target: "bingweather:".to_string(),
            is_uwp: true,
            description: Some("prévisions météorologiques".to_string()),
            keywords: vec!["meteo".into(), "weather".into(), "temperature".into(), "previsions".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Horloge".to_string(),
            launch_target: "ms-clock:".to_string(),
            is_uwp: true,
            description: Some("alarmes, minuteurs, chronomètre et horloge".to_string()),
            keywords: vec!["alarme".into(), "horloge".into(), "minuteur".into(), "timer".into(), "chronometre".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Pense-bêtes".to_string(),
            launch_target: "ms-stickynotes:".to_string(),
            is_uwp: true,
            description: Some("notes adhésives et mémos rapides".to_string()),
            keywords: vec!["notes".into(), "pense-betes".into(), "memo".into(), "post-it".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Enregistreur de son".to_string(),
            launch_target: "ms-soundrecorder:".to_string(),
            is_uwp: true,
            description: Some("enregistrement audio et vocal au microphone".to_string()),
            keywords: vec!["dictaphone".into(), "enregistreur".into(), "audio".into(), "micro".into(), "voix".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Microsoft Store".to_string(),
            launch_target: "ms-windows-store:".to_string(),
            is_uwp: true,
            description: Some("téléchargement et installation d'applications et jeux".to_string()),
            keywords: vec!["store".into(), "magasin".into(), "applications".into(), "jeux".into()],
        });
        discovered.push(InstalledAppInfo {
            display_name: "Cartes".to_string(),
            launch_target: "bingmaps:".to_string(),
            is_uwp: true,
            description: Some("itinéraires, navigation GPS et cartes géographiques".to_string()),
            keywords: vec!["cartes".into(), "gps".into(), "itineraire".into(), "plan".into(), "maps".into()],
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
        });
        discovered.push(InstalledAppInfo {
            display_name: "Photos".to_string(),
            launch_target: "Photos".to_string(),
            is_uwp: false,
            description: Some("visualiseur d'images et galerie photos".to_string()),
            keywords: vec!["photo".into(), "photos".into(), "image".into(), "images".into()],
        });
    }

    let mut cache_write = APP_CACHE.write().unwrap();
    *cache_write = Some(AppCache {
        apps: discovered.clone(),
        last_scanned: Instant::now(),
    });

    discovered
}

/// Génère la liste des applications installées et détectées avec descriptions pour injection dans le prompt du LLM
pub fn get_detected_apps_prompt_context() -> String {
    let apps = get_or_scan_installed_apps();
    if apps.is_empty() {
        return String::new();
    }
    let mut map: std::collections::BTreeMap<String, &InstalledAppInfo> = std::collections::BTreeMap::new();
    for app in &apps {
        map.entry(app.display_name.to_lowercase()).or_insert(app);
    }

    let mut entries = Vec::new();
    for app in map.values() {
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

    format!(
        "\n[Applications installées et détectées sur ce système] :\n{}\n",
        entries.join(", ")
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
                return Ok(format!("Application « {} » lancée.", best_app.display_name));
            }
        }
    }

    // Si aucune application indexée n'a abouti, passage aux replis usuels par catégorie
    launch_os_category_fallback(query)
}