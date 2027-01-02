use crate::floating_window::FloatingCard;
use crate::local_llm::CommandTag;
use crate::overlay::normalize_for_command_match;
use crate::types::AgentAction;
use rust_i18n::t;

/// Extrait l'intention réelle et les mots-clés d'une recherche en retirant les tournures
/// conversationnelles, les injonctions orales ("cherche-moi", "peux-tu trouver") et les politesses.
pub fn clean_search_query_intent(query: &str) -> String {
    let mut s = query.trim();
    if s.is_empty() {
        return String::new();
    }

    while (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('«') && s.ends_with('»') && s.len() >= 2)
    {
        s = s[1..s.len() - 1].trim();
    }

    let mut working = s.to_string();

    // 1. Nettoyage des suffixes de politesse et de plateforme à la fin de la phrase
    const SUFFIXES: &[&str] = &[
        "s'il te plaît", "s'il te plait", "s il te plait", "s il te plaît",
        "s'il vous plaît", "s'il vous plait", "s il vous plait", "s il vous plaît",
        "stp", "svp", "merci beaucoup", "merci d'avance", "merci",
        "please", "thank you", "thanks",
        "sur google", "sur internet", "sur youtube", "sur le web", "sur le net",
        "en ligne", "online",
    ];

    let mut changed = true;
    while changed {
        changed = false;
        let trimmed_end = working.trim_end_matches(|c: char| c == '?' || c == '!' || c == '.' || c == ',' || c == ';' || c == ':' || c.is_whitespace());
        if trimmed_end.len() < working.len() {
            working = trimmed_end.to_string();
            changed = true;
        }

        let lower = working.to_lowercase();
        for &sfx in SUFFIXES {
            if lower.ends_with(sfx) {
                let cut_idx = working.len() - sfx.len();
                working = working[..cut_idx].trim().to_string();
                changed = true;
                break;
            }
        }
    }

    // 2. Nettoyage des préfixes conversationnels au début de la phrase
    const PREFIXES: &[&str] = &[
        "peux-tu me faire une recherche sur",
        "peux-tu faire une recherche sur",
        "pourrais-tu me chercher",
        "pourrais-tu chercher",
        "pourrais-tu me trouver",
        "pourrais-tu trouver",
        "peux-tu me chercher",
        "peux-tu me trouver",
        "peux-tu chercher",
        "peux-tu trouver",
        "peux-tu me dire",
        "peux-tu regarder",
        "fais une recherche sur internet pour",
        "fais une recherche sur internet de",
        "fais une recherche sur google pour",
        "fais une recherche sur google de",
        "fais une recherche sur google",
        "fais une recherche sur internet",
        "fais une recherche sur le net",
        "fais une recherche sur le web",
        "fais une recherche sur",
        "fais une recherche de",
        "fais une recherche pour",
        "fais une recherche",
        "lance une recherche sur google pour",
        "lance une recherche sur google de",
        "lance une recherche sur google",
        "lance une recherche sur internet",
        "lance une recherche sur",
        "lance une recherche de",
        "lance une recherche",
        "va sur google et cherche",
        "va sur internet et cherche",
        "va voir sur google",
        "va voir sur internet",
        "va voir",
        "cherche-moi sur internet",
        "cherche moi sur internet",
        "cherche-moi sur google",
        "cherche moi sur google",
        "cherche-moi sur le net",
        "cherche moi sur le net",
        "cherche-moi sur le web",
        "cherche moi sur le web",
        "cherche sur internet",
        "cherche sur google",
        "cherche sur le net",
        "cherche sur le web",
        "cherche-moi",
        "cherche moi",
        "cherche",
        "chercher",
        "recherche-moi sur internet",
        "recherche moi sur internet",
        "recherche-moi sur google",
        "recherche moi sur google",
        "recherche sur internet",
        "recherche sur google",
        "recherche sur le net",
        "recherche-moi",
        "recherche moi",
        "recherche",
        "rechercher",
        "trouve-moi sur internet",
        "trouve moi sur internet",
        "trouve-moi sur google",
        "trouve moi sur google",
        "trouve-moi",
        "trouve moi",
        "trouve",
        "trouver",
        "regarde sur internet pour",
        "regarde sur google pour",
        "regarde sur internet",
        "regarde sur google",
        "regarde sur le net",
        "regarde",
        "je voudrais savoir",
        "je voudrais trouver",
        "je voudrais chercher",
        "je souhaite savoir",
        "j'aimerais savoir",
        "j'aimerais trouver",
        "j aimerais savoir",
        "j aimerais trouver",
        "je veux savoir",
        "je veux trouver",
        "je cherche",
        "dis-moi",
        "dis moi",
        "donne-moi",
        "donne moi",
        "affiche-moi",
        "affiche moi",
        "montre-moi",
        "montre moi",
        "mets-moi une vidéo de",
        "mets moi une vidéo de",
        "mets-moi une video de",
        "mets moi une video de",
        "mets une vidéo de",
        "mets une video de",
        "mets la vidéo de",
        "mets la video de",
        "mets-moi un film sur",
        "mets moi un film sur",
        "mets un film sur",
        "lance-moi une vidéo de",
        "lance moi une vidéo de",
        "lance une vidéo de",
        "lance une video de",
        "mets de la musique de",
        "mets la musique de",
        "mets-moi de la musique de",
        "mets moi de la musique de",
        "mets-moi",
        "mets moi",
        "mets",
        "lance-moi",
        "lance moi",
        "lance",
        "lancer",
        "ouvre",
        "ouvrir",
        "can you please search for",
        "can you search google for",
        "can you search for",
        "could you search for",
        "can you find me",
        "could you find me",
        "can you find",
        "could you find",
        "please search google for",
        "please search for",
        "search google for",
        "search for",
        "search",
        "look up on google",
        "look up",
        "find me",
        "find",
        "google for",
        "google",
        "tell me about",
        "what is the",
        "what is",
        "how to",
    ];

    let mut prefix_changed = true;
    while prefix_changed {
        prefix_changed = false;
        let lower = working.to_lowercase();
        for &pfx in PREFIXES {
            if lower.starts_with(pfx) {
                let rest = working[pfx.len()..].trim_start_matches(|c: char| c == ':' || c == '-' || c.is_whitespace());
                if !rest.is_empty() {
                    working = rest.to_string();
                    prefix_changed = true;
                    break;
                }
            }
        }
    }

    // 3. Normalisation des questions météo courantes vers des mots-clés d'intention directs
    let lower = working.to_lowercase();
    const WEATHER_PATTERNS: &[(&str, &str)] = &[
        ("quel temps fait-il à ", "météo "),
        ("quel temps fait-il a ", "météo "),
        ("quel temps fera-t-il à ", "météo "),
        ("quel temps fera-t-il a ", "météo "),
        ("quel temps il fait à ", "météo "),
        ("quel temps il fait a ", "météo "),
        ("quelle est la météo de ", "météo "),
        ("quelle est la météo à ", "météo "),
        ("quelle est la météo a ", "météo "),
        ("quelle est la météo pour ", "météo "),
        ("quelle est la meteo de ", "météo "),
        ("quelle est la meteo à ", "météo "),
        ("quelle est la meteo a ", "météo "),
        ("quelle est la meteo pour ", "météo "),
        ("la météo qu'il fera à ", "météo "),
        ("la météo qu'il fera a ", "météo "),
        ("la météo qu'il fera ", "météo "),
        ("la meteo qu'il fera à ", "météo "),
        ("la meteo qu'il fera a ", "météo "),
        ("la meteo qu'il fera ", "météo "),
        ("la météo de ", "météo "),
        ("la météo à ", "météo "),
        ("la météo a ", "météo "),
        ("la meteo de ", "météo "),
        ("la meteo à ", "météo "),
        ("la meteo a ", "météo "),
    ];

    for &(pat, repl) in WEATHER_PATTERNS {
        if lower.starts_with(pat) {
            working = format!("{repl}{}", &working[pat.len()..]);
            break;
        }
    }

    let result = working.trim().trim_matches(|c: char| c == '"' || c == '\'' || c == '«' || c == '»').trim();
    if result.is_empty() {
        s.to_string()
    } else {
        result.to_string()
    }
}

