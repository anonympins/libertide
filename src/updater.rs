use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;
use crate::types::AgentEvent;

const GITHUB_REPO: &str = "anonympins/libertide";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    #[allow(dead_code)]
    pub tag_name: String,
    pub asset_url: String,
    pub asset_name: String,
    #[allow(dead_code)]
    pub release_notes: String,
}

/// Analyse la chaîne de version (ex: "v0.9.8" ou "0.9.8") en un tuple (majeur, mineur, correctif)
fn parse_version(v_str: &str) -> (u32, u32, u32) {
    let clean = v_str.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
    let mut parts = clean.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.split('-').next()).and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

/// Vérifie si la version distante est strictement plus récente que la version locale
pub fn is_newer_version(remote: &str, current: &str) -> bool {
    parse_version(remote) > parse_version(current)
}

/// Récupère les métadonnées de la dernière version publiée sur GitHub
pub fn fetch_latest_release(repo: Option<&str>) -> Result<Option<ReleaseInfo>, String> {
    let repo_buf;
    let target_repo = match repo {
        Some(r) => r,
        None => {
            repo_buf = std::env::var("LIBERTIDE_REPO")
                .or_else(|_| std::env::var("GITHUB_REPOSITORY"))
                .unwrap_or_else(|_| GITHUB_REPO.to_string());
            &repo_buf
        }
    };
    let api_url = format!("https://api.github.com/repos/{target_repo}/releases/latest");
    println!("[Mise à jour] Interrogation de GitHub Releases sur '{api_url}'...");

    let response = ureq::get(&api_url)
        .set("User-Agent", "Libertide-Updater")
        .set("Accept", "application/vnd.github.v3+json")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| {
            let err_msg = format!("Échec de communication avec GitHub ({api_url}) : {e}");
            eprintln!("[Mise à jour] {err_msg}");
            err_msg
        })?;

    let json: serde_json::Value = response
        .into_json()
        .map_err(|e| {
            let err_msg = format!("Réponse JSON invalide reçue de GitHub : {e}");
            eprintln!("[Mise à jour] {err_msg}");
            err_msg
        })?;

    let tag_name = json["tag_name"]
        .as_str()
        .ok_or_else(|| {
            let err_msg = "Propriété tag_name absente dans la réponse GitHub".to_string();
            eprintln!("[Mise à jour] {err_msg}");
            err_msg
        })?
        .to_string();

    let remote_version = tag_name.trim().trim_start_matches(|c: char| !c.is_ascii_digit()).to_string();
    println!(
        "[Mise à jour] Version distante détectée : {} (version locale : v{})",
        tag_name, CURRENT_VERSION
    );

    if !is_newer_version(&remote_version, CURRENT_VERSION) {
        println!("[Mise à jour] Le logiciel est déjà à jour (v{}).", CURRENT_VERSION);
        return Ok(None);
    }
    println!("[Mise à jour] ✨ Nouvelle version distante disponible : v{} !", remote_version);

    let release_notes = json["body"].as_str().unwrap_or("").to_string();
    let assets = json["assets"]
        .as_array()
        .ok_or_else(|| {
            let err_msg = "Aucun fichier attaché à cette release".to_string();
            eprintln!("[Mise à jour] {err_msg}");
            err_msg
        })?;

    // Filtrage de l'asset adapté à l'OS hôte
    #[cfg(target_os = "macos")]
    let target_keywords = ["macos", "darwin", "apple"];
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let target_keywords = ["linux", "x86_64", ".tar.gz", ".AppImage"];

    let mut best_asset = None;
    for asset in assets {
        let name = asset["name"].as_str().unwrap_or("").to_lowercase();
        let url = asset["browser_download_url"].as_str().unwrap_or("");
        if url.is_empty() {
            continue;
        }

        #[cfg(windows)]
        if name.ends_with(".exe") || (name.contains("windows") && name.ends_with(".zip")) {
            best_asset = Some((url.to_string(), asset["name"].as_str().unwrap_or("libertide.exe").to_string()));
            break;
        }

        #[cfg(not(windows))]
        if target_keywords.iter().any(|k| name.contains(k)) {
            best_asset = Some((url.to_string(), asset["name"].as_str().unwrap_or("libertide").to_string()));
            break;
        }
    }

    let (asset_url, asset_name) = best_asset.ok_or_else(|| {
        let err_msg = format!("Aucun exécutable compatible trouvé dans la release {tag_name}");
        eprintln!("[Mise à jour] {err_msg}");
        err_msg
    })?;

    Ok(Some(ReleaseInfo {
        version: remote_version,
        tag_name,
        asset_url,
        asset_name,
        release_notes,
    }))
}

