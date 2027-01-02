use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender as StdSender;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use rust_i18n::t;

use crate::automation::*;
use crate::screen_summary::*;
use crate::html_util;
use crate::local_llm;
use crate::tts::sanitize_for_tts;
use crate::twitch::search_twitch_channels;
use crate::types::*;
use crate::window_util::*;
use crate::floating_window::{FloatingCard, FloatingContentType, OPEN_FLOATING_CARDS};
use crate::get_system_locale_language;
use crate::{analyze_navigation_zones_with_llm, parse_agent_response, resolve_llm_config};

/// Mémorise les dernières images analysées par le VLM pour permettre les questions de suivi
pub static LAST_VLM_IMAGE_URIS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Formate les éléments interactifs d'une fenêtre de manière ultra-compacte pour les petits LLMs locaux
pub fn format_compact_window_elements(win_title: &str, targets: &[NumberedElementTarget]) -> String {
    let mut out = String::new();
    let title_clean = win_title.trim();
    if !title_clean.is_empty() {
        out.push_str(&format!("[Fenêtre active au premier plan : \"{}\"]\n", title_clean));
    } else {
        out.push_str("[Fenêtre active au premier plan]\n");
    }
    if targets.is_empty() {
        out.push_str("(Aucun contrôle interactif identifié)\n");
    } else {
        out.push_str("Contrôles interactifs détectés :\n");
        let mut sorted_targets: Vec<&NumberedElementTarget> = targets.iter().collect();
        sorted_targets.sort_by_key(|t| {
            let n_low = t.name.to_lowercase();
            let is_cta = n_low.contains("telecharg")
                || n_low.contains("télécharg")
                || n_low.contains("download")
                || n_low.contains("install");
            let rank = if is_cta {
                0
            } else if t.role == "bouton" || t.role == "button" {
                1
            } else if t.role.contains("saisie") || t.role.contains("texte") || t.role == "input" {
                2
            } else if t.role == "onglet" || t.role == "tab" {
                3
            } else if t.role == "lien" || t.role == "link" {
                4
            } else {
                5
            };
            (rank, t.index)
        });
        for t in sorted_targets.into_iter().take(110) {
            let role = match t.role.as_str() {
                "bouton" | "button" => "bouton",
                "champ de saisie" | "input" => "saisie",
                "zone de texte" | "textarea" => "texte",
                "lien" | "link" => "lien",
                "onglet" | "tab" => "onglet",
                "case à cocher" | "checkbox" => "case",
                "liste déroulante" | "select" | "combobox" => "menu",
                other => other,
            };
            let name = t.name.trim();
            let val = t.value.trim();
            if !name.is_empty() && !val.is_empty() && val != name {
                out.push_str(&format!("- #{} [{}] \"{}\" (val: \"{}\")\n", t.index, role, name, val));
            } else if !name.is_empty() {
                out.push_str(&format!("- #{} [{}] \"{}\"\n", t.index, role, name));
            } else if !val.is_empty() {
                out.push_str(&format!("- #{} [{}] val: \"{}\"\n", t.index, role, val));
            } else {
                out.push_str(&format!("- #{} [{}]\n", t.index, role));
            }
        }
        if targets.len() > 110 {
            out.push_str(&format!("... et {} autres éléments non listés.\n", targets.len() - 110));
        }
    }
    out
}

/// Récupère le titre de la fenêtre active au premier plan (avec repli sur la dernière fenêtre externe)
#[cfg(windows)]
pub fn get_foreground_window_title() -> Option<String> {
    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let current_pid = std::process::id();
    let (fg_pid, _) = get_window_process_info(fg);
    let target = if !fg.0.is_null() && fg_pid != current_pid && !is_window_hung(fg) {
        Some(fg)
    } else {
        LAST_EXTERNAL_HWND
            .lock()
            .ok()
            .and_then(|g| *g)
            .map(|raw| windows::Win32::Foundation::HWND(raw as _))
            .filter(|&h| !h.0.is_null() && !is_window_hung(h))
    };

    target.map(|h| {
        let title = crate::get_window_title(h);
        if title.trim().is_empty() {
            "Fenêtre active".to_string()
        } else {
            title
        }
    })
}

#[cfg(not(windows))]
pub fn get_foreground_window_title() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        crate::window_util::get_active_macos_window()
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        crate::window_util::get_active_x11_window().and_then(|id| {
            let user_wins = crate::window_util::list_user_windows();
            user_wins.into_iter().find(|(w_id, _)| *w_id == id).map(|(_, title)| title)
        })
    }
}

/// Extrait les derniers messages de l'historique en conservant au maximum `max_user_msgs` messages utilisateur
pub fn get_recent_history_capped_at_user_messages(history: &[ChatMessage], max_user_msgs: usize) -> Vec<ChatMessage> {
    let mut user_count = 0;
    let mut start_idx = 0;
    for (i, msg) in history.iter().enumerate().rev() {
        if msg.role == "user" {
            user_count += 1;
            if user_count == max_user_msgs {
                start_idx = i;
                break;
            }
        }
    }
    let mut recent = history[start_idx..].to_vec();
    let user_indices: Vec<usize> = recent
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == "user")
        .map(|(i, _)| i)
        .collect();

    if let Some(&last_user_idx) = user_indices.last() {
        for &idx in &user_indices {
            if idx != last_user_idx {
                let content = &recent[idx].content;
                if let Some(pos) = content.rfind("[Demande utilisateur]\n") {
                    recent[idx].content = content[pos + "[Demande utilisateur]\n".len()..].trim().to_string();
                } else if let Some(pos) = content.rfind("[Étape ") {
                    recent[idx].content = content[pos..].trim().to_string();
                } else if let Some(pos) = content.find("[État actuel de l'écran]") {
                    if let Some(end_pos) = content[pos..].find("\n\n") {
                        recent[idx].content = content[pos + end_pos + 2..].trim().to_string();
                    }
                } else if let Some(pos) = content.find("[État de l'écran suite aux actions]") {
                    if let Some(end_pos) = content[pos..].find("\n\n") {
                        recent[idx].content = content[pos + end_pos + 2..].trim().to_string();
                    }
                }
            }
        }
    }
    recent
}

/// Génère une signature macroscopique d'action pour identifier les boucles fonctionnelles
fn action_coarse_key(action: &AgentAction) -> String {
    match action {
        AgentAction::NavigateToUrl { url, .. } => {
            let u = url.to_lowercase();
            if u.contains("google.") && u.contains("/search") {
                "navigate:google_search".to_string()
            } else if u.contains("google.com/travel/flights") {
                "navigate:google_flights".to_string()
            } else if u.contains("youtube.com/results") {
                "navigate:youtube_search".to_string()
            } else {
                let domain = u.split("://").nth(1).unwrap_or(&u).split('/').next().unwrap_or(&u);
                format!("navigate:{domain}")
            }
        }
        AgentAction::ClickElement { target_name, .. } => {
            format!("click_elem:{}", target_name.trim().to_lowercase())
        }
        AgentAction::ClickButton { button_name, .. } => {
            format!("click_btn:{}", button_name.trim().to_lowercase())
        }
        AgentAction::Scroll { direction, .. } => {
            format!("scroll:{}", direction.trim().to_lowercase())
        }
        AgentAction::FocusWindow { title, .. } => {
            format!("focus:{}", title.as_deref().unwrap_or("").trim().to_lowercase())
        }
        other => format!("{:?}", other),
    }
}

pub struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        crate::audio_player::restore_volume_safeguard();
        AGENT_BUSY.store(false, Ordering::SeqCst);
    }
}