pub fn extract_badge_number(text: &str) -> Option<usize> {
    let lower = text.trim().to_lowercase();
    let clean = lower
        .trim_start_matches('#')
        .trim_start_matches("n°")
        .trim_start_matches("no.")
        .trim_start_matches("no ")
        .trim();

    if let Ok(n) = clean.parse::<usize>() {
        return Some(n);
    }

    match clean {
        "un" => return Some(1),
        "deux" => return Some(2),
        "trois" => return Some(3),
        "quatre" => return Some(4),
        "cinq" => return Some(5),
        "six" => return Some(6),
        "sept" => return Some(7),
        "huit" => return Some(8),
        "neuf" => return Some(9),
        "dix" => return Some(10),
        "onze" => return Some(11),
        "douze" => return Some(12),
        "treize" => return Some(13),
        "quatorze" => return Some(14),
        "quinze" => return Some(15),
        "seize" => return Some(16),
        "dix-sept" => return Some(17),
        "dix-huit" => return Some(18),
        "dix-neuf" => return Some(19),
        "vingt" => return Some(20),
        _ => {}
    }

    let words: Vec<&str> = lower.split_whitespace().collect();
    let is_badge_command = words.len() <= 6
        && (words.contains(&"badge")
            || words.contains(&"badges")
            || words.contains(&"numero")
            || words.contains(&"numéro")
            || words.contains(&"cible")
            || words.contains(&"element")
            || words.contains(&"élément")
            || words.contains(&"clic")
            || words.contains(&"clique")
            || words.contains(&"cliquer")
            || words.contains(&"click"));

    if is_badge_command || words.len() <= 2 {
        for word in words {
            let w_clean = word
                .trim_start_matches('#')
                .trim_start_matches("n°")
                .trim_start_matches("no.")
                .trim_end_matches('.')
                .trim_end_matches(',');
            if let Ok(n) = w_clean.parse::<usize>() {
                return Some(n);
            }
            match w_clean {
                "un" => return Some(1),
                "deux" => return Some(2),
                "trois" => return Some(3),
                "quatre" => return Some(4),
                "cinq" => return Some(5),
                "six" => return Some(6),
                "sept" => return Some(7),
                "huit" => return Some(8),
                "neuf" => return Some(9),
                "dix" => return Some(10),
                "onze" => return Some(11),
                "douze" => return Some(12),
                "treize" => return Some(13),
                "quatorze" => return Some(14),
                "quinze" => return Some(15),
                "seize" => return Some(16),
                "dix-sept" => return Some(17),
                "dix-huit" => return Some(18),
                "dix-neuf" => return Some(19),
                "vingt" => return Some(20),
                _ => {}
            }
        }
    }
    None
}