/// Télécharge l'asset de mise à jour avec notification de progression
pub fn download_update_asset(
    release: &ReleaseInfo,
    event_sender: Option<Sender<AgentEvent>>,
) -> Result<PathBuf, String> {
    let temp_dir = std::env::temp_dir();
    let target_path = temp_dir.join(format!("libertide_update_{}", release.asset_name));
    println!(
        "[Mise à jour] Début du téléchargement de '{}' vers '{}'...",
        release.asset_url,
        target_path.display()
    );

    let resp = ureq::get(&release.asset_url)
        .set("User-Agent", "Libertide-Updater")
        .timeout(Duration::from_secs(300))
        .call()
        .map_err(|e| {
            let err_msg = format!("Erreur lors du téléchargement : {e}");
            eprintln!("[Mise à jour] {err_msg}");
            err_msg
        })?;

    let total_bytes = resp
        .header("content-length")
        .and_then(|l| l.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&target_path)
        .map_err(|e| format!("Impossible de créer le fichier temporaire : {e}"))?;

    let mut downloaded: u64 = 0;
    let mut buffer = [0u8; 16384];
    let start_time = std::time::Instant::now();

    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| format!("Erreur de lecture réseau : {e}"))?;
        if n == 0 {
            break;
        }

        use std::io::Write;
        file.write_all(&buffer[..n])
            .map_err(|e| format!("Erreur d'écriture disque : {e}"))?;
        downloaded += n as u64;

        if let Some(ref tx) = event_sender {
            let elapsed = start_time.elapsed().as_secs_f32().max(0.01);
            let speed = (downloaded as f32 / 1_048_576.0) / elapsed;
            let percent = if total_bytes > 0 {
                (downloaded as f32 / total_bytes as f32) * 100.0
            } else {
                0.0
            };

            let _ = tx.send(AgentEvent::DownloadProgress {
                label: format!("Mise à jour Libertide v{}", release.version),
                percent,
                downloaded_mb: downloaded as f32 / 1_048_576.0,
                total_mb: total_bytes as f32 / 1_048_576.0,
                speed_mb_s: speed,
            });
        }
    }

    if let Some(ref tx) = event_sender {
        let elapsed = start_time.elapsed().as_secs_f32().max(0.01);
        let speed = (downloaded as f32 / 1_048_576.0) / elapsed;
        let mb = downloaded as f32 / 1_048_576.0;
        let _ = tx.send(AgentEvent::DownloadProgress {
            label: format!("Mise à jour Libertide v{}", release.version),
            percent: 100.0,
            downloaded_mb: mb,
            total_mb: mb,
            speed_mb_s: speed,
        });
    }

    println!(
        "[Mise à jour] Téléchargement terminé avec succès ({:.2} Mo reçus).",
        downloaded as f32 / 1_048_576.0
    );
    Ok(target_path)
}

/// Remplace atomiquement l'exécutable courant par le binaire mis à jour
pub fn apply_update_from_file(new_binary_path: &Path) -> Result<(), String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Impossible de déterminer l'exécutable actuel : {e}"))?;

    println!(
        "[Mise à jour] Remplacement de l'exécutable courant '{}' par '{}'...",
        current_exe.display(),
        new_binary_path.display()
    );
    #[cfg(windows)]
    {
        // Sur Windows NTFS, un exécutable actif peut être renommé mais pas tronqué directement
        let old_exe = current_exe.with_extension("exe.old");
        if old_exe.exists() {
            let _ = std::fs::remove_file(&old_exe);
        }

        std::fs::rename(&current_exe, &old_exe)
            .map_err(|e| format!("Échec du renommage de l'exécutable courant : {e}"))?;

        if let Err(e) = std::fs::copy(new_binary_path, &current_exe) {
            // Restauration de sécurité en cas d'erreur de copie
            let _ = std::fs::rename(&old_exe, &current_exe);
            return Err(format!("Échec de l'installation du nouveau binaire : {e}"));
        }

        let _ = std::fs::remove_file(new_binary_path);
    }

    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        let _ = std::fs::set_permissions(new_binary_path, perms);

        let old_exe = current_exe.with_extension("old");
        if old_exe.exists() {
            let _ = std::fs::remove_file(&old_exe);
        }
        let _ = std::fs::rename(&current_exe, &old_exe);

        if let Err(e) = std::fs::rename(new_binary_path, &current_exe) {
            let _ = std::fs::rename(&old_exe, &current_exe);
            return Err(format!("Échec du remplacement de l'exécutable : {e}"));
        }
    }

    println!("[Mise à jour] Remplacement du binaire terminé avec succès.");
    Ok(())
}

/// Lance une vérification asynchrone en arrière-plan sans bloquer le fil principal
pub fn spawn_background_update_check(event_sender: Sender<AgentEvent>) {
    println!("[Mise à jour] Planification du contrôle des releases GitHub (v{} locale)...", CURRENT_VERSION);
    std::thread::Builder::new()
        .name("github_update_checker".to_string())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            println!("[Mise à jour] Lancement de la vérification périodique en arrière-plan...");
            match fetch_latest_release(None) {
                Ok(Some(release)) => {
                    println!("[Mise à jour] Notification UI transmise pour la version v{}", release.version);
                    let msg = format!(
                        "✨ Nouvelle version disponible : **v{}** (actuelle : v{}).\nSouhaitez-vous installer la mise à jour maintenant ?",
                        release.version, CURRENT_VERSION
                    );
                    let _ = event_sender.send(AgentEvent::ReplaceNarration {
                        text: msg,
                        quick_suggestions: vec![
                            crate::types::QuickSuggestionItem::Text("Mettre à jour Libertide".to_string()),
                            crate::types::QuickSuggestionItem::Text("Plus tard".to_string()),
                        ],
                    });
                }
                Ok(None) => {
                    println!("[Mise à jour] Vérification terminée : l'application est à jour.");
                }
                Err(e) => {
                    eprintln!("[Mise à jour] Échec de la vérification automatique : {e}");
                }
            }
        })
        .ok();
}