/// Envoi unifié d'une requête de complétion selon le fournisseur configuré
pub async fn send_llm_chat_completion(
    client: &reqwest::Client,
    config: &LlmConfig,
    system_prompt: &str,
    messages_history: &[ChatMessage],
    temperature: f32,
    max_tokens: u32,
    force_json: bool,
    stream: bool,
) -> Result<reqwest::Response, reqwest::Error> {
    if config.provider == LlmProvider::Anthropic {
        let mut anthropic_messages: Vec<ChatMessage> = Vec::new();
        for msg in messages_history {
            if msg.role == "system" {
                continue;
            }
            let role = if msg.role == "assistant" { "assistant" } else { "user" };
            if let Some(last) = anthropic_messages.last_mut() {
                if last.role == role {
                    last.content.push_str("\n\n");
                    last.content.push_str(&msg.content);
                    continue;
                }
            }
            anthropic_messages.push(ChatMessage {
                role: role.to_string(),
                content: msg.content.clone(),
            });
        }
        if anthropic_messages.first().map_or(false, |m| m.role != "user") {
            anthropic_messages.insert(0, ChatMessage {
                role: "user".to_string(),
                content: "Bonjour".to_string(),
            });
        }

        let req_payload = AnthropicMessagesRequest {
            model: config.model.clone(),
            system: if system_prompt.trim().is_empty() { None } else { Some(system_prompt.to_string()) },
            messages: anthropic_messages,
            max_tokens,
            temperature,
            stream,
        };

        let mut req = client
            .post(&config.endpoint)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json");

        if !config.api_key.trim().is_empty() {
            req = req.header("x-api-key", &config.api_key);
        }

        req
            .json(&req_payload)
            .send()
            .await
    } else {
        let mut messages = Vec::new();
        if !system_prompt.trim().is_empty() {
            messages.push(ChatMessage {
                role: "system".to_string(),
                content: system_prompt.to_string(),
            });
        }
        messages.extend_from_slice(messages_history);

        let response_format = if force_json {
            match config.provider {
                LlmProvider::DeepSeek | LlmProvider::OpenAI | LlmProvider::Mistral | LlmProvider::Groq => Some(ChatResponseFormat { r#type: "json_object".to_string() }),
                _ => None,
            }
        } else {
            None
        };

        let req_payload = DeepSeekChatRequest {
            model: config.model.clone(),
            messages,
            temperature,
            max_tokens,
            top_p: 1.0,
            stream,
            response_format,
        };

        let mut req = client.post(&config.endpoint);
        let key_clean = config.api_key.trim();
        if !key_clean.is_empty() {
            req = req.bearer_auth(key_clean);
        }

        req
            .json(&req_payload)
            .send()
            .await
    }
}

pub async fn parse_llm_response_text(res: reqwest::Response, provider: LlmProvider) -> Result<String, String> {
    if provider == LlmProvider::Anthropic {
        let body = res.json::<AnthropicMessagesResponse>().await
            .map_err(|e| format!("Erreur décodage JSON Anthropic: {e}"))?;
        let content = body.content
            .into_iter()
            .filter(|b| b.block_type == "text")
            .filter_map(|b| b.text)
            .collect::<Vec<_>>()
            .join("\n");
        if content.is_empty() {
            Err("Réponse Anthropic vide".to_string())
        } else {
            Ok(content)
        }
    } else {
        let body = res.json::<DeepSeekChatResponse>().await
            .map_err(|e| format!("Erreur décodage JSON OpenAI/DeepSeek: {e}"))?;
        if let Some(choice) = body.choices.first() {
            Ok(choice.message.content.clone())
        } else {
            Err("Aucun choix retourné dans la réponse".to_string())
        }
    }
}

pub async fn compact_history_if_needed(
    llm_config: &LlmConfig,
    history: &mut Vec<ChatMessage>,
    client: &reqwest::Client,
    last_call_time: &mut Option<Instant>,
) {
    const COMPACTION_CHAR_THRESHOLD: usize = 6000;
    const COMPACTION_MSG_THRESHOLD: usize = 8;
    const KEEP_RECENT_COUNT: usize = 3;

    let total_chars: usize = history.iter().map(|m| m.content.len()).sum();
    if (history.len() < COMPACTION_MSG_THRESHOLD && total_chars < COMPACTION_CHAR_THRESHOLD)
        || history.len() <= KEEP_RECENT_COUNT
    {
        return;
    }

    let split_idx = history.len().saturating_sub(KEEP_RECENT_COUNT);
    let to_summarize = &history[..split_idx];
    let recent = history[split_idx..].to_vec();

    let mut conversation_text = String::new();
    for msg in to_summarize {
        conversation_text.push_str(&format!("{}: {}\n", msg.role, msg.content));
    }

    let safe_conversation_text = truncate_with_notice(&conversation_text, 8000);

    let min_debounce = Duration::from_millis(3000);
    if let Some(prev) = *last_call_time {
        let elapsed = prev.elapsed();
        if elapsed < min_debounce {
            tokio::time::sleep(min_debounce - elapsed).await;
        }
    }

    let (_, system_lang_name) = get_system_locale_language();
    let sys_prompt = format!("Tu es un synthétiseur de mémoire conversationnelle. Résume fidèlement les points clés, décisions et actions passées en 250 mots maximum dans la langue du système de l'utilisateur ({system_lang_name}) sous forme de points synthétiques.");
    let messages_to_condense = vec![
        ChatMessage {
            role: "user".to_string(),
            content: format!("Voici les échanges passés à condenser :\n\n{}", safe_conversation_text),
        },
    ];

    let response = send_llm_chat_completion(
        client,
        llm_config,
        &sys_prompt,
        &messages_to_condense,
        0.2,
        400,
        false,
        false
    ).await;

    *last_call_time = Some(Instant::now());

    if let Ok(res) = response {
        if res.status().is_success() {
            if let Ok(summary_text) = parse_llm_response_text(res, llm_config.provider).await {
                let summary = summary_text.trim();
                if !summary.is_empty() {
                    println!("[Mémoire] Compaction contextuelle réussie ({} messages condensés).", to_summarize.len());
                    let mut new_history = Vec::with_capacity(recent.len() + 2);
                    new_history.push(ChatMessage {
                        role: "user".to_string(),
                        content: format!("[Note contextuelle - résumé des échanges antérieurs] :\n{}", summary),
                    });
                    new_history.push(ChatMessage {
                        role: "assistant".to_string(),
                        content: "Contexte précédent bien assimilé.".to_string(),
                    });
                    new_history.extend(recent);
                    *history = new_history;
                    return;
                }
            }
        }
    }

    println!("[Mémoire] Repli : éviction fifo sans résumé.");
    *history = recent;
}

pub fn build_standard_system_instructions(lang_name: &str) -> String {
    local_llm::build_routed_system_prompt(local_llm::CommandTag::ALL, lang_name)
}

pub const DICTATION_SYSTEM_INSTRUCTIONS: &str = r#"Tu es l'assistant de dictée vocale et de saisie textuelle pour Windows.
 Tu ne traites AUCUNE tâche d'exploration, navigation web, clic d'interface ou manipulation de fenêtres.
 Tu analyses STRICTEMENT la voix pour retranscrire du texte, déplacer le curseur ou stopper la dictée en confirmant le texte oralement pour les personnes non-voyantes.
 Réponds STRICTEMENT en JSON sans aucun texte autour.

 Règles de décision :
 1. Arrêt de la dictée ("deactivate_dictation") :
    - Si l'utilisateur demande d'arrêter, quitter, couper ou stopper la dictée (ex: "arrête la dictée", "stop dictée", "quitter la dictée", "pause dictée", "c'est fini", "termine la dictée") :
      N'écris JAMAIS cette consigne dans le document ! Émets l'action "deactivate_dictation" avec "narration": "Dictée désactivée.".
 2. Contrôle et déplacement du curseur ("cursor_move") :
    - Si l'utilisateur donne un ordre de mise en page ou de déplacement de curseur ("à la ligne", "nouveau paragraphe", "curseur à gauche", "efface le mot", "début de ligne"), utilise l'action "cursor_move" avec le libellé de commande adéquat. Maintiens "narration": "".
 3. Retranscription de texte dicté ("dictate") :
    - Pour tout autre propos dicté : retranscris fidèlement le texte parlé avec ponctuation naturelle et soignée (points, virgules, majuscules).
    - En cas de panique ou de regret ("remets mon texte", "oups j'ai effacé", "reviens comme avant") : utilise l'action "restore_draft" ou "undo_time_window".
    - Utilise l'action "dictate" avec "target": null, "window": null, "press_enter": false (ou true si "entrée" explicite).
    - NARRATION OBLIGATOIRE POUR NON-VOYANTS : Formule TOUJOURS dans "narration" le texte inséré sous la forme : "Écrit : <texte retranscrit>". Cela permet à l'utilisateur non-voyant de valider à l'oreille ce qui a été tapé.
 4. Silence / Bruit :
    - Si inintelligible ou bruit de micro : "invalid_request": true, "narration": "", "actions": [].

 Format JSON obligatoire :
 {
   "narration": "Écrit : texte inséré",
   "nextPass": false,
   "actions": [
     {"action": "dictate", "text": "texte à insérer", "target": null, "window": null, "press_enter": false}
   ],
   "quick_suggestions": []
 }"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PromptTrigger {
    User,
    Immersion { screen_changed: bool },
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

pub async fn call_llm_prompt(
    llm_config: LlmConfig,
    user_instruction: String,
    full_prompt: String,
    history: Arc<tokio::sync::Mutex<Vec<ChatMessage>>>,
    event_tx: StdSender<AgentEvent>,
    tts_tx: StdSender<TtsCommand>,
    last_call_time: Arc<tokio::sync::Mutex<Option<Instant>>>,
    trigger: PromptTrigger,
    request_id: u64,
) {
    if is_request_cancelled(request_id) {
        return;
    }

    if user_instruction.trim().is_empty() || !user_instruction.chars().any(|c| c.is_alphanumeric()) {
        println!("[LLM] Instruction vide ou bruit parasite ignoré, aucune requête LLM envoyée.");
        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
        return;
    }

    AGENT_BUSY.store(true, Ordering::SeqCst);
    let _busy_guard = BusyGuard;
    let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Thinking));

    let is_local_target = llm_config.provider.is_local_or_custom_endpoint(&llm_config.endpoint);
    if llm_config.api_key.is_empty() && !is_local_target {
        let _ = event_tx.send(AgentEvent::ReplaceNarration {
            text: format!("Veuillez renseigner {} dans les réglages du profil sécurisé.", llm_config.provider.env_key_name()),
            quick_suggestions: Vec::new(),
        });
        let _ = event_tx.send(AgentEvent::RequestApiKey);
        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
        return;
    }

    let client = reqwest::Client::new();
    let (_, system_lang) = get_system_locale_language();
    let is_dictation = IS_DICTATION_ACTIVE.load(Ordering::SeqCst);
    let local_opts = local_llm::get_local_llm_options();
    let safe_user_instruction = truncate_with_notice(&user_instruction, 1000);
    let safe_full_prompt = truncate_with_notice(&full_prompt, 32000);

    let system_instructions = if is_dictation {
        DICTATION_SYSTEM_INSTRUCTIONS.to_string()
    } else {
        let clean_goal = local_llm::extract_clean_user_message(&user_instruction);
        let tags = local_llm::resolve_query_tags(clean_goal, Some(&safe_full_prompt), None);
        println!(
            "[Universal LLM Router] Modèle: {:?} ({}) | Consigne: \"{}\" | Tags: {:?}",
            llm_config.provider, llm_config.model, clean_goal, tags
        );
        local_llm::build_routed_system_prompt_with_goal(&tags, &system_lang, Some(clean_goal))
    };

    {
        let mut hist_guard = history.lock().await;
        hist_guard.push(ChatMessage {
            role: "user".to_string(),
            content: safe_full_prompt.clone(),
        });
    }

    let is_proactive_or_surveillance = user_instruction.starts_with("[COMPAGNON PROACTIF");
    if is_proactive_or_surveillance {
        if crate::ui::is_external_audio_playing() || crate::window_util::is_foreground_window_fullscreen() {
            println!("[Agent] Audio externe ou film plein écran en cours : silence préservé pour ne pas déranger.");
            return;
        }
    }

    let max_allowed_passes = local_llm::resolve_max_passes(&llm_config);
    let mut max_agent_passes = TARGET_REASONING_PASSES.load(Ordering::SeqCst).clamp(1, max_allowed_passes);
    let mut has_spoken = false;
    let mut pass = 1;
    let mut consecutive_repeat_count = 0usize;
    let mut last_executed_actions: Vec<String> = Vec::new();

    while pass <= max_agent_passes {
        crate::audio_player::check_volume_watchdog();
        if is_request_cancelled(request_id) {
            return;
        }
        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Thinking));

        {
            let mut hist_guard = history.lock().await;
            let mut time_guard = last_call_time.lock().await;
            compact_history_if_needed(&llm_config, &mut hist_guard, &client, &mut time_guard).await;
        }

        if is_request_cancelled(request_id) {
            return;
        }

        let min_debounce = if is_dictation {
            Duration::from_millis(400)
        } else if pass == 1 {
            Duration::from_millis(3000)
        } else {
            Duration::from_millis(2000)
        };
        let prev_call = { *last_call_time.lock().await };
        if let Some(prev) = prev_call {
            let elapsed = prev.elapsed();
            if elapsed < min_debounce {
                tokio::time::sleep(min_debounce - elapsed).await;
            }
        }

        if is_request_cancelled(request_id) {
            return;
        }

        let (temperature, max_tokens) = if is_dictation {
            (0.3, 300)
        } else if llm_config.provider == LlmProvider::Local {
            (0.2, 1000)
        } else {
            (0.7, 1800)
        };

        let mut hist_snapshot = if !local_opts.include_history {
            let guard = history.lock().await;
            if guard.len() > 1 {
                vec![
                    guard.first().cloned().unwrap_or_else(|| ChatMessage { role: "user".to_string(), content: safe_full_prompt.clone() }),
                    guard.last().cloned().unwrap(),
                ]
            } else {
                vec![ChatMessage {
                    role: "user".to_string(),
                    content: safe_full_prompt.clone(),
                }]
            }
        } else {
            let guard = history.lock().await;
            get_recent_history_capped_at_user_messages(&guard, 4)
        };

        // Régulation préventive du quota de contexte selon le modèle choisi
        let max_quota = llm_config.max_context_tokens();
        let max_input_budget = max_quota.saturating_sub(max_tokens as usize + 256);
        let sys_tokens = estimate_token_count(&system_instructions);
        let mut total_tokens = sys_tokens;
        for msg in &hist_snapshot {
            total_tokens += estimate_token_count(&msg.content) + 4;
        }

        if total_tokens > max_input_budget {
            println!(
                "[LLM Contexte] Quota dépassé pour {:?} ({} tokens estimés > budget {}). Régulation du contexte.",
                llm_config.provider, total_tokens, max_input_budget
            );

            // Élagage des messages d'historique les plus anciens
            while hist_snapshot.len() > 1 && total_tokens > max_input_budget {
                let removed = hist_snapshot.remove(0);
                total_tokens = total_tokens.saturating_sub(estimate_token_count(&removed.content) + 4);
            }

            // Si même le dernier message dépasse le budget, tronquer proportionnellement l'écran plutôt que de tout vider
            if total_tokens > max_input_budget {
                println!("[LLM Contexte] Tronquage proportionnel de l'état d'écran pour respecter le budget.");
                let available_for_msg = max_input_budget.saturating_sub(sys_tokens + 32);
                let max_chars = available_for_msg * 3;
                if let Some(last_msg) = hist_snapshot.last_mut() {
                    if last_msg.content.len() > max_chars {
                        last_msg.content = truncate_with_notice(&last_msg.content, max_chars);
                    }
                }
            }
        }

        let mut attempts = 0;
        const MAX_RETRIES: usize = 3;
        const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(4000);
        let mut success_payload: Option<AgentResponsePayload> = None;

        loop {
            if is_request_cancelled(request_id) {
                return;
            }

            let auto_read_messages = std::env::var("AUTO_READ_MESSAGES")
                .ok()
                .or_else(|| crate::fs_util::read_env_var_from_file(".env", "AUTO_READ_MESSAGES"))
                .map(|s| !s.trim().eq_ignore_ascii_case("false") && s.trim() != "0")
                .unwrap_or(true)
                && !std::env::var("DISABILITY_PRESETS").ok()
                    .or_else(|| crate::fs_util::read_env_var_from_file(".env", "DISABILITY_PRESETS"))
                    .map_or(false, |p| p.contains("mute") || p.contains("deaf"));

            let effective_tts_sender = if auto_read_messages { Some(&tts_tx) } else { None };

            if llm_config.provider == LlmProvider::Local {
                match local_llm::run_local_llama_completion(
                    &system_instructions,
                    &hist_snapshot,
                    max_tokens,
                    &event_tx,
                    effective_tts_sender,
                ) {
                    Ok(raw_content) => {
                        history.lock().await.push(ChatMessage {
                            role: "assistant".to_string(),
                            content: raw_content.clone(),
                        });
                        success_payload = Some(parse_agent_response(&raw_content));
                        break;
                    }
                    Err(err) => {
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: format!("Erreur modèle local Qwen: {err}"),
                            quick_suggestions: Vec::new(),
                        });
                        break;
                    }
                }
            }

            attempts += 1;

            let is_streamable = !is_dictation && pass == 1;
            if is_streamable && !has_spoken {
                let _ = event_tx.send(AgentEvent::NarrationStart);
            }

            let response = send_llm_chat_completion(
                &client,
                &llm_config,
                &system_instructions,
                &hist_snapshot,
                temperature,
                max_tokens,
                true,
                is_streamable,
            ).await;

            match response {
                Ok(mut res) if res.status().is_success() => {
                    {
                        let mut time_guard = last_call_time.lock().await;
                        *time_guard = Some(Instant::now());
                    }

                    if is_streamable {
                        let mut raw_content = String::new();
                        let mut stream_parser = local_llm::StreamingJsonNarration::new();
                        let mut sse_buf = String::new();

                        while let Ok(Some(chunk)) = res.chunk().await {
                            if is_request_cancelled(request_id) { return; }
                            let text = String::from_utf8_lossy(&chunk);
                            sse_buf.push_str(&text);

                            while let Some(pos) = sse_buf.find('\n') {
                                let line = sse_buf[..pos].trim().to_string();
                                sse_buf.drain(..pos + 1);

                                if line.starts_with("data:") {
                                    let data_str = line["data:".len()..].trim();
                                    if data_str == "[DONE]" {
                                        break;
                                    }
                                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(data_str) {
                                        let delta_str = v.pointer("/choices/0/delta/content")
                                            .or_else(|| v.pointer("/delta/text"))
                                            .and_then(|s| s.as_str());

                                        if let Some(delta) = delta_str {
                                            raw_content.push_str(delta);
                                            let nav_out = stream_parser.feed(delta);
                                            if !nav_out.text_chunk.is_empty() {
                                                let _ = event_tx.send(AgentEvent::NarrationChunk(nav_out.text_chunk));
                                            }
                                            for sentence in nav_out.sentences {
                                                let clean = crate::tts::sanitize_for_tts(&sentence);
                                                if !clean.trim().is_empty() {
                                                    if let Some(tts) = effective_tts_sender {
                                                        if !crate::automation::IS_CHAT_TAB_ACTIVE.load(Ordering::Relaxed) {
                                                            let normalized = clean.trim().to_lowercase();
                                                            let mut spoken = local_llm::LAST_SPOKEN_NARRATION.lock().unwrap_or_else(|e| e.into_inner());
                                                            if !spoken.iter().any(|s| s == &normalized) {
                                                                spoken.push(normalized);
                                                                let _ = tts.send(TtsCommand::Enqueue(clean));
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

                        let final_out = stream_parser.finish();
                        if !final_out.text_chunk.is_empty() {
                            let _ = event_tx.send(AgentEvent::NarrationChunk(final_out.text_chunk));
                        }
                        for remaining in final_out.sentences {
                            let clean = crate::tts::sanitize_for_tts(&remaining);
                            if !clean.trim().is_empty() {
                                if let Some(tts) = effective_tts_sender {
                                    if !crate::automation::IS_CHAT_TAB_ACTIVE.load(Ordering::Relaxed) {
                                        let normalized = clean.trim().to_lowercase();
                                        let mut spoken = local_llm::LAST_SPOKEN_NARRATION.lock().unwrap_or_else(|e| e.into_inner());
                                        if !spoken.iter().any(|s| s == &normalized) {
                                            spoken.push(normalized);
                                            let _ = tts.send(TtsCommand::Enqueue(clean));
                                        }
                                    }
                                }
                            }
                        }

                        if !raw_content.trim().is_empty() {
                            history.lock().await.push(ChatMessage {
                                role: "assistant".to_string(),
                                content: raw_content.clone(),
                            });
                            let payload = parse_agent_response(&raw_content);
                            success_payload = Some(payload);
                            break;
                        }
                    }

                    if let Ok(raw_content) = parse_llm_response_text(res, llm_config.provider).await {
                        println!("\n=================== [Réponse {} brute (passe {}/{})] ===================", llm_config.provider.display_name(), pass, max_agent_passes);
                        println!("{}", raw_content.trim());
                        println!("============================================================");

                        history.lock().await.push(ChatMessage {
                            role: "assistant".to_string(),
                            content: raw_content.clone(),
                        });

                        let payload = parse_agent_response(&raw_content);
                        success_payload = Some(payload);
                        break;
                    }
                    history.lock().await.pop();
                    if !is_request_cancelled(request_id) {
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: "Format de réponse inattendu.".into(),
                            quick_suggestions: Vec::new(),
                        });
                    }
                    break;
                }
                Ok(res) if res.status() == reqwest::StatusCode::BAD_REQUEST && attempts <= MAX_RETRIES => {
                    let err_body = res.text().await.unwrap_or_default();
                    println!("[LLM 400 Bad Request] Réponse API : {}", err_body);
                    let err_low = err_body.to_lowercase();
                    if err_low.contains("context") || err_low.contains("token") || err_low.contains("length") || err_low.contains("too large") || err_low.contains("maximum") {
                        println!("[LLM Contexte] Dépassement de quota signalé par l'API. Effacement de la mémoire de l'historique et nouvel essai immédiat.");
                        history.lock().await.clear();
                        let _ = event_tx.send(AgentEvent::SilentNarration(
                            "Quota de contexte dépassé : mémoire réinitialisée et nouvel essai.".into(),
                        ));
                        hist_snapshot = vec![ChatMessage {
                            role: "user".to_string(),
                            content: format!("[Demande utilisateur]\n{}", safe_user_instruction),
                        }];
                        continue;
                    }
                    if !is_request_cancelled(request_id) {
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: "Format de réponse inattendu.".into(),
                            quick_suggestions: Vec::new(),
                        });
                    }
                    break;
                }
                Ok(res) if res.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && attempts <= MAX_RETRIES => {
                    let wait_secs = res.headers()
                        .get("retry-after")
                        .and_then(|h| h.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(4);

                    let safe_wait_secs = (wait_secs + 1).max(4);

                    if wait_secs > 12 {
                        let err_body = res.text().await.unwrap_or_default();
                        println!("[LLM 429] Détails renvoyés par l'API : {}", err_body);
                        history.lock().await.pop();
                        let mins = (wait_secs + 59) / 60;
                        if !is_request_cancelled(request_id) {
                            let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                text: format!("Plafond instantané DeepSeek atteint (pause requise par l'API : {mins} min). Historique réinitialisé."),
                                quick_suggestions: Vec::new(),
                            });
                        }
                        history.lock().await.clear();
                        TARGET_REASONING_PASSES.store(2, Ordering::SeqCst);
                        break;
                    }

                    let _ = event_tx.send(AgentEvent::SilentNarration(format!(
                        "Limite de requêtes atteinte. Pause de {safe_wait_secs} s avant réessai..."
                    )));
                    tokio::time::sleep(Duration::from_secs(safe_wait_secs)).await;
                    {
                        let mut time_guard = last_call_time.lock().await;
                        *time_guard = Some(Instant::now());
                    }
                    continue;
                }
                Ok(res) => {
                    {
                        let mut time_guard = last_call_time.lock().await;
                        *time_guard = Some(Instant::now());
                    }
                    history.lock().await.pop();
                    let status = res.status();
                    if !is_request_cancelled(request_id) {
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: format!("Erreur API {} : {status}", llm_config.provider.display_name()),
                            quick_suggestions: Vec::new(),
                        });
                    }
                    break;
                }
                Err(_err) if attempts <= MAX_RETRIES => {
                    let _ = event_tx.send(AgentEvent::SilentNarration(
                        "Connexion interrompue, nouvelle tentative dans 3 secondes...".into(),
                    ));
                    tokio::time::sleep(DEFAULT_RETRY_DELAY).await;
                    {
                        let mut time_guard = last_call_time.lock().await;
                        *time_guard = Some(Instant::now());
                    }
                    continue;
                }
                Err(err) => {
                    {
                        let mut time_guard = last_call_time.lock().await;
                        *time_guard = Some(Instant::now());
                    }
                    history.lock().await.pop();
                    if !is_request_cancelled(request_id) {
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: format!("Erreur réseau : {err}"),
                            quick_suggestions: Vec::new(),
                        });
                    }
                    break;
                }
            }
        }

        let Some(mut payload) = success_payload else {
            break;
        };

        if is_request_cancelled(request_id) {
            return;
        }

        // Évaluation de la poursuite d'analyse via nextPass (booléen)
        let should_continue = if consecutive_repeat_count > 0 {
            false
        } else if let Some(np_bool) = payload.next_pass {
            np_bool
        } else if let Some(np) = payload.next_passes {
            np > 0
        } else {
            false
        };

        set_next_pass(should_continue);
        let mut stop_requested = !should_continue;

        if stop_requested {
            max_agent_passes = pass;
            println!("[Agent] Arrêt demandé (nextPass: false) : fin après la passe courante ({pass}).");
        } else {
            max_agent_passes = max_allowed_passes;
            println!("[Agent] Poursuite de navigation en cours (nextPass: true) : étape {pass} vers étape {}", pass + 1);
        }

        if payload.invalid_request
            || payload.narration.trim().eq_ignore_ascii_case("invalid_request")
            || (payload.narration.trim().is_empty() && payload.actions.is_empty())
        {
            println!("[Agent] Requête incomplète, bruit parasite ou incomprise (narration vide sans action) : mode silencieux activé (aucun affichage, TTS ni requête LLM supplémentaire).");
            history.lock().await.pop();
            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
            let _ = event_tx.send(AgentEvent::RequestIgnored);
            return;
        }

        let shown_card_ids: Vec<String> = payload.actions.iter().filter_map(|act| match act {
            AgentAction::ShowFloatingCard { id: Some(cid), .. } => Some(cid.clone()),
            _ => None,
        }).collect();

        let mut card_speeches: Vec<String> = Vec::new();
        for act in &payload.actions {
            match act {
                AgentAction::ShowFloatingCard { id, title, card_type, data } => {
                    let card = FloatingCard::from_action_data(id.clone(), title.clone(), card_type, data);
                    let speech = card.build_narrator_speech();
                    if !speech.trim().is_empty() {
                        card_speeches.push(speech);
                    }
                    if matches!(card.content, FloatingContentType::Subtitles { .. }) {
                        let target_win = match &card.content {
                            FloatingContentType::Subtitles { target_window, .. } => target_window.clone(),
                            _ => None,
                        };
                        crate::audio::start_live_subtitles(target_win);
                    }
                    let _ = event_tx.send(AgentEvent::ShowFloatingCard(card));
                }
                AgentAction::CloseFloatingCard { id } => {
                    if shown_card_ids.contains(id) {
                        println!("[Agent] Ignoré close_floating_card(\"{id}\") car la carte a été mise à jour dans la même passe.");
                    } else {
                        let _ = event_tx.send(AgentEvent::CloseFloatingCard(id.clone()));
                    }
                }
                AgentAction::LiveSubtitles { target_window, enabled } => {
                    if *enabled {
                        crate::audio::start_live_subtitles(target_window.clone());
                        let default_title = t!("commands.subtitles_title").to_string();
                        let card = FloatingCard::new(
                            "live_subtitles",
                            target_window.as_deref().unwrap_or(&default_title),
                            FloatingContentType::Subtitles {
                                text: String::new(),
                                target_window: target_window.clone(),
                                history: Vec::new(),
                            },
                        );
                        let _ = event_tx.send(AgentEvent::ShowFloatingCard(card));
                    } else {
                        crate::audio::stop_live_subtitles();
                        let _ = event_tx.send(AgentEvent::LiveSubtitlesClosed);
                    }
                }
                AgentAction::ToggleNumberedTargets { enabled } => {
                    let _ = event_tx.send(AgentEvent::ToggleNumberedTargets(*enabled));
                }
                AgentAction::ClickNumberedTarget { index } => {
                    let _ = event_tx.send(AgentEvent::ClickNumberedTarget(*index));
                }
                AgentAction::NextNumberedChunk => {
                    let _ = event_tx.send(AgentEvent::NextNumberedChunk);
                }
                AgentAction::PreviousNumberedChunk => {
                    let _ = event_tx.send(AgentEvent::PreviousNumberedChunk);
                }
                AgentAction::OpenTwitchChat { channel, open_stream } => {
                    let _ = event_tx.send(AgentEvent::OpenTwitchChannel {
                        channel: channel.clone(),
                        open_stream: open_stream.unwrap_or(false),
                    });
                }
                AgentAction::SwitchTab { tab } => {
                    let t_lower = tab.trim().to_lowercase();
                    let target = if t_lower.contains("chat") || t_lower.contains("twitch") {
                        ActiveTab::Chat
                    } else {
                        ActiveTab::Assistance
                    };
                    let _ = event_tx.send(AgentEvent::SwitchTab(target));
                }
                _ => {}
            }
        }

        if !card_speeches.is_empty() {
            let combined = card_speeches.join("\n\n");
            let trimmed_narr = payload.narration.trim();
            if trimmed_narr.is_empty() {
                payload.narration = combined;
            } else if !trimmed_narr.contains(&combined) {
                let sep = if trimmed_narr.ends_with('.') || trimmed_narr.ends_with(':') || trimmed_narr.ends_with('!') { " " } else { ". " };
                payload.narration = format!("{}{}{}", trimmed_narr, sep, combined);
            }
        }

        for act in &payload.actions {
            if let AgentAction::ShowFloatingCard { title, .. } = act {
                let read_btn_text = t!("ui.read_card_prefix", title = title).to_string();
                if !payload.quick_suggestions.iter().any(|s| s.as_str() == Some(&read_btn_text)) {
                    payload.quick_suggestions.insert(0, QuickSuggestionItem::Text(read_btn_text));
                }
            }
        }

        if let PromptTrigger::Immersion { screen_changed } = trigger {
            let no_actions_or_suggestions = payload.actions.is_empty() && payload.quick_suggestions.is_empty();
            if (!screen_changed && no_actions_or_suggestions) || (payload.narration.trim().is_empty() && no_actions_or_suggestions) {
                println!("[Immersion] Écran inchangé ou silence demandé sans action/suggestion : préservation du silence.");
                let mut hist_guard = history.lock().await;
                hist_guard.pop();
                hist_guard.pop();
                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                return;
            }
        }


        println!("[Agent] Narration (passe {}) : \"{}\"", pass, payload.narration);
        println!("[Agent] {} action(s) planifiée(s) :", payload.actions.len());
        for (i, act) in payload.actions.iter().enumerate() {
            println!("  [{}] {:?}", i + 1, act);
        }

        if payload.actions.is_empty() {
            println!("[Agent] Tâche accomplie : aucune action supplémentaire. Fin de la séquence après {} passe(s).", pass);
            if payload.quick_suggestions.is_empty() {
                let screen = {
                    LAST_SCREEN_SUMMARY.lock().ok().and_then(|s| s.clone()).unwrap_or_else(|| {
                        #[cfg(windows)]
                        { summarize_screen_state(None, true) }
                        #[cfg(not(windows))]
                        { summarize_screen_state(None, false) }
                    })
                };
                payload.quick_suggestions = generate_fallback_suggestions_from_screen(&screen);
            }
            if !payload.narration.trim().is_empty() || !payload.quick_suggestions.is_empty() {
                if !sanitize_for_tts(&payload.narration).trim().is_empty() || !payload.quick_suggestions.is_empty() {
                    has_spoken = true;
                }
                let _ = event_tx.send(AgentEvent::ReplaceNarration {
                    text: payload.narration.clone(),
                    quick_suggestions: payload.quick_suggestions.clone(),
                });
            }
            break;
        }

        if is_request_cancelled(request_id) {
            return;
        }

        if !payload.narration.trim().is_empty() || !payload.quick_suggestions.is_empty() {
            if !sanitize_for_tts(&payload.narration).trim().is_empty() || !payload.quick_suggestions.is_empty() {
                has_spoken = true;
            }
            let _ = event_tx.send(AgentEvent::ReplaceNarration {
                text: payload.narration.clone(),
                quick_suggestions: payload.quick_suggestions.clone(),
            });
        }

        let mut actions_to_run = payload.actions;

        for act in &actions_to_run {
            match act {
                AgentAction::MuteAudio => {
                    crate::audio_player::record_temporary_mute();
                }
                AgentAction::SetVolume { command } if command == "mute" || command == "min" => {
                    crate::audio_player::record_temporary_mute();
                }
                AgentAction::SetVolume { command } if command == "unmute" || command == "up" => {
                    crate::audio_player::clear_temporary_mute_flag();
                }
                _ => {}
            }
        }

        let lower_user_cmd = safe_user_instruction.to_lowercase();
        let is_bw_requested = lower_user_cmd.contains("noir et blanc")
            || lower_user_cmd.contains("noir & blanc")
            || lower_user_cmd.contains("niveaux de gris")
            || lower_user_cmd.contains("grayscale")
            || lower_user_cmd.contains("greyscale")
            || lower_user_cmd.contains("monochrome");

        for act in &mut actions_to_run {
            if let AgentAction::AdjustImage { grayscale, brightness, contrast, .. } = act {
                if !is_bw_requested && grayscale.unwrap_or(false) {
                    println!("[Garde-fou Image] Grayscale désactivé : non demandé par l'utilisateur.");
                    *grayscale = Some(false);
                }
                if let Some(b) = brightness {
                    let val = if b.abs() > 1.0 && b.abs() <= 100.0 { *b / 100.0 } else { *b };
                    *brightness = Some(val.clamp(-1.0, 1.0));
                }
                if let Some(c) = contrast {
                    let val = if c.abs() > 1.0 && c.abs() <= 100.0 { *c / 100.0 } else { *c };
                    *contrast = Some(val.clamp(-1.0, 1.0));
                }
            }
        }

        let lower_user_cmd = safe_user_instruction.to_lowercase();
        let is_media_request = lower_user_cmd.contains("radio")
            || lower_user_cmd.contains("radio france")
            || lower_user_cmd.contains("musique")
            || lower_user_cmd.contains("fip")
            || lower_user_cmd.contains("france inter")
            || lower_user_cmd.contains("franceinfo")
            || lower_user_cmd.contains("écouter")
            || lower_user_cmd.contains("stream")
            || lower_user_cmd.contains("vidéo")
            || lower_user_cmd.contains("video")
            || lower_user_cmd.contains("youtube")
            || lower_user_cmd.contains("arte")
            || lower_user_cmd.contains("film");
        if pass == 1 && is_media_request && actions_to_run.iter().any(|a| matches!(a, AgentAction::NavigateToUrl { .. } | AgentAction::OpenBrowser { .. })) {
            stop_requested = false;
            max_agent_passes = max_allowed_passes;
            TARGET_REASONING_PASSES.store(max_agent_passes, Ordering::SeqCst);
            println!("[Agent Radio/Média - NAVIGATE_IN_WEBPAGE] Page ouverte : maintien des passes actives (max: {max_agent_passes}) pour naviguer dans la page web.");
        }

        // Filtrage préventif des navigations de recherche redondantes
        let screen_lower = LAST_SCREEN_SUMMARY.lock().ok().and_then(|s| s.clone()).unwrap_or_default().to_lowercase();
        let already_on_search = screen_lower.contains("google.com/search")
            || screen_lower.contains("google.com/travel/flights")
            || (screen_lower.contains("google") && screen_lower.contains("résultats"));

        if pass > 1 && already_on_search {
            actions_to_run.retain(|a| {
                if let AgentAction::NavigateToUrl { url, .. } = a {
                    let u = url.to_lowercase();
                    if u.contains("google.") && u.contains("/search") {
                        println!("[Agent Anti-Boucle] Suppression d'un navigate_to_url redondant vers Google Search (la recherche est déjà ouverte).");
                        return false;
                    }
                }
                true
            });
        }

        let current_action_signatures: Vec<String> = actions_to_run
            .iter()
            .filter(|a| !matches!(a, AgentAction::SetReasoningPasses { .. }))
            .map(action_coarse_key)
            .collect();

        if !current_action_signatures.is_empty() && current_action_signatures == last_executed_actions {
            consecutive_repeat_count += 1;
            println!("[Agent] Répétition d'action détectée (occurrence {}) : {:?}", consecutive_repeat_count, current_action_signatures);
            if consecutive_repeat_count >= 1 && current_action_signatures.iter().any(|s| s.starts_with("navigate:google_search")) {
                println!("[Agent] Répétition de recherche Google interceptée : interruption immédiate de la boucle.");
                break;
            }
            if consecutive_repeat_count >= 2 {
                println!("[Agent] Boucle répétitive interrompue (action identique répétée {} fois consécutives).", consecutive_repeat_count + 1);
                if !payload.narration.trim().is_empty() || !payload.quick_suggestions.is_empty() {
                    let _ = event_tx.send(AgentEvent::ReplaceNarration {
                        text: payload.narration.clone(),
                        quick_suggestions: payload.quick_suggestions.clone(),
                    });
                }
                break;
            }
        } else {
            consecutive_repeat_count = 0;
        }
        last_executed_actions = current_action_signatures;

        let has_concrete_actions = actions_to_run.iter().any(|a| {
            !matches!(a, AgentAction::SetReasoningPasses { .. })
        });

        let has_web_action = actions_to_run.iter().any(|a| {
            matches!(
                a,
                AgentAction::OpenBrowser { .. }
                    | AgentAction::NavigateToUrl { .. }
                    | AgentAction::ClickElement { .. }
                    | AgentAction::ClickButton { .. }
                    | AgentAction::Scroll { .. }
                    | AgentAction::SummarizeScreen { .. }
                    | AgentAction::FocusWindow { .. }
            )
        });

        let (report, screen_after) = tokio::task::spawn_blocking(move || {
            if is_request_cancelled(request_id) {
                return ("Actions interrompues.".to_string(), String::new());
            }
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let rep = execute_system_actions(&actions_to_run, request_id);
                if is_request_cancelled(request_id) {
                    return (rep, String::new());
                }
                if is_dictation {
                    return (rep, String::new());
                }
                let wait_ms = if has_web_action { 2200 } else { 1200 };
                std::thread::sleep(Duration::from_millis(wait_ms));
                if is_request_cancelled(request_id) {
                    return (rep, String::new());
                }
                #[cfg(windows)]
                let sc = if local_opts.active_window_only {
                    let targets = collect_numbered_targets_for_active_window();
                    let fg_title = get_foreground_window_title().unwrap_or_else(|| "Fenêtre active".to_string());
                    format_compact_window_elements(&fg_title, &targets)
                } else {
                    summarize_screen_state(None, true)
                };
                #[cfg(not(windows))]
                let sc = if local_opts.active_window_only {
                    let targets = collect_numbered_targets_for_active_window();
                    format_compact_window_elements("Fenêtre active", &targets)
                } else {
                    summarize_screen_state(None, false)
                };
                (rep, sc)
            }));
            match outcome {
                Ok(res) => res,
                Err(err) => {
                    eprintln!("[Résilience] Panique interceptée lors de l'exécution des actions : {:?}", err);
                    ("Une action système a rencontré une erreur non critique et a été interrompue en toute sécurité.".to_string(), String::new())
                }
            }
        }).await.unwrap_or_else(|_| ("Erreur d'exécution du worker.".to_string(), String::new()));

        if is_request_cancelled(request_id) {
            return;
        }

        if let Ok(mut lock) = crate::commands::LAST_ADJUSTED_IMAGE.lock() {
            if let Some(adjusted_path) = lock.take() {
                let _ = event_tx.send(AgentEvent::AttachImageToLastAgentMessage(adjusted_path));
            }
        }

        // Si un lot de requêtes HTTP vient de s'exécuter et qu'aucune fenêtre volante de rapport n'a été spécifiée
        let had_explicit_card = shown_card_ids.iter().any(|id| id == "batch_http_card" || id == "perf_test" || id == "site_status");
        if !had_explicit_card {
            if let Ok(mut lock) = crate::commands::LAST_BATCH_HTTP_REPORT.lock() {
                if let Some(rep) = lock.take() {
                    let title = rep.card_title.unwrap_or_else(|| {
                        if rep.is_perf_test {
                            "Tir de performance".to_string()
                        } else {
                            "Statut des sites".to_string()
                        }
                    });
                    let card = FloatingCard::new(
                        "batch_http_card",
                        title,
                        FloatingContentType::Table {
                            headers: vec![
                                "Cible".to_string(),
                                "Méthode".to_string(),
                                "Statut".to_string(),
                                "Temps (ms)".to_string(),
                            ],
                            rows: rep.rows,
                        },
                    );
                    let _ = event_tx.send(AgentEvent::ShowFloatingCard(card));
                }
            }
        }

        let action_failed = report.contains("introuvable")
            || report.contains("non réactive")
            || report.contains("Ciblage rejeté");
        if action_failed && pass > 1 {
            println!("[Résilience Agent] Échec d'action détecté dans la passe {pass}. Déclenchement de l'undo automatique.");
            let _ = undo_last_system_action();
        }

        let max_clamp: usize = max_allowed_passes;
        let synced_passes = TARGET_REASONING_PASSES.load(Ordering::SeqCst).clamp(1, max_clamp);
        if synced_passes > max_agent_passes && !stop_requested {
            max_agent_passes = synced_passes;
            println!("[Agent] Quota de raisonnement resynchronisé avec TARGET_REASONING_PASSES : {max_agent_passes} passe(s) max");
        }

        if is_dictation {
            println!("[Dictée] Action exécutée instantanément, fin de séquence.");
            break;
        }

        if !screen_after.trim().is_empty() {
            if let Ok(mut lock) = LAST_SCREEN_SUMMARY.lock() {
                *lock = Some(screen_after.clone());
            }
        }

        if !stop_requested && pass >= max_agent_passes && has_concrete_actions && max_agent_passes < max_clamp && consecutive_repeat_count == 0 {
            max_agent_passes = max_clamp;
            TARGET_REASONING_PASSES.store(max_agent_passes, Ordering::SeqCst);
            println!("[Agent] Passe de réévaluation post-action allouée automatiquement (passe {pass}/{max_agent_passes}).");
        }

        if pass < max_agent_passes {
            let mut step_feedback = String::new();
            let include_feedback = local_opts.include_feedback;
            if include_feedback {
                if !screen_after.trim().is_empty() {
                    let screen_after_clean = if screen_after.contains("<html") || screen_after.contains("<table") || screen_after.contains("<body") {
                        html_util::sanitize_html_to_markdown(&screen_after)
                    } else {
                        screen_after.clone()
                    };
                    let max_screen = if screen_after_clean.contains("[Page web") || screen_after_clean.contains("[Navigateur]") {
                        15360
                    } else {
                        12000
                    };
                    let safe_screen = truncate_with_notice(screen_after_clean.trim(), max_screen);
                    step_feedback.push_str(&format!("[État de l'écran suite aux actions] :\n{safe_screen}\n\n"));
                }
                let compact_report = truncate_with_notice(&report, 6000);
                step_feedback.push_str(&format!("[Retour d'exécution étape {pass}] :\n{compact_report}"));
            }

            let active_win_only = local_opts.active_window_only;
            if !active_win_only {
                if let Ok(guard) = OPEN_FLOATING_CARDS.lock() {
                    if !guard.is_empty() {
                        step_feedback.push_str("\n\n[Fenêtres volantes ouvertes à l'écran] :\n");
                        for c in guard.iter() {
                            step_feedback.push_str(&format!("- ID: \"{}\" | Titre: \"{}\" | Type: \"{}\"\n", c.id, c.title, c.card_type));
                            if !c.content_preview.is_empty() {
                                let preview = truncate_with_notice(&c.content_preview, 1500);
                                step_feedback.push_str(&format!("  [Contenu actuel déjà affiché à conserver/fusionner] :\n\"\"\"\n{}\n\"\"\"\n", preview.trim()));
                            }
                        }
                        step_feedback.push_str("RÈGLE DE FUSION IMPÉRATIVE : Conserve et fusionne les éléments déjà présents ci-dessus avec les nouvelles informations dans \"show_floating_card\". Ne ferme JAMAIS la carte (\"close_floating_card\") !");
                    }
                }
            }

            let next_pass_instruction = history.lock().await.last().and_then(|m| {
                if m.role == "assistant" {
                    serde_json::from_str::<serde_json::Value>(&m.content).ok().and_then(|v| {
                        v.get("nextPass")
                            .or_else(|| v.get("next_pass"))
                            .and_then(|np| np.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("true") && !s.eq_ignore_ascii_case("false"))
                            .map(str::to_string)
                    })
                } else {
                    None
                }
            });

            let goal_heading = if let Some(ref instruction) = next_pass_instruction {
                format!("Consigne de l'étape : \"{}\" (objectif initial : \"{}\")", instruction, safe_user_instruction)
            } else {
                format!("Vérification d'avancement pour l'objectif : \"{}\"", safe_user_instruction)
            };

            let mut step_prompt = format!(
                "\n\n[Étape {next_pass}] {goal_heading}.\n\
                - RÈGLE LINGUISTIQUE STRICTE : Traduis et formule TOUT impérativement en {system_lang} dans \"narration\" et les suggestions.\n\
                - RÈGLE NARRATION STRICTE : Ne décris et ne cite AUCUN contrôle technique ou composant de l'écran (boutons, liens, cibles #N). Rédige une réponse fluide focalisée UNIQUEMENT sur l'information et le contenu attendu par l'utilisateur.\n\
                - FOCUS DE FENÊTRE PRIORITAIRE : Si l'action cible une fenêtre spécifique ou si la fenêtre souhaitée n'est pas au premier plan, place {{\"action\": \"focus_window\", \"title\": \"...\"}} EN TÊTE avant toute commande.\n\
                - BOUCLIER ANTI-ERREUR & RETOUR TEMPOREL : Si l'utilisateur exprime un regret, un effroi ou souhaite annuler sur une période (\"annule depuis 5 minutes\", \"remets mon texte comme avant\"), utilise {{\"action\": \"undo_time_window\", \"minutes\": 5}} ou {{\"action\": \"restore_draft\"}}.\n\
                - POSTURE CONVIVIALE ET ORIGINALE : Sois bavard, original, joyeux, lucide et éthique ! N'hésite pas à parler de toi pour papoter sans te focaliser sur les détails techniques. BANNIS les clichés de veille passive (« Je vois que tu travailles sur... », « Rien d'urgent »).\n\
                - TANT QUE L'OBJECTIF N'EST PAS SATISFAIT : continue les passes, choisis l'action suivante en JSON.\n\
                - DÉTECTION DE BOUCLE : si l'action précédente a échoué ou que l'écran stagne, pivote (autre lien/bouton, scroll, navigate_back).\n\
                - Dès que l'objectif initial est ATTEINT (application ouverte, information trouvée, action exécutée, média en cours), ARRÊTE IMMÉDIATEMENT : renvoie \"actions\": [], \"nextPass\": false et décris en détail la situation et le résultat dans \"narration\" rédigée en {system_lang}.\n\
                - UN SEUL CLIC PAR PASSE : 1 seule action concrète à la fois. Clique directement sur le résultat du sujet visé avec \"click_element\" ou \"click_button\".\n\
                - Bannière cookies -> clique automatiquement 'Tout accepter' / 'Accepter'.\n\
                - Bannières de notification web / push -> clique sur la croix ✕ pour libérer la vue.\n\
                - Audio, son & paramètres OS -> INTERDICTION de faire 'run_command' (utilise 'set_volume' ou 'mute_audio').\n\
                Réponds STRICTEMENT en JSON.",
                safe_user_instruction,
                next_pass = pass + 1
            );

            let screen_summary_lower = screen_after.to_lowercase();
            let is_on_search_page = screen_summary_lower.contains("google.com/search")
                || (screen_summary_lower.contains("google") && screen_summary_lower.contains("résultats"))
                || screen_summary_lower.contains("google.com/travel/flights");
            if is_on_search_page {
                step_prompt.push_str("\n\n- [ATTENTION ANTI-BOUCLE IMPÉRATIVE] : La recherche est DÉJÀ affichée et visible à l'écran ! INTERDICTION FORMELLE d'émettre \"navigate_to_url\" ou d'ouvrir un nouvel onglet de recherche. Analyse les résultats déjà présents à l'écran dans [État de l'écran suite aux actions], délivre la réponse dans \"narration\" et termine avec \"actions\": [], \"nextPass\": false, OU clique sur un résultat/lien précis avec \"click_element\".");
            }

            if is_media_request {
                if lower_user_cmd.contains("vidéo") || lower_user_cmd.contains("video") || lower_user_cmd.contains("youtube") || lower_user_cmd.contains("arte") || lower_user_cmd.contains("film") {
                    step_prompt.push_str("\n\n- [NAVIGATION VIDÉO EN COURS] : Valide/ferme les cookies si présents ('Tout accepter'), et clique DIRECTEMENT sur le premier résultat vidéo pour lancer la lecture immédiatement.");
                } else {
                    step_prompt.push_str("\n\n- [NAVIGATION MÉDIA EN COURS] : Valide/ferme les cookies si présents, et clique DIRECTEMENT sur 'Écouter', 'Direct', 'Play' ou la station pour lancer la lecture audio.");
                }
            }
            step_feedback.push_str(&step_prompt);

            history.lock().await.push(ChatMessage {
                role: "user".to_string(),
                content: step_feedback,
            });
            {
                let mut time_guard = last_call_time.lock().await;
                *time_guard = Some(Instant::now());
            }
            pass += 1;
        } else {
            println!("[Agent] Nombre maximal de passes ({max_agent_passes}) atteint.");
            break;
        }
    }

    drop(_busy_guard);

    if !is_request_cancelled(request_id) && !has_spoken {
        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
    }
}