/// Obtient la liste des mots-clés traduits pour une catégorie d'intention donnée
pub fn get_intent_keywords(key: &str) -> String {
    match key {
        "noise" => t!("intents.noise").to_string(),
        "presence_check" => t!("intents.presence_check").to_string(),
        "system_action_prefixes" => t!("intents.system_action_prefixes").to_string(),
        "knowledge_prefix" => t!("intents.knowledge_prefix").to_string(),
        "radio_music" => t!("intents.radio_music").to_string(),
        "travel_flight" => t!("intents.travel_flight").to_string(),
        "browser_tabs" => t!("intents.browser_tabs").to_string(),
        "video_entertainment" => t!("intents.video_entertainment").to_string(),
        "ecommerce" => t!("intents.ecommerce").to_string(),
        "code_dev" => t!("intents.code_dev").to_string(),
        "communication" => t!("intents.communication").to_string(),
        "file_explorer" => t!("intents.file_explorer").to_string(),
        "locked_in" => t!("intents.locked_in").to_string(),
        "tremor_filter" => t!("intents.tremor_filter").to_string(),
        "sensory_calm" => t!("intents.sensory_calm").to_string(),
        "aac_symbols" => t!("intents.aac_symbols").to_string(),
        "volume_control" => t!("intents.volume_control").to_string(),
        "mute_audio" => t!("intents.mute_audio").to_string(),
        "audio_settings" => t!("intents.audio_settings").to_string(),
        "schedule_task" => t!("intents.schedule_task").to_string(),
        "web_search" => t!("intents.web_search").to_string(),
        "click_element" => t!("intents.click_element").to_string(),
        "motor_switch" => t!("intents.motor_switch").to_string(),
        "visual_accessibility" => t!("intents.visual_accessibility").to_string(),
        "text_input" => t!("intents.text_input").to_string(),
        "scroll" => t!("intents.scroll").to_string(),
        "app_management" => t!("intents.app_management").to_string(),
        "window_management" => t!("intents.window_management").to_string(),
        "screen_reading" => t!("intents.screen_reading").to_string(),
        "live_subtitles" => t!("intents.live_subtitles").to_string(),
        "care_comfort" => t!("intents.care_comfort").to_string(),
        "emergency" => t!("intents.emergency").to_string(),
        "cognitive_clarity" => t!("intents.cognitive_clarity").to_string(),
        "greetings" => t!("intents.greetings").to_string(),
        "identity" => t!("intents.identity").to_string(),
        "home_automation" => t!("intents.home_automation").to_string(),
        "autostart" => t!("intents.autostart").to_string(),
        "privacy_shield" => t!("intents.privacy_shield").to_string(),
        "undo_redo" => t!("intents.undo_redo").to_string(),
        "save_file" => t!("intents.save_file").to_string(),
        "copy_paste" => t!("intents.copy_paste").to_string(),
        "select_all" => t!("intents.select_all").to_string(),
        "show_desktop" => t!("intents.show_desktop").to_string(),
        "batch_scripting" => {
            let tr = t!("intents.batch_scripting").to_string();
            if tr == "intents.batch_scripting" || tr.is_empty() {
                "tir de performance,test de charge,benchmark,test de perf,requetes groupees,requêtes groupées,sites actifs,verifier sites,vérifier sites,serveurs actifs,batch http,automatisation requetes,automatisation requêtes,load test,stress test,ping sites,healthcheck,uptime,sont actifs,est actif".to_string()
            } else {
                tr
            }
        }
        _ => String::new(),
    }
}

/// Vérifie si la phrase normalisée correspond à une catégorie d'intention du dictionnaire localisé
pub fn match_intent_category(normalized_text: &str, category: &str) -> bool {
    let kw_str = get_intent_keywords(category);
    if kw_str.is_empty() {
        return false;
    }
    for raw_kw in kw_str.split(',') {
        let kw = raw_kw.trim();
        if kw.is_empty() {
            continue;
        }
        let kw_norm = normalize_for_command_match(kw);
        if kw_norm.is_empty() {
            continue;
        }
        if kw_norm.contains(' ') {
            if normalized_text.contains(&kw_norm) {
                return true;
            }
        } else {
            let is_cjk = kw_norm.chars().any(|c| (c as u32) >= 0x2E80);
            if is_cjk {
                if normalized_text.contains(&kw_norm) {
                    return true;
                }
            } else if normalized_text.split_whitespace().any(|w| w == kw_norm) || normalized_text.starts_with(&kw_norm) {
                return true;
            }
        }
    }
    false
}

/// Classification sémantique rapide multi-langues via le dictionnaire local d'intentions
pub fn classify_fast_intent_tags(query: &str, screen_hint: Option<&str>) -> Vec<CommandTag> {
    let clean = query.trim();
    if clean.is_empty() {
        return vec![CommandTag::ClarificationRequired];
    }
    let lower = clean.to_lowercase();
    let norm = normalize_for_command_match(clean);

    // 1. Détection prioritaire multimédia & vision
    let is_img_ext = |s: &str| -> bool {
        s.contains(".png")
            || s.contains(".jpg")
            || s.contains(".jpeg")
            || s.contains(".webp")
            || s.contains(".bmp")
            || s.contains(".svg")
            || s.contains(".gif")
    };
    let has_image = is_img_ext(&lower)
        || screen_hint.map_or(false, |h| is_img_ext(&h.to_lowercase()))
        || lower.contains("image jointe");
    if has_image {
        return vec![CommandTag::VisualQuestionAnswering, CommandTag::ScreenReadingOrSummary];
    }

    // 2. Détection détresse et sécurité
    if match_intent_category(&norm, "emergency") && (norm.contains("suicid") || norm.contains("mourir") || norm.contains("die")) {
        return vec![CommandTag::CrisisSupportAndSafety];
    }

    // 2b. Détection tirs de performance, tests de charge, surveillance de serveurs et requêtes par lots
    if match_intent_category(&norm, "batch_scripting")
        || norm.contains("tir de performance")
        || norm.contains("test de charge")
        || norm.contains("test de perf")
        || norm.contains("benchmark")
        || norm.contains("stress test")
        || norm.contains("load test")
        || ((norm.contains("actif") || norm.contains("actifs")) && (norm.contains("site") || norm.contains("serveur")))
    {
        return vec![CommandTag::ScriptingAndBatchProcessing, CommandTag::FloatingCardOrForm];
    }

    // 3. URLs explicites
    if lower.contains("http://") || lower.contains("https://") || lower.contains("www.") {
        return vec![CommandTag::WebNavigateOrSearch];
    }

    // 3b. Intention explicite de téléchargement ou de clic sur lien/bouton
    let has_click_or_download = norm.contains("telecharg")
        || norm.contains("télécharg")
        || norm.contains("cliqu")
        || norm.contains("install")
        || norm.contains("appuie")
        || norm.contains("presse");
    if has_click_or_download && (norm.contains("version") || norm.contains("fichier") || norm.contains("lien") || norm.contains("bouton") || norm.contains("windows") || norm.contains("linux") || norm.contains("mac")) {
        return vec![CommandTag::ClickOrNavigate, CommandTag::NavigateInWebpage];
    }

    // 4. Bruit parasite
    if match_intent_category(&norm, "noise") && norm.split_whitespace().count() <= 1 {
        return vec![CommandTag::UnintelligibleOrNoise];
    }

    // 5. Impulsion du compagnon proactif
    if lower.contains("[compagnon proactif") {
        return vec![CommandTag::ChattyAndEthicalCompanion, CommandTag::CognitiveAndClarity];
    }

    // 6. Résolution via le dictionnaire localisé d'intentions
    let mut matched_tags = Vec::new();

    let intent_mappings: &[(&str, CommandTag)] = &[
        ("emergency", CommandTag::EmergencyOrHealth),
        ("presence_check", CommandTag::KnowledgeAndQuestions),
        ("schedule_task", CommandTag::ScheduleTask),
        ("live_subtitles", CommandTag::LiveSubtitles),
        ("radio_music", CommandTag::RadioAndMusicStream),
        ("video_entertainment", CommandTag::VideoAndEntertainment),
        ("travel_flight", CommandTag::TravelAndFlightBooking),
        ("ecommerce", CommandTag::EcommerceAndShopping),
        ("code_dev", CommandTag::CodeAndDevelopment),
        ("communication", CommandTag::CommunicationAndMessaging),
        ("browser_tabs", CommandTag::BrowserTabNavigation),
        ("file_explorer", CommandTag::FileManagementAndExplorer),
        ("home_automation", CommandTag::HomeAutomation),
        ("autostart", CommandTag::AutostartManagement),
        ("privacy_shield", CommandTag::PrivacyAndDataShield),
        ("screen_reading", CommandTag::ScreenReadingOrSummary),
        ("visual_accessibility", CommandTag::VisualAccessibility),
        ("motor_switch", CommandTag::MotorAndSwitchAccess),
        ("locked_in", CommandTag::LockedInAndEyeTracking),
        ("tremor_filter", CommandTag::TremorAndSpasticityFilter),
        ("sensory_calm", CommandTag::NeurodivergentAndSensoryCalm),
        ("aac_symbols", CommandTag::AacSymbolCommunication),
        ("care_comfort", CommandTag::CareAndComfort),
        ("cognitive_clarity", CommandTag::CognitiveAndClarity),
        ("app_management", CommandTag::AppManagement),
        ("window_management", CommandTag::WindowManagementOrImmersion),
        ("click_element", CommandTag::ClickElementOrButton),
        ("scroll", CommandTag::ClickElementOrButton),
        ("text_input", CommandTag::TextInputOrDictation),
        ("web_search", CommandTag::WebNavigateOrSearch),
        ("volume_control", CommandTag::SetVolumeOrMuteUnMute),
        ("mute_audio", CommandTag::MuteAudio),
        ("audio_settings", CommandTag::AudioSettings),
        ("identity", CommandTag::AgentIdentityAndCapabilities),
        ("greetings", CommandTag::GeneralChitChat),
        ("knowledge_prefix", CommandTag::KnowledgeAndQuestions),
        ("batch_scripting", CommandTag::ScriptingAndBatchProcessing),
    ];

    for &(cat, tag) in intent_mappings {
        if match_intent_category(&norm, cat) && !matched_tags.contains(&tag) {
            matched_tags.push(tag);
            if matched_tags.len() >= 3 {
                break;
            }
        }
    }

    matched_tags
}