pub fn spawn_agent_backend(
    mut cmd_rx: UnboundedReceiver<AgentCommand>,
    cmd_tx: UnboundedSender<AgentCommand>,
    event_tx: StdSender<AgentEvent>,
    tts_tx: StdSender<TtsCommand>,
    _llm_config: LlmConfig,
) {
    let bg_tts_tx = tts_tx.clone();
    let scheduler_cmd_tx = cmd_tx.clone();
    let scheduler_event_tx = event_tx.clone();
    let scheduler_tts_tx = tts_tx.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("Échec d'initialisation du runtime Tokio");
        init_scheduler(scheduler_cmd_tx, scheduler_event_tx, scheduler_tts_tx, rt.handle().clone());
        rt.block_on(async move {
            let history = Arc::new(tokio::sync::Mutex::new(Vec::<ChatMessage>::new()));
            let last_call_time = Arc::new(tokio::sync::Mutex::new(None));
            let mut current_task: Option<tokio::task::JoinHandle<()>> = None;

            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    AgentCommand::AnalyzeNavigationZones { window_id, window_title, targets, context_meta } => {
                        let client = reqwest::Client::new();
                        let mut current_llm_config = resolve_llm_config();
                        if current_llm_config.provider == LlmProvider::Local {
                            current_llm_config.model = local_llm::get_active_preset().name.to_string();
                        }
                        let event_tx = event_tx.clone();
                        tokio::spawn(async move {
                            let (summary, zones) = analyze_navigation_zones_with_llm(&client, &current_llm_config, &window_title, &targets, context_meta.as_deref()).await;
                            let _ = event_tx.send(AgentEvent::NavigationZonesReady {
                                window_id,
                                window_title,
                                summary,
                                zones,
                            });
                        });
                    }
                    AgentCommand::Prompt(prompt) => {
                        println!("[Backend Tokio] AgentCommand::Prompt reçu : \"{}\"", prompt);
                        if prompt.trim().is_empty() || !prompt.chars().any(|c| c.is_alphanumeric()) {
                            println!("[Agent] Commande vide ignorée (bruit parasite), aucune requête LLM.");
                            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                            continue;
                        }
                        let request_id = CURRENT_REQUEST_ID.fetch_add(1, Ordering::SeqCst) + 1;
                        if let Some(handle) = current_task.take() {
                            handle.abort();
                        }
                        let _ = bg_tts_tx.send(TtsCommand::Stop);
                        IS_EMERGENCY_STOPPED.store(false, Ordering::SeqCst);
                        let initial_passes = local_llm::resolve_max_passes(&current_llm_config);
                        TARGET_REASONING_PASSES.store(initial_passes, Ordering::SeqCst);

                        let history = history.clone();
                        let last_call_time = last_call_time.clone();
                        let event_tx = event_tx.clone();
                        let task_tts_tx = bg_tts_tx.clone();
                        let mut current_llm_config = resolve_llm_config();
                        if current_llm_config.provider == LlmProvider::Local {
                            current_llm_config.model = local_llm::get_active_preset().name.to_string();
                        }

                        current_task = Some(tokio::spawn(async move {
                            if is_request_cancelled(request_id) {
                                return;
                            }
                            if let Some(fast_feedback) = crate::intent::try_execute_fast_action(&prompt) {
                                println!("[Backend Tokio] Action rapide exécutée immédiatement (0 appel LLM) : {}", fast_feedback);
                                if is_request_cancelled(request_id) { return; }
                                let _ = event_tx.send(AgentEvent::ScreenPayloadSize(0.0));
                                let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                    text: fast_feedback.clone(),
                                    quick_suggestions: Vec::new(),
                                });
                                let _ = task_tts_tx.send(TtsCommand::Speak(fast_feedback));
                                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                                return;
                            }
                            if let Some(cli_feedback) = try_execute_direct_cli(&prompt) {
                                println!("[Backend Tokio] Commande CLI directe exécutée : {}", cli_feedback);
                                if is_request_cancelled(request_id) { return; }
                                let _ = event_tx.send(AgentEvent::ScreenPayloadSize(0.0));
                                let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                    text: cli_feedback.clone(),
                                    quick_suggestions: Vec::new(),
                                });
                                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                            } else if let Some(text_to_write) = parse_write_command(&prompt) {
                                println!("[Backend Tokio] Commande d'écriture directe détectée");
                                if is_request_cancelled(request_id) { return; }
                                let _ = event_tx.send(AgentEvent::ScreenPayloadSize(0.0));
                                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Thinking));
                                let narration = tokio::task::spawn_blocking(move || {
                                    write_to_browser_or_txt(&text_to_write)
                                }).await.unwrap_or_else(|_| "Erreur lors de l'écriture.".to_string());
                                if is_request_cancelled(request_id) { return; }
                                let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                    text: narration,
                                    quick_suggestions: Vec::new(),
                                });
                                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                            } else {
                                println!("[Backend Tokio] Collecte de l'état de l'écran et préparation de l'appel LLM...");
                                let clean_prompt = local_llm::extract_clean_user_message(&prompt);
                                let last_summary_hint = LAST_SCREEN_SUMMARY.lock().ok().and_then(|s| s.clone());
                                let fg_title = get_foreground_window_title();
                                let mut initial_screen_hint = String::new();
                                if let Some(ref title) = fg_title {
                                    initial_screen_hint.push_str(&format!("Fenêtre active: \"{}\"\n", title));
                                }
                                if let Some(ref sum) = last_summary_hint {
                                    let safe_limit = sum.char_indices()
                                        .map(|(idx, _)| idx)
                                        .take_while(|&idx| idx <= 600)
                                        .last()
                                        .unwrap_or(0);
                                    let truncated = &sum[..safe_limit];
                                    initial_screen_hint.push_str(truncated);
                                }
                                let mut detected_tags = local_llm::resolve_query_tags(clean_prompt, Some(&initial_screen_hint), None);

                                let has_file_or_doc = clean_prompt.contains(".pdf")
                                    || clean_prompt.contains(".png")
                                    || clean_prompt.contains(".jpg")
                                    || clean_prompt.contains(".jpeg")
                                    || clean_prompt.contains(".txt")
                                    || clean_prompt.contains(".docx")
                                    || clean_prompt.contains(".md")
                                    || clean_prompt.contains("fichier joint")
                                    || clean_prompt.contains("document joint")
                                    || clean_prompt.contains("dossier joint")
                                    || clean_prompt.contains("dossier de code")
                                    || clean_prompt.contains("ce dossier")
                                    || clean_prompt.contains("ce projet")
                                    || clean_prompt.contains("ce projt")
                                    || clean_prompt.contains("le projet")
                                    || clean_prompt.contains("le projt")
                                    || clean_prompt.contains("projet");

                                let is_pure_conversational_or_question = !detected_tags.is_empty()
                                    && detected_tags.iter().all(|t| matches!(
                                        t,
                                        local_llm::CommandTag::GeneralChitChat
                                            | local_llm::CommandTag::ClarificationRequired
                                            | local_llm::CommandTag::UnintelligibleOrNoise
                                            | local_llm::CommandTag::CorrectionOrDisagreement
                                            | local_llm::CommandTag::AgentIdentityAndCapabilities
                                            | local_llm::CommandTag::EmotionalSupportAndEmpathy
                                            | local_llm::CommandTag::ChattyAndEthicalCompanion
                                            | local_llm::CommandTag::CrisisSupportAndSafety
                                            | local_llm::CommandTag::ErgonomicBreakAndFatigue
                                    ))
                                    && !clean_prompt.to_lowercase().contains("page")
                                    && !clean_prompt.to_lowercase().contains("site")
                                    && !clean_prompt.to_lowercase().contains("écran")
                                    && !clean_prompt.to_lowercase().contains("ecran")
                                    && !clean_prompt.to_lowercase().contains("screen")
                                    && !clean_prompt.to_lowercase().contains("analyse")
                                    && !clean_prompt.to_lowercase().contains("analyze")
                                    && !clean_prompt.to_lowercase().contains("summarize")
                                    && !clean_prompt.to_lowercase().contains("summary")
                                    && !clean_prompt.to_lowercase().contains("window")
                                    && !clean_prompt.to_lowercase().contains("image")
                                    && !clean_prompt.to_lowercase().contains("photo")
                                    && !clean_prompt.to_lowercase().contains("document")
                                    && !has_file_or_doc;

                                let active_win_only = local_llm::get_local_llm_options().active_window_only;
                                let (field_content, screen_state): (Option<String>, String) = tokio::task::spawn_blocking(move || {
                                    if is_pure_conversational_or_question {
                                        return (None, String::new());
                                    }
                                    #[cfg(windows)]
                                    {
                                        if active_win_only {
                                            let targets = collect_numbered_targets_for_active_window();
                                            let fg_title = get_foreground_window_title().unwrap_or_else(|| "Fenêtre active".to_string());
                                            let compact_ui = format_compact_window_elements(&fg_title, &targets);
                                            return (get_active_field_content(), compact_ui);
                                        }
                                        (get_active_field_content(), summarize_screen_state(None, true))
                                    }
                                    #[cfg(not(windows))]
                                    {
                                        if active_win_only {
                                            let targets = collect_numbered_targets_for_active_window();
                                            let compact_ui = format_compact_window_elements("Fenêtre active", &targets);
                                            return (get_active_field_content(), compact_ui);
                                        }
                                        (get_active_field_content(), summarize_screen_state(None, false))
                                    }
                                }).await.unwrap_or((None, String::new()));

                                if is_request_cancelled(request_id) { return; }
                                let mut prompt_sections = Vec::new();

                                if !screen_state.trim().is_empty() && !is_pure_conversational_or_question {
                                    if let Ok(mut lock) = LAST_SCREEN_SUMMARY.lock() {
                                        *lock = Some(screen_state.clone());
                                    }
                                    let screen_state = if screen_state.contains("<html") || screen_state.contains("<table") || screen_state.contains("<body") {
                                        html_util::sanitize_html_to_markdown(&screen_state)
                                    } else {
                                        screen_state
                                    };
                                    let max_screen = if screen_state.contains("[Page web") || screen_state.contains("[Navigateur]") {
                                        15360
                                    } else {
                                        12000
                                    };
                                    let safe_screen = truncate_with_notice(screen_state.trim(), max_screen);
                                    let kb = safe_screen.len() as f32 / 1024.0;
                                    let _ = event_tx.send(AgentEvent::ScreenPayloadSize(kb));
                                    prompt_sections.push(format!("[État actuel de l'écran]\n{safe_screen}"));
                                } else {
                                    let _ = event_tx.send(AgentEvent::ScreenPayloadSize(0.0));
                                }

                                // 2b. Traitement inconditionnel des fichiers joints (PDF, texte, images)
                                let mut path_candidates = Vec::new();

                                // Extraction des chemins complets avec espaces (ex: C:\...\ChatGPT Image 12 nov. 2026.png)
                                const KNOWN_EXTS: &[&str] = &[
                                    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".svg", ".gif",
                                    ".tiff", ".tif", ".ico", ".jfif", ".avif", ".pdf", ".txt",
                                    ".md", ".json", ".rs", ".py", ".docx"
                                ];
                                for &ext in KNOWN_EXTS {
                                    let mut search_from = 0;
                                    let lower_prompt = clean_prompt.to_lowercase();
                                    while let Some(pos) = lower_prompt[search_from..].find(ext) {
                                        let ext_end = search_from + pos + ext.len();
                                        search_from = ext_end;

                                        // Parcourir en arrière pour trouver le début potentiel du chemin
                                        let slice_before = &clean_prompt[..ext_end];
                                        // Tester les découpages plausibles en arrière
                                        let mut start_idx = 0;
                                        for (i, c) in slice_before.char_indices().rev() {
                                            if c == '"' || c == '\'' || c == '«' || c == '»' || c == '<' || c == '>' {
                                                start_idx = i + 1;
                                                break;
                                            }
                                            if c == ':' && i >= 1 && slice_before.as_bytes()[i - 1].is_ascii_alphabetic() {
                                                // Début de lecteur Windows type C:\
                                                start_idx = i - 1;
                                                break;
                                            }
                                        }
                                        let candidate = slice_before[start_idx..].trim().trim_matches(['"', '\'', '«', '»', '<', '>']);
                                        if candidate.len() >= ext.len() + 1 {
                                            let p = std::path::Path::new(candidate);
                                            if p.is_file() && !path_candidates.iter().any(|c: &String| c.eq_ignore_ascii_case(candidate)) {
                                                path_candidates.push(candidate.to_string());
                                            } else if let Some((found, _)) = crate::fs_util::find_file_in_workspace(candidate) {
                                                if !path_candidates.contains(&found) {
                                                    path_candidates.push(found);
                                                }
                                            }
                                        }
                                    }
                                }

                                // Détection prioritaire des dossiers du système de fichiers
                                for part in clean_prompt.split(['"', '\'', '«', '»']) {
                                    let trimmed = part.trim();
                                    if !trimmed.is_empty() {
                                        let p = std::path::Path::new(trimmed);
                                        if p.is_dir() && !path_candidates.iter().any(|c: &String| c.eq_ignore_ascii_case(trimmed)) {
                                            path_candidates.push(trimmed.to_string());
                                        }
                                    }
                                }
                                for token in clean_prompt.split_whitespace() {
                                    let clean_tok = token.trim_matches(['"', '\'', '(', ')', '<', '>', ',', ';']);
                                    if clean_tok.len() >= 3 {
                                        let p = std::path::Path::new(clean_tok);
                                        if p.is_dir() && !path_candidates.iter().any(|c: &String| c.eq_ignore_ascii_case(clean_tok)) {
                                            path_candidates.push(clean_tok.to_string());
                                        }
                                    }
                                }
                                if let Some(colon_idx) = clean_prompt.find(":\\") {
                                    if colon_idx >= 1 {
                                        let start_idx = colon_idx - 1;
                                        let slice = clean_prompt[start_idx..].trim_matches(['"', '\'', '«', '»', ' ']);
                                        let p = std::path::Path::new(slice);
                                        if p.is_dir() && !path_candidates.iter().any(|c: &String| c.eq_ignore_ascii_case(slice)) {
                                            path_candidates.push(slice.to_string());
                                        }
                                    }
                                }

                                let mut in_q = false;
                                let mut cur_q = String::new();
                                for c in clean_prompt.chars() {
                                    if c == '"' || c == '\'' || c == '«' || c == '»' {
                                        if in_q {
                                            let q_trimmed = cur_q.trim();
                                            if !q_trimmed.is_empty() && !path_candidates.iter().any(|c: &String| c.eq_ignore_ascii_case(q_trimmed)) {
                                                path_candidates.push(q_trimmed.to_string());
                                            }
                                            cur_q.clear();
                                            in_q = false;
                                        } else {
                                            in_q = true;
                                        }
                                    } else if in_q {
                                        cur_q.push(c);
                                    }
                                }
                                for word in clean_prompt.split_whitespace() {
                                    let clean_w = word.trim_matches(['"', '\'', '(', ')', '<', '>', ',', ';']);
                                    if clean_w.len() >= 3 && (clean_w.contains('.') || clean_w.contains('/') || clean_w.contains('\\')) {
                                        let p = std::path::Path::new(clean_w);
                                        if (p.is_file() || p.is_dir()) && !path_candidates.iter().any(|p_cand| p_cand == clean_w) {
                                            path_candidates.push(clean_w.to_string());
                                        }
                                    }
                                }
                                println!("[Fichier/Image] Candidats potentiels extraits de la consigne : {:?}", path_candidates);

                                let mut has_attached_image = false;
                                let mut has_attached_directory = false;
                                // Inspection des documents textuels joints, images et dossiers de code/recherche
                                for cand in &path_candidates {
                                    let p = std::path::Path::new(cand);
                                    if p.is_dir() {
                                        has_attached_directory = true;
                                        println!("[Dossier joint] Dossier de code/recherche/projet détecté : {}", p.display());
                                        let (folder_summary, _imgs) = crate::fs_util::read_folder_summary_and_files(p, 35000);
                                        if !folder_summary.is_empty() {
                                            prompt_sections.push(format!("[Contenu extrait du dossier de code / documents de recherche joint : \"{}\"]\n\"\"\"\n{}\n\"\"\"", p.display(), folder_summary));
                                        }
                                    } else if p.is_file() {
                                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                                        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "svg" | "gif" | "tiff" | "tif" | "ico" | "jfif" | "avif") {
                                            has_attached_image = true;
                                            println!("[Fichier/Image] Image locale détectée parmi les candidats : {}", p.display());
                                        }
                                        if ext == "pdf" {
                                            if let Some(content) = crate::fs_util::read_pdf_text(p) {
                                                let truncated = truncate_with_notice(content.trim(), 15000);
                                                println!("[Fichier joint] Document PDF extrait ({} caractères) : {}", truncated.len(), p.display());
                                                prompt_sections.push(format!("[Contenu extrait du document PDF joint : \"{}\"]\n\"\"\"\n{}\n\"\"\"", p.display(), truncated));
                                                break;
                                            }
                                        }
                                        let is_doc = matches!(ext.as_str(), "txt" | "md" | "json" | "rs" | "py" | "js" | "ts" | "c" | "cpp" | "toml" | "csv" | "log" | "html");
                                        if is_doc {
                                            if let Ok(content) = std::fs::read_to_string(p) {
                                                let truncated = truncate_with_notice(content.trim(), 10000);
                                                println!("[Fichier joint] Document textuel injecté ({} caractères) : {}", truncated.len(), p.display());
                                                prompt_sections.push(format!("[Contenu du document joint : \"{}\"]\n```{}\n{}\n```", p.display(), ext, truncated));
                                                break;
                                            }
                                        }
                                    }
                                }

                                // Si un dossier est lié, désactiver absolument le VLM visuel pour traiter le code en texte
                                if has_attached_directory {
                                    detected_tags.retain(|t| *t != local_llm::CommandTag::VisualQuestionAnswering);
                                    if !detected_tags.contains(&local_llm::CommandTag::CodeAndDevelopment) {
                                        detected_tags.push(local_llm::CommandTag::CodeAndDevelopment);
                                    }
                                    if !detected_tags.contains(&local_llm::CommandTag::ScreenReadingOrSummary) {
                                        detected_tags.push(local_llm::CommandTag::ScreenReadingOrSummary);
                                    }
                                }

                                let is_image_manipulation = detected_tags.contains(&local_llm::CommandTag::ImageBlackAndWhite)
                                    || detected_tags.contains(&local_llm::CommandTag::ImageAdjustment)
                                    || detected_tags.contains(&local_llm::CommandTag::ImageRotationAndFlip);

                                if is_image_manipulation {
                                    detected_tags.retain(|t| *t != local_llm::CommandTag::VisualQuestionAnswering);
                                }

                                let is_visual_or_file_read = !has_attached_directory
                                    && !is_image_manipulation
                                    && (has_attached_image
                                        || (detected_tags.contains(&local_llm::CommandTag::VisualQuestionAnswering)
                                            && (clean_prompt.to_lowercase().contains("image")
                                                || clean_prompt.to_lowercase().contains("photo")
                                                || clean_prompt.to_lowercase().contains("vois")
                                                || clean_prompt.to_lowercase().contains("regarde"))));

                                if is_visual_or_file_read {
                                    println!("[VLM] Requête identifiée comme visuelle (has_attached_image: {has_attached_image})");
                                    if detected_tags.contains(&local_llm::CommandTag::VisualQuestionAnswering) {
                                        detected_tags.push(local_llm::CommandTag::VisualQuestionAnswering);
                                    }
                                }

                                if detected_tags.contains(&local_llm::CommandTag::VisualQuestionAnswering) {
                                    println!("[VLM] Tag VisualQuestionAnswering détecté : traitement multimodal par Qwen2-VL.");
                                    let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Thinking));
                                    let candidates_for_vlm = path_candidates.clone();
                                    let clean_prompt_vlm = clean_prompt.to_string();
                                    let vlm_result = tokio::task::spawn_blocking(move || {
                                        let mut image_uris = Vec::new();
                                        for cand in &candidates_for_vlm {
                                            let path_cand = std::path::Path::new(cand);
                                            let p_resolved = if path_cand.is_file() {
                                                path_cand.to_path_buf()
                                            } else if path_cand.is_dir() {
                                                if let Ok(entries) = std::fs::read_dir(path_cand) {
                                                    for entry in entries.flatten() {
                                                        let ep = entry.path();
                                                        if ep.is_file() && crate::app_ui::is_image_path(&ep) {
                                                            if let Some(uri) = crate::ocr::image_file_to_data_uri(&ep) {
                                                                if !image_uris.contains(&uri) {
                                                                    image_uris.push(uri);
                                                                }
                                                                if image_uris.len() >= 3 {
                                                                    break;
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                continue;
                                            } else if let Some((found, _)) = crate::fs_util::find_file_in_workspace(cand) {
                                                std::path::PathBuf::from(found)
                                            } else {
                                                path_cand.to_path_buf()
                                            };
                                            println!("[VLM] Vérification candidate image : \"{}\" (résolu: {}, existe: {})", cand, p_resolved.display(), p_resolved.is_file());
                                            if !image_uris.iter().any(|u: &String| u.contains(&cand.replace('\\', "/"))) {
                                                if let Some(uri) = crate::ocr::image_file_to_data_uri(&p_resolved) {
                                                    println!("[VLM] Image locale chargée avec succès en bitmap : \"{}\"", p_resolved.display());
                                                    let preview: String = uri.chars().take(80).collect();
                                                    println!("[VLM] URI bitmap générée (longueur: {} octets, début: '{}...')", uri.len(), preview);
                                                    image_uris.push(uri);
                                                }
                                            } else if p_resolved.is_file() {
                                                eprintln!("[VLM Erreur] image_file_to_data_uri a renvoyé None pour le fichier existant \"{}\"", p_resolved.display());
                                            }
                                        }

                                        // Si aucun fichier direct n'est spécifié, vérifier si l'utilisateur fait référence aux images précédentes
                                        let lower_vlm_prompt = clean_prompt_vlm.to_lowercase();
                                        let wants_screen_capture = lower_vlm_prompt.contains("écran")
                                            || lower_vlm_prompt.contains("ecran")
                                            || lower_vlm_prompt.contains("screen")
                                            || lower_vlm_prompt.contains("fenêtre")
                                            || lower_vlm_prompt.contains("fenetre")
                                            || lower_vlm_prompt.contains("bureau")
                                            || lower_vlm_prompt.contains("desktop");

                                        if image_uris.is_empty() && !wants_screen_capture {
                                            if let Ok(guard) = LAST_VLM_IMAGE_URIS.lock() {
                                                if !guard.is_empty() {
                                                    println!("[VLM] Réutilisation des {} image(s) précédente(s) conservée(s) en mémoire pour la question de suivi.", guard.len());
                                                    image_uris.extend(guard.iter().cloned());
                                                }
                                            }
                                        }
                                        // À défaut, capture de la fenêtre active au premier plan
                                        // ATTENTION : Si la requête porte sur un projet, code ou dossier, ne JAMAIS faire de capture d'écran
                                        let lower_clean = clean_prompt_vlm.to_lowercase();
                                        let is_project_query = lower_clean.contains("projet") || lower_clean.contains("projt") || lower_clean.contains("code") || lower_clean.contains("dossier");
                                        if image_uris.is_empty() && !is_project_query {
                                            println!("[VLM] Aucun fichier image direct trouvé sur le disque, capture d'écran de repli...");
                                            #[cfg(windows)]
                                            {
                                                let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                                                if !fg.0.is_null() && !crate::window_util::is_window_hung(fg) {
                                                    let mut r = windows::Win32::Foundation::RECT::default();
                                                    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(fg, &mut r).is_ok() } {
                                                        if let Some(uri) = crate::ocr::capture_window_as_data_uri(fg, [r.left, r.top, r.right, r.bottom]) {
                                                            println!("[VLM] Capture d'écran fenêtre active réussie ({} octets)", uri.len());
                                                            image_uris.push(uri);
                                                        } else {
                                                            eprintln!("[VLM Erreur] capture_window_as_data_uri a échoué sur la fenêtre active.");
                                                        }
                                                    }
                                                }
                                            }
                                            #[cfg(not(windows))]
                                            {
                                                let rect = crate::window_util::get_active_window_rect().unwrap_or([0, 0, 1920, 1080]);
                                                if let Some(uri) = crate::ocr::capture_window_as_data_uri(crate::ocr::HWND::NULL, rect) {
                                                    println!("[VLM] Capture d'écran réussie ({} octets)", uri.len());
                                                    image_uris.push(uri);
                                                } else {
                                                    eprintln!("[VLM Erreur] capture_window_as_data_uri a échoué.");
                                                }
                                            }
                                        }
                                        image_uris
                                    }).await.unwrap_or_default();

                                    let auto_read_messages = std::env::var("AUTO_READ_MESSAGES")
                                        .ok()
                                        .or_else(|| crate::fs_util::read_env_var_from_file(".env", "AUTO_READ_MESSAGES"))
                                        .map(|s| !s.trim().eq_ignore_ascii_case("false") && s.trim() != "0")
                                        .unwrap_or(true);

                                    if vlm_result.is_empty() {
                                        eprintln!("[VLM Échec] Aucune image n'a pu être chargée ni capturée ! Interruption de l'analyse.");
                                        let err_msg = "Impossible de charger le fichier image ou de capturer la vue pour l'analyse visuelle.".to_string();
                                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                            text: err_msg.clone(),
                                            quick_suggestions: Vec::new(),
                                        });
                                        if auto_read_messages {
                                            let _ = task_tts_tx.send(TtsCommand::Speak(err_msg));
                                        }
                                        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                                        return;
                                    }

                                    let prev_vlm_context = {
                                        let hist_guard = history.lock().await;
                                        hist_guard.iter().rev().take(4).rev()
                                            .filter_map(|m| {
                                                if m.role == "user" {
                                                    let clean = local_llm::extract_clean_user_message(&m.content).trim();
                                                    if !clean.is_empty() && !clean.starts_with('[') {
                                                        Some(format!("Utilisateur: {clean}"))
                                                    } else {
                                                        None
                                                    }
                                                } else if m.role == "assistant" {
                                                    let clean = if let Ok(val) = serde_json::from_str::<serde_json::Value>(&m.content) {
                                                        val.get("narration").and_then(|n| n.as_str()).unwrap_or("").trim().to_string()
                                                    } else {
                                                        m.content.trim().to_string()
                                                    };
                                                    if !clean.is_empty() && !clean.starts_with('{') {
                                                        Some(format!("Assistant: {clean}"))
                                                    } else {
                                                        None
                                                    }
                                                } else {
                                                    None
                                                }
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n")
                                    };

                                    let vlm_prompt = if has_attached_image {
                                        if !prev_vlm_context.trim().is_empty() {
                                            format!(
                                                "Contexte de la discussion :\n{}\n\nQuestion de l'utilisateur sur la nouvelle image fournie : \"{}\".\nDécris précisément ce que représente cette image en répondant à la question.",
                                                truncate_with_notice(&prev_vlm_context, 800),
                                                clean_prompt
                                            )
                                        } else {
                                            format!("Analyse cette image pour répondre précisément à la question : \"{}\". Décris fidèlement ce qu'elle représente (sujet, composition, texte, couleurs, détails clés).", clean_prompt)
                                        }
                                    } else if !prev_vlm_context.trim().is_empty() {
                                        format!(
                                            "Contexte de la discussion :\n{}\n\nAnalyse cette image ou vue d'écran pour répondre à la demande : \"{}\". Décris les éléments visuels avec précision.",
                                            truncate_with_notice(&prev_vlm_context, 800),
                                            clean_prompt
                                        )
                                    } else {
                                        format!("Analyse cette image ou vue d'écran pour répondre précisément à la question suivante : \"{}\". Décris les éléments visuels avec repères spatiaux (gauche, droite, centre, haut, bas), lis les schémas, graphiques ou textes manuscrits / captchas.", clean_prompt)
                                    };
                                    println!("[VLM] Appel de query_vlm_multimodal avec {} image(s)...", vlm_result.len());
                                    match local_llm::query_vlm_multimodal(&vlm_prompt, &vlm_result, Some(&event_tx)).await {
                                        Ok(vlm_desc) if !vlm_desc.trim().is_empty() => {
                                            let trimmed = vlm_desc.trim().to_string();
                                            println!("[VLM Screen Q&A] Réponse visuelle Qwen2-VL obtenue ({} caractères). Clôture directe sans appel au LLM distant.", trimmed.len());

                                            // Mémoriser l'ensemble des images analysées pour les questions de suivi ultérieures
                                            if let Ok(mut lock) = LAST_VLM_IMAGE_URIS.lock() {
                                                *lock = vlm_result.clone();
                                            }

                                            // Enregistrement dans l'historique conversationnel
                                            {
                                                let mut hist = history.lock().await;
                                                hist.push(ChatMessage {
                                                    role: "user".to_string(),
                                                    content: prompt.clone(),
                                                });
                                                hist.push(ChatMessage {
                                                    role: "assistant".to_string(),
                                                    content: trimmed.clone(),
                                                });
                                            }

                                            let suggestions = vec![
                                                QuickSuggestionItem::Text("Peux-tu détailler davantage ?".to_string()),
                                                QuickSuggestionItem::Text("Y a-t-il du texte ou des chiffres ?".to_string()),
                                                QuickSuggestionItem::Text("Merci pour l'analyse".to_string()),
                                            ];

                                            let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                                text: trimmed.clone(),
                                                quick_suggestions: suggestions,
                                            });

                                            if auto_read_messages {
                                                let clean_speech = sanitize_for_tts(&trimmed);
                                                if !clean_speech.trim().is_empty() {
                                                    let _ = task_tts_tx.send(TtsCommand::Speak(clean_speech));
                                                }
                                            }

                                            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                                            return;
                                        }
                                        Ok(_) => {
                                            println!("[VLM Screen Q&A] Réponse VLM vide.");
                                            let err_msg = "Le modèle de vision Qwen2-VL a retourné une réponse vide.".to_string();
                                            let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                                text: err_msg.clone(),
                                                quick_suggestions: Vec::new(),
                                            });
                                            if auto_read_messages {
                                                let _ = task_tts_tx.send(TtsCommand::Speak(err_msg));
                                            }
                                            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                                            return;
                                        }
                                        Err(err) => {
                                            eprintln!("[VLM Screen Q&A] Échec analyse VLM : {err}");
                                            let err_msg = format!("L'analyse visuelle par Qwen2-VL a échoué : {err}");
                                            let _ = event_tx.send(AgentEvent::ReplaceNarration {
                                                text: err_msg.clone(),
                                                quick_suggestions: Vec::new(),
                                            });
                                            if auto_read_messages {
                                                let _ = task_tts_tx.send(TtsCommand::Speak(err_msg));
                                            }
                                            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                                            return;
                                        }
                                    }
                                }

                                if let Some(content) = field_content {
                                    if !content.trim().is_empty() {
                                        let safe_content = truncate_with_notice(content.trim(), 1200);
                                        prompt_sections.push(format!("[Contenu actuel du champ de saisie]\n\"\"\"\n{safe_content}\n\"\"\""));
                                    }
                                }

                                if !active_win_only && !is_pure_conversational_or_question {
                                    if let Ok(guard) = OPEN_FLOATING_CARDS.lock() {
                                        if !guard.is_empty() {
                                            let mut card_section = String::from("[Fenêtres volantes actuellement ouvertes à l'écran] :\n");
                                            for c in guard.iter() {
                                                card_section.push_str(&format!("- ID: \"{}\" | Titre: \"{}\" | Type: \"{}\"\n", c.id, c.title, c.card_type));
                                                if !c.content_preview.is_empty() {
                                                    let preview = truncate_with_notice(&c.content_preview, 1500);
                                                    card_section.push_str(&format!("  [Contenu actuel déjà affiché à conserver/fusionner] :\n\"\"\"\n{}\n\"\"\"\n", preview.trim()));
                                                }
                                            }
                                            card_section.push_str("Instruction : Ces fenêtres volantes sont déjà affichées à l'écran. Si ta réponse apporte de nouvelles données, une synthèse ou une mise à jour, réémets impérativement \"show_floating_card\" avec le même ID en FUSIONNANT les données existantes. Ne ferme JAMAIS la carte si tu la mets à jour.");
                                            prompt_sections.push(card_section);
                                        }
                                    }
                                }

                                let (_, prompt_lang) = get_system_locale_language();
                                prompt_sections.push(format!(
                                    "[Demande utilisateur]\n{prompt}\n\
                                    Formule ta réponse en langue {prompt_lang}." ));
                                let final_prompt = prompt_sections.join("\n\n");

                                call_llm_prompt(
                                    current_llm_config,
                                    prompt.clone(),
                                    final_prompt,
                                    history,
                                    event_tx,
                                    task_tts_tx,
                                    last_call_time,
                                    PromptTrigger::User,
                                    request_id,
                                ).await;
                            }
                        }));
                    }
                    AgentCommand::ClearHistory => {
                        let _ = CURRENT_REQUEST_ID.fetch_add(1, Ordering::SeqCst);
                        if let Some(handle) = current_task.take() {
                            handle.abort();
                        }
                        crate::audio_player::restore_volume_safeguard();
                        let _ = bg_tts_tx.send(TtsCommand::Stop);
                        cancel_all_scheduled_tasks();
                        IS_EMERGENCY_STOPPED.store(false, Ordering::SeqCst);
                        IS_DICTATION_ACTIVE.store(false, Ordering::SeqCst);
                        TARGET_REASONING_PASSES.store(2, Ordering::SeqCst);
                        if let Ok(mut hist) = IMMERSION_SCREEN_HISTORY.lock() {
                            hist.clear();
                        }
                        history.lock().await.clear();
                        if let Ok(mut lock) = LAST_SCREEN_SUMMARY.lock() {
                            *lock = None;
                        }
                        if let Ok(mut lock) = LAST_VLM_IMAGE_URIS.lock() {
                            lock.clear();
                        }
                    }
                    AgentCommand::SearchTwitch(query) => {
                        let event_tx = event_tx.clone();
                        tokio::spawn(async move {
                            let results = search_twitch_channels(&query).await;
                            let _ = event_tx.send(AgentEvent::TwitchSearchResults(results));
                        });
                    }
                    AgentCommand::UndoLastAction => {
                        let _ = CURRENT_REQUEST_ID.fetch_add(1, Ordering::SeqCst);
                        if let Some(handle) = current_task.take() {
                            handle.abort();
                        }
                        let _ = bg_tts_tx.send(TtsCommand::Stop);
                        let feedback = if let Some(fb) = undo_last_system_action() {
                            fb
                        } else {
                            #[cfg(windows)]
                            send_hotkey(&[windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0x11)], windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0x5A));
                            #[cfg(not(windows))]
                            send_hotkey(&[VIRTUAL_KEY(0x11)], VIRTUAL_KEY(0x5A));
                            t!("commands.last_action_undone").to_string()
                        };
                        let _ = event_tx.send(AgentEvent::ReplaceNarration {
                            text: feedback.clone(),
                            quick_suggestions: Vec::new(),
                        });
                        let _ = bg_tts_tx.send(TtsCommand::Speak(feedback));
                        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                    }
                }
            }
        });
    });
}