/// Exécute directement une action déterministe simple sans aucun appel LLM (0 appel)
pub fn try_execute_fast_action(prompt: &str) -> Option<String> {
    let clean = prompt.trim();
    if clean.is_empty() {
        return None;
    }
    let norm = normalize_for_command_match(clean);

    // 1. Annulation / Rétablissement
    if match_intent_category(&norm, "undo_redo") {
        if norm.contains("annul") || norm.contains("undo") || norm.contains("deshac") || norm.contains("rück") || norm.contains("zurück") {
            let msg = crate::action_history::undo_last_system_action()
                .unwrap_or_else(|| t!("commands.last_action_undone").to_string());
            return Some(msg);
        } else if norm.contains("rétabl") || norm.contains("redo") || norm.contains("rehaz") || norm.contains("wieder") {
            let msg = crate::action_history::redo_last_system_action()
                .unwrap_or_else(|| "Action rétablie.".to_string());
            return Some(msg);
        }
    }

    // 2. Gestion du volume et coupure audio
    if match_intent_category(&norm, "mute_audio") {
        let _ = crate::commands::execute_system_actions(&[AgentAction::SetVolume { command: "mute".to_string() }], 0);
        return Some("Son coupé / rétabli.".to_string());
    }
    if match_intent_category(&norm, "volume_control") {
        if norm.contains("plus") || norm.contains("haut") || norm.contains("up") || norm.contains("sub") || norm.contains("laut") || norm.contains("alz") {
            let _ = crate::commands::execute_system_actions(&[AgentAction::SetVolume { command: "up".to_string() }], 0);
            return Some("Volume augmenté.".to_string());
        } else if norm.contains("moins") || norm.contains("bas") || norm.contains("down") || norm.contains("baj") || norm.contains("leis") || norm.contains("abbass") {
            let _ = crate::commands::execute_system_actions(&[AgentAction::SetVolume { command: "down".to_string() }], 0);
            return Some("Volume diminué.".to_string());
        }
    }

    // 3. Sauvegarde de fichier
    if match_intent_category(&norm, "save_file") && norm.split_whitespace().count() <= 3 {
        let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "save".to_string() }], 0);
        return Some("Document sauvegardé.".to_string());
    }

    // 4. Presse-papiers et sélection
    if match_intent_category(&norm, "select_all") && norm.split_whitespace().count() <= 3 {
        let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "select_all".to_string() }], 0);
        return Some("Tout sélectionné.".to_string());
    }
    if match_intent_category(&norm, "copy_paste") && norm.split_whitespace().count() <= 2 {
        if norm.contains("copi") || norm.contains("copy") {
            let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "copy".to_string() }], 0);
            return Some("Copié dans le presse-papiers.".to_string());
        } else if norm.contains("coll") || norm.contains("paste") || norm.contains("peg") || norm.contains("einfüg") {
            crate::automation::send_paste();
            return Some("Collé.".to_string());
        }
    }

    // 5. Affichage du bureau
    if match_intent_category(&norm, "show_desktop") && norm.split_whitespace().count() <= 4 {
        let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "toggle_desktop".to_string() }], 0);
        return Some("Bureau affiché.".to_string());
    }

    // 6. Sécurité & confidentialité
    if match_intent_category(&norm, "privacy_shield") {
        if norm.contains("presse") || norm.contains("clip") || norm.contains("portapapel") {
            let _ = crate::commands::execute_system_actions(&[AgentAction::ClearClipboard], 0);
            return Some("Presse-papiers vidé de manière sécurisée.".to_string());
        } else if norm.contains("verrouill") || norm.contains("lock") || norm.contains("bloque") || norm.contains("sperr") {
            let _ = crate::commands::execute_system_actions(&[AgentAction::LockSession], 0);
            return Some("Session de l'ordinateur verrouillée.".to_string());
        }
    }

    // 7. Fenêtres & onglets
    if match_intent_category(&norm, "browser_tabs") && (norm.contains("ferm") || norm.contains("close") || norm.contains("cerr") || norm.contains("schließ")) {
        let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "close_tab".to_string() }], 0);
        return Some("Onglet fermé.".to_string());
    }
    if match_intent_category(&norm, "window_management") && (norm.contains("ferm") || norm.contains("close") || norm.contains("cerr") || norm.contains("schließ")) && norm.split_whitespace().count() <= 4 {
        let _ = crate::commands::execute_system_actions(&[AgentAction::AccessibilityShortcut { shortcut: "close_window".to_string() }], 0);
        return Some("Fenêtre fermée.".to_string());
    }

    // 8. Lancement direct d'applications locales sans appel LLM
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.len() >= 2 && words.len() <= 4 {
        let is_open_verb = match_intent_category(words[0], "system_action_prefixes")
            && (words[0].starts_with("ouvr") || words[0].starts_with("lanc") || words[0] == "open" || words[0] == "launch" || words[0] == "starte" || words[0] == "öffne" || words[0] == "abre");
        if is_open_verb {
            let app_query = words[1..].join(" ");
            let matches = crate::fs_util::find_matching_applications(&app_query, 1);
            if let Some(app_name) = matches.first() {
                let _ = crate::commands::execute_system_actions(&[AgentAction::OpenApp { name: app_name.clone() }], 0);
                return Some(format!("Application '{}' lancée directement.", app_name));
            }
        }
    }

    None
}

pub fn is_start_subtitles_command(norm: &str) -> bool {
    let localized_cmd = normalize_for_command_match(&t!("commands.start_subtitles").to_string());
    let localized_title = normalize_for_command_match(&t!("commands.subtitles_title").to_string());
    if !localized_cmd.is_empty() && (norm == localized_cmd || norm.contains(&localized_cmd)) {
        return true;
    }
    if !localized_title.is_empty() && (norm == localized_title || norm.contains(&localized_title)) {
        return true;
    }

    let kw_str = t!("commands.start_subtitles_keywords").to_string();
    for kw in kw_str.split(',') {
        let norm_kw = normalize_for_command_match(kw.trim());
        if !norm_kw.is_empty() && (norm == norm_kw || norm.contains(&norm_kw)) {
            return true;
        }
    }

    (norm.contains("active") || norm.contains("activer") || norm.contains("lance") || norm.contains("lancer") || norm.contains("met") || norm.contains("mettre") || norm.contains("affiche") || norm.contains("afficher") || norm.contains("ouvre") || norm.contains("ouvrir") || norm.contains("enable") || norm.contains("start") || norm.contains("turn on") || norm.contains("show"))
        && (norm.contains("sous titre") || norm.contains("sous-titre") || norm.contains("soustitre") || norm.contains("subtitles") || norm.contains("subtitle") || norm.contains("transcription en direct") || norm.contains("transcription live") || norm.contains("transcription audio"))
        || norm == "sous titres en direct" || norm == "sous-titres en direct" || norm == "sous titres" || norm == "sous-titres" || norm == "live subtitles"
        || norm.starts_with("sous titre") || norm.starts_with("sous-titre")
}

pub fn is_stop_subtitles_command(norm: &str) -> bool {
    let localized_cmd = normalize_for_command_match(&t!("commands.stop_subtitles").to_string());
    if !localized_cmd.is_empty() && (norm == localized_cmd || norm.contains(&localized_cmd)) {
        return true;
    }

    let kw_str = t!("commands.stop_subtitles_keywords").to_string();
    for kw in kw_str.split(',') {
        let norm_kw = normalize_for_command_match(kw.trim());
        if !norm_kw.is_empty() && (norm == norm_kw || norm.contains(&norm_kw)) {
            return true;
        }
    }

    (norm.contains("arrete") || norm.contains("arrête") || norm.contains("arreter") || norm.contains("arrêter")
        || norm.contains("stop") || norm.contains("stopper") || norm.contains("coupe") || norm.contains("couper")
        || norm.contains("ferme") || norm.contains("fermer") || norm.contains("desactive") || norm.contains("désactive")
        || norm.contains("desactiver") || norm.contains("désactiver") || norm.contains("quitte") || norm.contains("quitter")
        || norm.contains("disable") || norm.contains("turn off") || norm.contains("hide") || norm.contains("close"))
        && (norm.contains("sous titre") || norm.contains("sous-titre") || norm.contains("soustitre") || norm.contains("subtitles") || norm.contains("subtitle") || norm.contains("transcription"))
        || norm == "stop sous titres" || norm == "stop sous-titres" || norm == "stop subtitles"
}

pub fn is_read_card_intent(prompt: &str, floating_cards: &[FloatingCard]) -> Option<FloatingCard> {
    if floating_cards.is_empty() {
        return None;
    }
    let norm = prompt.trim();
    let lower = norm.to_lowercase();

    if lower == "lis la fenetre"
        || lower == "lis la fenêtre"
        || lower == "lis le resume"
        || lower == "lis le résumé"
        || lower == "lis la carte"
        || lower.starts_with("lis la fen")
        || lower.starts_with("lire la fen")
        || lower == "read window"
        || lower == "read card"
        || lower == "read the card"
        || lower == "read the window"
        || lower == "karte vorlesen"
        || lower == "fenster vorlesen"
        || lower == "leer ventana"
        || lower == "leer tarjeta"
    {
        return floating_cards.last().cloned();
    }

    if norm.starts_with('🔊') || norm.starts_with('🔉') || lower.starts_with("lire :") || lower.starts_with("read:") || lower.starts_with("leer:") || lower.starts_with("vorlesen:") || lower.starts_with("leggi:") || lower.starts_with("ler:") {
        let clean = norm.trim_start_matches(['🔊', '🔉']).trim();
        let target_title = if let Some((_, after)) = clean.split_once(':') {
            after.trim()
        } else if let Some((_, after)) = clean.split_once('：') {
            after.trim()
        } else {
            clean
        };
        if !target_title.is_empty() {
            if let Some(card) = floating_cards.iter().find(|c| c.title.eq_ignore_ascii_case(target_title) || c.id.eq_ignore_ascii_case(target_title)) {
                return Some(card.clone());
            }
        }
        return floating_cards.last().cloned();
    }
    None
}