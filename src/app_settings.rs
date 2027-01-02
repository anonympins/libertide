use std::sync::atomic::Ordering;
use rust_i18n::t;
use std::time::{Duration, Instant};
use eframe::egui;
use eframe::egui::Color32;
use crate::clipboard::{
    get_clipboard_text, get_plain_clipboard_text
};
use crate::keyboard_hook::{
    apply_rebound_key,
    save_custom_key_remaps,
    CustomKeyRemap,
    SWITCH_DEBOUNCE_MS,
    SWITCH_LONG_PRESS_MS,
    is_steady_click_enabled, set_steady_click_enabled,
    is_prevent_accidental_drag, set_prevent_accidental_drag,
    is_bounce_keys_enabled, set_bounce_keys_enabled,
    get_bounce_keys_ms, set_bounce_keys_ms,
    is_tremor_filter_enabled, set_tremor_filter_enabled,
    is_spasm_shock_guard, set_spasm_shock_guard,
};
use crate::fs_util::{read_env_var_from_file, save_macros, write_env_var_to_file};
use crate::local_llm;
use crate::locale::get_system_locale_language;
use crate::overlay::{
    apply_dwell_to_response, make_slider_accessible, make_toggle_accessible,
    make_widget_accessible_and_activated, play_earcon, render_accessible_input, resolve_llm_config, Earcon,
};
use crate::theme::{localized_theme_desc, localized_theme_name, AppTheme, SettingsTab, ThemeColors};
use crate::types::{AgentEvent, AgentStatus, DisabilityPreset, LlmProvider, TtsCommand, VoiceProfile};
use crate::tts::sanitize_for_tts;
use crate::OverlayApp;

impl OverlayApp {
    /// Indique si la narration vocale / le balayage auditif est actuellement actif
    pub fn is_narration_active(&self) -> bool {
        !self.has_deaf_disability()
            && (crate::app_switch::is_auditory_scanning_enabled()
                || self.auto_read_agent_messages
                || self.has_visual_disability())
    }

    /// Nappe sonore et annonce vocale immédiate lors de la prise de focus d'un contrôle Libertide
    pub fn narrate_focused_widget(&self, id: egui::Id, label: &str, role_or_hint: Option<&str>) {
        if !self.is_narration_active() {
            return;
        }
        let clean_label = label.trim();
        if clean_label.is_empty() {
            return;
        }

        static LAST_FOCUSED_WIDGET: std::sync::Mutex<Option<(egui::Id, String)>> = std::sync::Mutex::new(None);

        let mut lock = match LAST_FOCUSED_WIDGET.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };

        if let Some((last_id, ref last_text)) = *lock {
            if last_id == id && last_text == clean_label {
                return;
            }
        }

        *lock = Some((id, clean_label.to_string()));

        let speech = if let Some(hint) = role_or_hint {
            let clean_hint = hint.trim();
            if !clean_hint.is_empty() && !clean_label.contains(clean_hint) {
                format!("{clean_label}, {clean_hint}")
            } else {
                clean_label.to_string()
            }
        } else {
            clean_label.to_string()
        };

        let _ = self.tts_sender.send(TtsCommand::Stop);
        let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&speech)));
    }

    /// Rend un bouton ou contrôle interactif accessible, avec retour de focus vocal instantané
    pub fn handle_accessible_widget(
        &self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        label: &str,
        role: Option<&str>,
        theme_accent: egui::Color32,
    ) -> bool {
        let is_hit = make_widget_accessible_and_activated(ui, response, theme_accent);
        if response.has_focus() {
            self.narrate_focused_widget(response.id, label, role);
        }
        is_hit
    }

    /// Rend une case à cocher accessible, en énonçant son état (coché / décoché) à la prise de focus
    pub fn handle_accessible_toggle(
        &self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        label: &str,
        is_checked: bool,
        theme_accent: egui::Color32,
    ) -> bool {
        let is_hit = make_toggle_accessible(ui, response, theme_accent);
        if response.has_focus() {
            let state_str = if is_checked { t!("roles.checked").to_string() } else { t!("roles.unchecked").to_string() };
            let state_hint = if state_str.is_empty() || state_str == "roles.checked" {
                if is_checked { "coché" } else { "décoché" }
            } else {
                &state_str
            };
            self.narrate_focused_widget(response.id, label, Some(state_hint));
        }
        is_hit
    }

    pub fn set_voice_clone_gender(&mut self, gender: &str) {
        if self.voice_guide_generating {
            return;
        }
        let clean = if gender.trim().eq_ignore_ascii_case("male") || gender.trim().eq_ignore_ascii_case("homme") {
            "male"
        } else {
            "female"
        };
        if self.voice_clone_gender == clean {
            return;
        }
        self.voice_clone_gender = clean.to_string();
        std::env::set_var("VOICE_CLONE_GENDER", clean);
        let _ = write_env_var_to_file(".env", "VOICE_CLONE_GENDER", clean);

        let gender_label = if clean == "male" { t!("voice.gender_male") } else { t!("voice.gender_female") };
        self.voice_status_feedback = Some(t!("voice.status_gender_configured", gender = gender_label).to_string());
        play_earcon(Earcon::Navigation);

        let tts_tx = self.tts_sender.clone();
        let event_tx = self.event_sender.clone();
        let is_clone_active = self.voice_gender == VoiceProfile::Clone;
        let clean_string = clean.to_string();

        std::thread::spawn(move || {
            let model_dir = std::path::PathBuf::from("models").join("voice-clone").join(&clean_string);
            match crate::tts::ensure_voice_clone_model_for_gender(&model_dir, &clean_string) {
                Ok(()) => {
                    let _ = tts_tx.send(TtsCommand::SetGender(VoiceProfile::Clone));
                    let g_label = if clean_string == "male" { t!("voice.gender_male") } else { t!("voice.gender_female") };
                    let _ = event_tx.send(AgentEvent::SilentNarration(t!("voice.status_model_loaded", gender = g_label).to_string()));
                }
                Err(e) => {
                    eprintln!("[TTS Clone] Erreur chargement modèle {clean_string}: {e}");
                }
            }
        });

        if is_clone_active {
            let _ = self.tts_sender.send(TtsCommand::SetGender(VoiceProfile::Clone));
        }
    }

    pub fn generate_new_voice_guide_phrase(&mut self) {
        if self.voice_guide_generating {
            return;
        }
        self.voice_guide_generating = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.voice_guide_rx = Some(rx);

        let config = resolve_llm_config();
        let (_, sys_lang) = get_system_locale_language();

        std::thread::spawn(move || {
            const FALLBACKS: &[&str] = &[
                "Portez ce vieux whisky au juge blond qui fume sur son île enchantée.",
                "Voix ambiguë d’un cœur qui, au zéphyr printanier, préfère les jattes de kiwis frais.",
                "Pendant que le vent souffle sur l'océan, je savoure le calme d'un beau matin d'automne.",
                "L'aube dorée illumine doucement l'horizon lointain tandis que la nature s'éveille paisiblement.",
                "Voyagez à travers les paysages sauvages et découvrez mille merveilles au crépuscule.",
                "Chaque parole partagée avec clarté et bienveillance tisse des liens précieux autour de nous.",
                "Les cinq grands cygnes blancs glissent silencieusement sur le miroir tranquille du lac.",
                "Dans la douce lumière du crépuscule, les oiseaux chantent une mélodie réconfortante.",
                "Prenez le temps d'écouter le murmure du ruisseau qui serpente entre les rochers moussus.",
                "Sous la canopée verdoyante, les rayons du soleil dessinent des motifs dorés sur le sol.",
            ];

            let fallback_choice = {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let idx = ((nanos ^ (nanos >> 16)) as usize) % FALLBACKS.len();
                format!("« {} »", FALLBACKS[idx])
            };

            let prompt = format!(
                "Tu es un linguiste expert en phonétique ({sys_lang}) et en synthèse vocale.\n\
                 Génère une unique phrase en {sys_lang}, naturelle, expressive, riche en sonorités variées (voyelles et consonnes), idéale pour servir d'échantillon d'apprentissage vocal.\n\
                 Longueur : entre 12 et 22 mots.\n\
                 Réponds STRICTEMENT avec un objet JSON au format : {{\"phrase\": \"la phrase ici\"}}"
            );

            let result: Result<String, String> = if config.provider == LlmProvider::Local {
                local_llm::LocalLlamaEngine::generate_local_text(&prompt, 80)
            } else {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match rt {
                    Ok(rt) => rt.block_on(async {
                        let client = reqwest::Client::builder()
                            .timeout(Duration::from_secs(8))
                            .build()
                            .map_err(|e| e.to_string())?;
                        let messages = vec![crate::types::ChatMessage {
                            role: "user".to_string(),
                            content: "Génère une nouvelle phrase d'entraînement vocal variée au format JSON.".to_string(),
                        }];

                        let resp = crate::agent_backend::send_llm_chat_completion(
                            &client,
                            &config,
                            &prompt,
                            &messages,
                            0.7,
                            80,
                            false,
                            false
                        ).await.map_err(|e| e.to_string())?;
                        crate::agent_backend::parse_llm_response_text(resp, config.provider).await
                    }),
                    Err(e) => Err(e.to_string()),
                }
            };

            let final_phrase = match result {
                Ok(text) if !text.trim().is_empty() => {
                    let extracted = if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                        val.get("phrase").and_then(|v| v.as_str()).unwrap_or(&text).to_string()
                    } else if let (Some(s), Some(e)) = (text.find('{'), text.rfind('}')) {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text[s..=e]) {
                            val.get("phrase").and_then(|v| v.as_str()).unwrap_or(&text).to_string()
                        } else {
                            text
                        }
                    } else {
                        text
                    };
                    let cleaned = extracted.trim().trim_matches(['"', '«', '»', '`', '\'', '*', ' ', '{', '}']).trim();
                    if !cleaned.is_empty() {
                        format!("« {cleaned} »")
                    } else {
                        fallback_choice
                    }
                }
                _ => fallback_choice,
            };
            let _ = tx.send(final_phrase);
        });
    }

    pub fn sync_modal_inputs_for_provider(&mut self, provider: LlmProvider) {
        self.selected_provider_modal = provider;
        let key_name = provider.env_key_name();
        self.api_key_input = crate::fs_util::get_secret(key_name).unwrap_or_default();

        let model_var = provider.env_model_name();
        self.model_input = std::env::var(model_var)
            .ok()
            .or_else(|| read_env_var_from_file(".env", model_var))
            .or_else(|| std::env::var("LLM_MODEL").ok())
            .or_else(|| read_env_var_from_file(".env", "LLM_MODEL"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| provider.default_model().to_string());

        let endpoint_var = provider.env_endpoint_name();
        self.endpoint_input = std::env::var(endpoint_var)
            .ok()
            .or_else(|| read_env_var_from_file(".env", endpoint_var))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| provider.default_endpoint().to_string());

        if provider == LlmProvider::Local {
            self.model_input = local_llm::get_active_preset().name.to_string();
        }

        self.api_key_error = None;
    }

    pub fn refresh_devices(&mut self) {
        self.detected_microphones = crate::devices::list_microphones();
        self.selected_microphone = crate::devices::get_active_microphone();
        self.detected_pointing_devices = crate::devices::list_pointing_devices();
    }

    pub fn set_theme(&mut self, theme: AppTheme) {
        self.theme = theme;
        let _ = write_env_var_to_file(".env", "THEME", theme.key());
        std::env::set_var("THEME", theme.key());
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        let key = match tab {
            SettingsTab::LlmProvider => "llm",
            SettingsTab::Accessibility => "accessibility",
            SettingsTab::Voice => "voice",
            SettingsTab::Theme => "theme",
            SettingsTab::Language => "language",
            SettingsTab::Macros => "macros",
            SettingsTab::Devices => "devices",
            SettingsTab::Keybindings => "keybindings",
            SettingsTab::Profiles => "profiles",
            SettingsTab::HomeAutomation => "home_automation",
            SettingsTab::Credits => "credits",
        };
        let _ = write_env_var_to_file(".env", "SETTINGS_TAB", key);
        std::env::set_var("SETTINGS_TAB", key);
    }

    pub fn reset_disability_parameters_to_default(&mut self, ctx: &egui::Context) {
        self.set_theme(AppTheme::EmeraldGreen);
        self.set_zoom_factor(1.0);
        ctx.set_zoom_factor(1.0);
        self.auto_read_agent_messages = true;
        self.auto_read_suggestions = true;
        self.earcons_enabled = true;
        crate::app_switch::set_auditory_scanning_enabled(false);
        crate::overlay::set_earcons_enabled(true);
        crate::audio_player::set_auditory_beacon_map_enabled(true);
        self.dwell_state.dwell_duration = Duration::ZERO;
        self.dwell_state.activation_delay = Duration::from_millis(200);
        SWITCH_DEBOUNCE_MS.store(180, Ordering::Relaxed);
        SWITCH_LONG_PRESS_MS.store(1100, Ordering::Relaxed);
        self.switch_auto_scroll = false;
        set_steady_click_enabled(false);
        set_prevent_accidental_drag(false);
        set_bounce_keys_enabled(false);
        set_tremor_filter_enabled(false);
        set_spasm_shock_guard(false);
        crate::automation::set_has_visual_disability(false);
        crate::virtual_keyboard::set_aac_scanning_enabled(false);
        let _ = write_env_var_to_file(".env", "TREMOR_FILTER_ENABLED", "false");
        std::env::set_var("TREMOR_FILTER_ENABLED", "false");
        let _ = write_env_var_to_file(".env", "STEADY_CLICK_ENABLED", "false");
        std::env::set_var("STEADY_CLICK_ENABLED", "false");
        let _ = write_env_var_to_file(".env", "PREVENT_ACCIDENTAL_DRAG", "false");
        std::env::set_var("PREVENT_ACCIDENTAL_DRAG", "false");
        let _ = write_env_var_to_file(".env", "BOUNCE_KEYS_ENABLED", "false");
        std::env::set_var("BOUNCE_KEYS_ENABLED", "false");
        let _ = write_env_var_to_file(".env", "SPASM_SHOCK_GUARD", "false");
        std::env::set_var("SPASM_SHOCK_GUARD", "false");
    }

    pub fn select_exclusive_disability_preset(&mut self, preset: DisabilityPreset, ctx: &egui::Context) {
        self.active_disability_presets.clear();
        self.active_disability_presets.insert(preset);
        self.apply_active_disability_presets(ctx);
    }

    pub fn toggle_disability_preset(&mut self, preset: DisabilityPreset, ctx: &egui::Context) {
        if self.active_disability_presets.contains(&preset) {
            self.active_disability_presets.remove(&preset);
        } else {
            self.active_disability_presets.insert(preset);
        }
        self.apply_active_disability_presets(ctx);
    }

    pub fn apply_active_disability_presets(&mut self, ctx: &egui::Context) {
        let keys_str = self
            .active_disability_presets
            .iter()
            .map(|p| p.key())
            .collect::<Vec<_>>()
            .join(",");

        // Si aucun profil ou un seul profil est actif (bascule d'un preset à l'autre),
        // on réinitialise l'ensemble des réglages par défaut avant d'appliquer le profil.
        if self.active_disability_presets.len() <= 1 {
            self.reset_disability_parameters_to_default(ctx);
        }

        let has_visual = self.active_disability_presets.contains(&DisabilityPreset::Visual);
        let has_switch = self.active_disability_presets.contains(&DisabilityPreset::MotorSwitch);
        let has_tremor = self.active_disability_presets.contains(&DisabilityPreset::Tremor);
        let has_cognitive = self.active_disability_presets.contains(&DisabilityPreset::Cognitive);
        let has_mute = self.active_disability_presets.contains(&DisabilityPreset::Mute);
        let has_deaf = self.active_disability_presets.contains(&DisabilityPreset::Deaf);
        crate::automation::set_has_visual_disability(has_visual);

        // 1. Thème d'affichage cumulatif
        if has_visual {
            self.set_theme(AppTheme::HighContrastYellow);
        } else if has_cognitive {
            self.set_theme(AppTheme::SoftAmber);
        }

        // 2. Facteur de zoom cumulatif (prend la valeur la plus adaptée aux besoins cochés)
        let mut min_zoom = 1.0f32;
        if has_visual {
            min_zoom = min_zoom.max(1.40);
        }
        if has_tremor {
            min_zoom = min_zoom.max(1.20);
        }
        if has_switch {
            min_zoom = min_zoom.max(1.15);
        }
        if has_cognitive {
            min_zoom = min_zoom.max(1.10);
        }
        self.set_zoom_factor(min_zoom);
        ctx.set_zoom_factor(min_zoom);

        // 3. Synthèse vocale & retours sonores
        if has_visual {
            self.auto_read_agent_messages = true;
            self.auto_read_suggestions = true;
            crate::app_switch::set_auditory_scanning_enabled(true);
            self.earcons_enabled = true;
            crate::overlay::set_earcons_enabled(true);
            crate::audio_player::set_auditory_beacon_map_enabled(true);

            // Fermer les sous-titres en direct s'ils étaient ouverts
            if self.is_subtitles_open() {
                self.stop_live_subtitles();
            }

            // Activer immédiatement le micro à la sélection du profil visuel
            self.mic_manually_disabled = false;
            self.continuous_mode = true;
            if !self.is_recording && self.status != AgentStatus::EmergencyStopped && !self.voice_is_recording_sample {
                self.start_recording(Some(ctx), true);
            }
        } else if has_mute {
            self.auto_read_agent_messages = false;
            self.auto_read_suggestions = false;
        } else if has_deaf {
            self.auto_read_agent_messages = false;
            self.auto_read_suggestions = false;
            self.earcons_enabled = false;
            self.mic_manually_disabled = true;
            self.continuous_mode = false;
            if self.is_recording {
                self.stop_recording();
            }
            crate::overlay::set_earcons_enabled(false);
            crate::audio_player::set_auditory_beacon_map_enabled(false);
            self.stop_speaking();
            if self.is_instrument_open() {
                self.floating_cards.retain(|c| c.id != "instrument_toy");
                crate::floating_window::update_open_floating_cards(&self.floating_cards);
            }
        } else if has_switch {
            crate::app_switch::set_auditory_scanning_enabled(true);
        } else if has_cognitive || has_tremor {
            self.auto_read_agent_messages = true;
            self.auto_read_suggestions = false;
        } else if !has_switch {
            self.auto_read_agent_messages = true;
            self.auto_read_suggestions = true;
        }

        // 4. Contacteur, Dwell time et anti-rebond (debounce)
        if has_tremor && has_switch {
            self.dwell_state.dwell_duration = Duration::from_millis(1800);
            self.dwell_state.activation_delay = Duration::from_millis(600);
            SWITCH_DEBOUNCE_MS.store(450, Ordering::Relaxed);
            SWITCH_LONG_PRESS_MS.store(1600, Ordering::Relaxed);
            self.switch_auto_scroll = true;
            set_steady_click_enabled(true);
            set_prevent_accidental_drag(true);
            set_bounce_keys_enabled(true);
            set_tremor_filter_enabled(true);
            set_spasm_shock_guard(true);
        } else if has_tremor {
            self.dwell_state.dwell_duration = Duration::ZERO;
            self.dwell_state.activation_delay = Duration::from_millis(200);
            SWITCH_DEBOUNCE_MS.store(450, Ordering::Relaxed);
            SWITCH_LONG_PRESS_MS.store(1600, Ordering::Relaxed);
            self.switch_auto_scroll = false;
            set_steady_click_enabled(true);
            set_prevent_accidental_drag(true);
            set_bounce_keys_enabled(true);
            set_tremor_filter_enabled(true);
            set_spasm_shock_guard(true);
        } else if has_switch {
            self.dwell_state.dwell_duration = Duration::from_millis(1400);
            self.dwell_state.activation_delay = Duration::from_millis(450);
            SWITCH_DEBOUNCE_MS.store(220, Ordering::Relaxed);
            SWITCH_LONG_PRESS_MS.store(1200, Ordering::Relaxed);
            self.switch_auto_scroll = true;
            set_steady_click_enabled(false);
            set_prevent_accidental_drag(false);
            set_bounce_keys_enabled(false);
            set_tremor_filter_enabled(false);
            set_spasm_shock_guard(false);
        } else {
            set_steady_click_enabled(false);
            set_prevent_accidental_drag(false);
            set_bounce_keys_enabled(false);
            set_tremor_filter_enabled(false);
            set_spasm_shock_guard(false);
        }

        crate::virtual_keyboard::set_aac_scanning_enabled(self.is_single_switch_mode());

        if has_mute || has_deaf {
            if self.dictation_mode {
                self.exit_dictation_mode();
            }
            self.auto_read_agent_messages = false;
            self.auto_read_suggestions = false;
            self.mic_manually_disabled = true;
            self.stop_speaking();
            if self.is_recording {
                self.stop_recording();
            }
            self.continuous_mode = false;
            if has_mute && !self.is_aac_open() {
                self.open_aac_card();
            }
            if has_deaf && !self.is_subtitles_open() {
                self.start_live_subtitles(None);
            }
        }

        // Sauvegarde groupée en arrière-plan pour éviter de bloquer l'UI par de multiples accès disque
        let dwell_ms = self.dwell_state.dwell_duration.as_millis().to_string();
        let act_delay_ms = self.dwell_state.activation_delay.as_millis().to_string();
        let debounce_ms = SWITCH_DEBOUNCE_MS.load(Ordering::Relaxed).to_string();
        let long_press_ms = SWITCH_LONG_PRESS_MS.load(Ordering::Relaxed).to_string();
        let auto_msgs = if self.auto_read_agent_messages { "true" } else { "false" };
        let auto_sugs = if self.auto_read_suggestions { "true" } else { "false" };

        let tremor_str = if has_tremor { "true" } else { "false" };
        let _ = write_env_var_to_file(".env", "TREMOR_FILTER_ENABLED", tremor_str);
        std::env::set_var("TREMOR_FILTER_ENABLED", tremor_str);
        let _ = write_env_var_to_file(".env", "STEADY_CLICK_ENABLED", tremor_str);
        std::env::set_var("STEADY_CLICK_ENABLED", tremor_str);
        let _ = write_env_var_to_file(".env", "PREVENT_ACCIDENTAL_DRAG", tremor_str);
        std::env::set_var("PREVENT_ACCIDENTAL_DRAG", tremor_str);
        let _ = write_env_var_to_file(".env", "BOUNCE_KEYS_ENABLED", tremor_str);
        std::env::set_var("BOUNCE_KEYS_ENABLED", tremor_str);
        let _ = write_env_var_to_file(".env", "SPASM_SHOCK_GUARD", tremor_str);
        std::env::set_var("SPASM_SHOCK_GUARD", tremor_str);
        let _ = write_env_var_to_file(".env", "DISABILITY_PRESETS", &keys_str);
        let _ = write_env_var_to_file(".env", "DWELL_TIME_MS", &dwell_ms);
        let _ = write_env_var_to_file(".env", "DWELL_ACTIVATION_DELAY_MS", &act_delay_ms);
        let _ = write_env_var_to_file(".env", "SWITCH_DEBOUNCE_MS", &debounce_ms);
        let _ = write_env_var_to_file(".env", "SWITCH_LONG_PRESS_MS", &long_press_ms);
        let _ = write_env_var_to_file(".env", "AUTO_READ_MESSAGES", auto_msgs);
        std::env::set_var("AUTO_READ_MESSAGES", auto_msgs);
        let _ = write_env_var_to_file(".env", "AUTO_READ_SUGGESTIONS", auto_sugs);
        std::env::set_var("AUTO_READ_SUGGESTIONS", auto_sugs);
    }

    pub fn current_agent_model_display_name(&self) -> String {
        if self.llm_config.provider == LlmProvider::Local {
            local_llm::get_active_preset().name.to_string()
        } else if !self.llm_config.model.is_empty() {
            format!("{} ({})", self.llm_config.provider.display_name(), self.llm_config.model)
        } else {
            self.llm_config.provider.display_name().to_string()
        }
    }

    pub fn set_zoom_factor(&mut self, factor: f32) {
        let clamped = factor.clamp(0.7, 2.5);
        if (self.zoom_factor - clamped).abs() > 0.001 {
            self.zoom_factor = clamped;
            let val_str = format!("{:.2}", clamped);
            let _ = write_env_var_to_file(".env", "FONT_SIZE", &val_str);
            std::env::set_var("FONT_SIZE", &val_str);
        }
    }

    pub fn set_app_language(&mut self, lang: &str) {
        self.app_language = lang.to_string();
        std::env::set_var("APP_LANG", lang);
        let _ = write_env_var_to_file(".env", "APP_LANG", lang);
        let active_locale = if lang != "auto" {
            lang.to_string()
        } else {
            let (locale, _) = get_system_locale_language();
            locale.split(['-', '_']).next().unwrap_or("fr").to_lowercase()
        };
        rust_i18n::set_locale(&active_locale);
    }

    pub fn render_settings_modal(
        &mut self,
        ctx: &egui::Context,
        theme: &ThemeColors,
        win_w: f32,
        active_win_h: f32,
    ) {
        let modal_w = (win_w - 12.0).clamp(240.0, win_w.max(240.0));
        let modal_h = (active_win_h - 12.0).clamp(140.0, active_win_h.max(140.0));
        egui::Window::new("settings_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(modal_w, modal_h))
            .max_size(egui::vec2(win_w, active_win_h))
            .constrain(true)
            .frame(
                egui::Frame::new()
                    .fill(theme.modal_bg)
                    .stroke(egui::Stroke::new(1.2, theme.border))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if crate::eyetracking::is_eye_tracking_enabled() || crate::eyetracking::is_calibration_active() {
                        crate::eyetracking::set_eye_tracking_enabled(false);
                        self.eye_tracker.cancel_calibration();
                        play_earcon(Earcon::Navigation);
                    } else {
                        self.show_api_key_modal = false;
                        self.api_key_error = None;
                    }
                }
                ui.style_mut().visuals.window_fill = theme.control_bg;
                ui.style_mut().visuals.window_stroke = egui::Stroke::new(1.0, theme.border);
                ui.style_mut().visuals.widgets.inactive.bg_fill = theme.control_bg;
                ui.style_mut().visuals.widgets.inactive.weak_bg_fill = theme.control_bg;

                // Détection à chaud en arrière-plan d'une clé USB ou carte NFC insérée
                if let Some(new_vault) = crate::fs_util::check_for_newly_inserted_vaults() {
                    play_earcon(Earcon::Navigation);
                    self.detected_usb_vaults = crate::fs_util::scan_removable_drives_for_vaults();
                }

                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let close_btn = ui.add(
                            egui::Button::new(
                                egui::RichText::new("✕")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(255, 130, 130)),
                            )
                            .min_size(egui::vec2(18.0, 16.0))
                            .corner_radius(egui::CornerRadius::same(4)),
                        ).on_hover_text(t!("ui.btn_close"));
                        close_btn.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), t!("ui.btn_close").to_string())
                        });
                        let close_btn_id = ui.make_persistent_id("dwell_settings_modal_close_btn");
                        if make_widget_accessible_and_activated(ui, &close_btn, theme.accent)
                            || apply_dwell_to_response(ui, &mut self.dwell_state, close_btn_id, &close_btn)
                        {
                            self.show_api_key_modal = false;
                            self.api_key_error = None;
                        }

                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);

                                let is_llm_active = self.settings_tab == SettingsTab::LlmProvider;
                                let tab_llm = ui.selectable_label(
                                    is_llm_active,
                                    egui::RichText::new(t!("ui.settings_tab_llm"))
                                        .size(12.0)
                                        .color(if is_llm_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_llm_id = ui.make_persistent_id("dwell_tab_llm_provider");
                                let llm_activated = if !is_llm_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_llm_id, &tab_llm)
                                } else {
                                    tab_llm.clicked()
                                };
                                let is_llm_key = make_widget_accessible_and_activated(ui, &tab_llm, theme.accent);
                                if llm_activated || is_llm_key {
                                    self.set_settings_tab(SettingsTab::LlmProvider);
                                }

                                let is_a11y_active = self.settings_tab == SettingsTab::Accessibility;
                                let tab_a11y = ui.selectable_label(
                                    is_a11y_active,
                                    egui::RichText::new(t!("ui.settings_tab_accessibility"))
                                        .size(12.0)
                                        .color(if is_a11y_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_a11y_id = ui.make_persistent_id("dwell_tab_accessibility");
                                let is_a11y_key = make_widget_accessible_and_activated(ui, &tab_a11y, theme.accent);
                                if !is_a11y_active {
                                    if apply_dwell_to_response(ui, &mut self.dwell_state, tab_a11y_id, &tab_a11y) || is_a11y_key {
                                        self.set_settings_tab(SettingsTab::Accessibility);
                                    }
                                } else if tab_a11y.clicked() || is_a11y_key {
                                    self.set_settings_tab(SettingsTab::Accessibility);
                                }

                                let is_voice_active = self.settings_tab == SettingsTab::Voice;
                                let tab_voice = ui.selectable_label(
                                    is_voice_active,
                                    egui::RichText::new(t!("ui.settings_tab_voice"))
                                        .size(12.0)
                                        .color(if is_voice_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_voice_id = ui.make_persistent_id("dwell_tab_voice");
                                let voice_activated = if !is_voice_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_voice_id, &tab_voice)
                                } else {
                                    tab_voice.clicked()
                                };
                                let is_voice_key = make_widget_accessible_and_activated(ui, &tab_voice, theme.accent);
                                if voice_activated || is_voice_key {
                                    self.set_settings_tab(SettingsTab::Voice);
                                    self.voice_status_feedback = None;
                                }

                                let is_theme_active = self.settings_tab == SettingsTab::Theme;
                                let tab_theme = ui.selectable_label(
                                    is_theme_active,
                                    egui::RichText::new(t!("ui.settings_tab_theme"))
                                        .size(12.0)
                                        .color(if is_theme_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_theme_id = ui.make_persistent_id("dwell_tab_theme");
                                let theme_activated = if !is_theme_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_theme_id, &tab_theme)
                                } else {
                                    tab_theme.clicked()
                                };
                                let is_theme_key = make_widget_accessible_and_activated(ui, &tab_theme, theme.accent);
                                if theme_activated || is_theme_key {
                                    self.set_settings_tab(SettingsTab::Theme);
                                }

                                let is_lang_active = self.settings_tab == SettingsTab::Language;
                                let tab_lang = ui.selectable_label(
                                    is_lang_active,
                                    egui::RichText::new(t!("ui.settings_tab_language"))
                                        .size(12.0)
                                        .color(if is_lang_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_lang_id = ui.make_persistent_id("dwell_tab_language");
                                let lang_activated = if !is_lang_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_lang_id, &tab_lang)
                                } else {
                                    tab_lang.clicked()
                                };
                                let is_lang_key = make_widget_accessible_and_activated(ui, &tab_lang, theme.accent);
                                if lang_activated || is_lang_key {
                                    self.set_settings_tab(SettingsTab::Language);
                                }

                                let is_macro_active = self.settings_tab == SettingsTab::Macros;
                                let tab_macro = ui.selectable_label(
                                    is_macro_active,
                                    egui::RichText::new(t!("ui.settings_tab_macros"))
                                        .size(12.0)
                                        .color(if is_macro_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_macro_id = ui.make_persistent_id("dwell_tab_macros");
                                let macro_activated = if !is_macro_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_macro_id, &tab_macro)
                                } else {
                                    tab_macro.clicked()
                                };
                                let is_macro_key = make_widget_accessible_and_activated(ui, &tab_macro, theme.accent);
                                if macro_activated || is_macro_key {
                                    self.set_settings_tab(SettingsTab::Macros);
                                }

                                let is_devices_active = self.settings_tab == SettingsTab::Devices;
                                let tab_devices = ui.selectable_label(
                                    is_devices_active,
                                    egui::RichText::new(t!("ui.settings_tab_devices"))
                                        .size(12.0)
                                        .color(if is_devices_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_devices_id = ui.make_persistent_id("dwell_tab_devices");
                                let devices_activated = if !is_devices_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_devices_id, &tab_devices)
                                } else {
                                    tab_devices.clicked()
                                };
                                let is_devices_key = make_widget_accessible_and_activated(ui, &tab_devices, theme.accent);
                                if devices_activated || is_devices_key {
                                    self.set_settings_tab(SettingsTab::Devices);
                                    self.refresh_devices();
                                }

                                let is_keybinds_active = self.settings_tab == SettingsTab::Keybindings;
                                let tab_keybinds = ui.selectable_label(
                                    is_keybinds_active,
                                    egui::RichText::new(t!("ui.settings_tab_keybindings"))
                                        .size(12.0)
                                        .color(if is_keybinds_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_keybinds_id = ui.make_persistent_id("dwell_tab_keybindings");
                                let keybinds_activated = if !is_keybinds_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_keybinds_id, &tab_keybinds)
                                } else {
                                    tab_keybinds.clicked()
                                };
                                let is_keybinds_key = make_widget_accessible_and_activated(ui, &tab_keybinds, theme.accent);
                                if keybinds_activated || is_keybinds_key {
                                    self.set_settings_tab(SettingsTab::Keybindings);
                                }

                                let is_vault_active = self.settings_tab == SettingsTab::Profiles;
                                let tab_vault = ui.selectable_label(
                                    is_vault_active,
                                    egui::RichText::new(t!("ui.settings_tab_profiles"))
                                        .size(12.0)
                                        .color(if is_vault_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                if tab_vault.clicked() {
                                    self.set_settings_tab(SettingsTab::Profiles);
                                    self.detected_usb_vaults = crate::fs_util::scan_removable_drives_for_vaults();
                                }

                                let is_home_active = self.settings_tab == SettingsTab::HomeAutomation;
                                let home_tab_title = if crate::fs_util::is_kiosk_locked() {
                                    format!("🔒 {}", t!("ui.settings_tab_home"))
                                } else {
                                    t!("ui.settings_tab_home").to_string()
                                };
                                let tab_home = ui.selectable_label(
                                    is_home_active,
                                    egui::RichText::new(home_tab_title)
                                        .size(12.0)
                                        .color(if is_home_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_home_id = ui.make_persistent_id("dwell_tab_home_automation");
                                let home_activated = if !is_home_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_home_id, &tab_home)
                                } else {
                                    tab_home.clicked()
                                };
                                let is_home_key = make_widget_accessible_and_activated(ui, &tab_home, theme.accent);
                                if home_activated || is_home_key {
                                    self.set_settings_tab(SettingsTab::HomeAutomation);
                                    self.hass_url_input = crate::home_automation::get_home_assistant_url();
                                    self.hass_token_input = crate::home_automation::get_home_assistant_token();
                                    self.knx_gateway_input = crate::home_automation::get_knx_gateway_ip();
                                    self.knx_aliases = crate::home_automation::get_knx_aliases();
                                    self.knx_alias_error = None;
                                    self.hass_status_feedback = None;

                                    // Interrogation asynchrone des états réels du bus KNX / Home Assistant
                                    let ctx_clone = ctx.clone();
                                    let aliases_to_sync = self.knx_aliases.clone();
                                    std::thread::spawn(move || {
                                        for (name, addr) in &aliases_to_sync {
                                            let _ = crate::home_automation::fetch_knx_state_from_ha_or_cache(name, addr);
                                            ctx_clone.request_repaint();
                                        }
                                    });
                                }

                                let is_credits_active = self.settings_tab == SettingsTab::Credits;
                                let tab_credits = ui.selectable_label(
                                    is_credits_active,
                                    egui::RichText::new(t!("ui.settings_tab_credits"))
                                        .size(12.0)
                                        .color(if is_credits_active { theme.accent } else { theme.text_secondary })
                                        .strong(),
                                );
                                let tab_credits_id = ui.make_persistent_id("dwell_tab_credits");
                                let credits_activated = if !is_credits_active {
                                    apply_dwell_to_response(ui, &mut self.dwell_state, tab_credits_id, &tab_credits)
                                } else {
                                    tab_credits.clicked()
                                };
                                if credits_activated || make_widget_accessible_and_activated(ui, &tab_credits, theme.accent) {
                                    self.set_settings_tab(SettingsTab::Credits);
                                }
                            });
                        });
                    });
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                let max_scroll_h = (modal_h - 52.0).max(80.0);
                egui::ScrollArea::both()
                    .id_salt("settings_modal_scroll")
                    .auto_shrink([false, false])
                    .max_width(modal_w - 16.0)
                    .max_height(max_scroll_h)
                    .show(ui, |ui| {
                        match self.settings_tab {
                            SettingsTab::LlmProvider | SettingsTab::HomeAutomation if crate::fs_util::is_kiosk_locked() => {
                                let is_home = self.settings_tab == SettingsTab::HomeAutomation;
                                let lock_title = if is_home {
                                    let tr = t!("kiosk.home_locked_title").to_string();
                                    if tr == "kiosk.home_locked_title" || tr.is_empty() {
                                        "Accès domotique restreint".to_string()
                                    } else {
                                        tr
                                    }
                                } else {
                                    t!("kiosk.llm_locked_title").to_string()
                                };
                                let lock_desc = if is_home {
                                    let tr = t!("kiosk.home_locked_desc").to_string();
                                    if tr == "kiosk.home_locked_desc" || tr.is_empty() {
                                        "Le contrôle et la configuration de la domotique hospitalière sont verrouillés en mode résident. Veuillez saisir le code PIN soignant pour y accéder.".to_string()
                                    } else {
                                        tr
                                    }
                                } else {
                                    t!("kiosk.llm_locked_desc").to_string()
                                };

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.2, Color32::from_rgb(255, 180, 80)))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(14, 12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(lock_title).size(12.5).color(Color32::from_rgb(255, 180, 80)).strong());
                                        });
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new(lock_desc).size(11.0).color(theme.text_secondary));
                                        ui.add_space(8.0);

                                        let mut candidate_pin = ui.data_mut(|d| d.get_temp::<String>(egui::Id::NULL.with("kiosk_temp_pin"))).unwrap_or_default();
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("kiosk.caregiver_pin_label")).size(11.0).color(Color32::WHITE).strong());
                                            let pin_resp = render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("kiosk_unlock_pin_field"),
                                                &mut candidate_pin,
                                                "••••",
                                                false,
                                                Some(120.0),
                                                None,
                                                true,
                                                theme,
                                            );
                                            ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin"), candidate_pin.clone()));

                                            let unlock_btn = ui.button(egui::RichText::new(t!("kiosk.unlock_btn")).strong().color(theme.accent));
                                            let unlock_id = ui.make_persistent_id("dwell_unlock_kiosk_btn");
                                            if unlock_btn.clicked()
                                                || make_widget_accessible_and_activated(ui, &unlock_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, unlock_id, &unlock_btn)
                                            {
                                                if crate::fs_util::unlock_kiosk(&candidate_pin) {
                                                    play_earcon(Earcon::Success);
                                                    ui.data_mut(|d| d.remove::<String>(egui::Id::NULL.with("kiosk_temp_pin")));
                                                } else {
                                                    play_earcon(Earcon::Error);
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);

                                        // Pavé numérique virtuel pour commande oculaire et contacteur
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            for digit in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
                                                let b = ui.small_button(egui::RichText::new(digit).size(12.0).strong());
                                                if b.clicked() {
                                                    candidate_pin.push_str(digit);
                                                    ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin"), candidate_pin.clone()));
                                                }
                                            }
                                            let clr = ui.small_button(t!("kiosk.clear_btn"));
                                            if clr.clicked() {
                                                candidate_pin.clear();
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin"), candidate_pin.clone()));
                                            }
                                        });
                                    });
                            }

                            SettingsTab::LlmProvider => {
                                let env_var_target = self.selected_provider_modal.env_key_name();
                                let env_model_target = self.selected_provider_modal.env_model_name();
                                let env_endpoint_target = self.selected_provider_modal.env_endpoint_name();
                                let default_model_name = self.selected_provider_modal.default_model();
                                let default_endpoint_url = self.selected_provider_modal.default_endpoint();

                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                    for &provider in LlmProvider::ALL {
                                        let is_current = self.llm_config.provider == provider;
                                        let is_enabled = provider.is_enabled();
                                        let is_selected_in_modal = self.selected_provider_modal == provider;

                                        let badge = if is_current { "★ " } else if is_enabled { "● " } else { "○ " };
                                        let label = format!("{}{}", badge, provider.display_name());
                                        let label_rich = if is_current {
                                            egui::RichText::new(label).strong().color(theme.accent)
                                        } else if !is_enabled {
                                            egui::RichText::new(label).color(egui::Color32::from_gray(140))
                                        } else {
                                            egui::RichText::new(label)
                                        };

                                        let p_resp = ui.selectable_label(is_selected_in_modal, label_rich);
                                        let p_id = ui.make_persistent_id(format!("dwell_provider_{:?}", provider));
                                        if make_widget_accessible_and_activated(ui, &p_resp, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, p_id, &p_resp)
                                        {
                                            self.sync_modal_inputs_for_provider(provider);
                                        }
                                    }
                                });

                                ui.add_space(4.0);

                                ui.horizontal(|ui| {
                                    let mut is_enabled = self.selected_provider_modal.is_enabled();
                                    let chk_resp = ui.checkbox(&mut is_enabled, t!("ui.provider_enabled_checkbox"));
                                    let chk_id = ui.make_persistent_id(format!("dwell_provider_enabled_{:?}", self.selected_provider_modal));
                                    if make_toggle_accessible(ui, &chk_resp, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, chk_id, &chk_resp)
                                    {
                                        if !chk_resp.changed() {
                                            is_enabled = !is_enabled;
                                        }
                                        let _ = self.selected_provider_modal.set_enabled(is_enabled);
                                        self.llm_config = resolve_llm_config();
                                    }

                                    if self.selected_provider_modal != self.llm_config.provider {
                                        let prim_btn = ui.button(t!("ui.btn_set_primary_provider"));
                                        let prim_btn_id = ui.make_persistent_id(format!("dwell_set_primary_provider_{:?}", self.selected_provider_modal));
                                        if make_widget_accessible_and_activated(ui, &prim_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, prim_btn_id, &prim_btn)
                                        {
                                            let _ = self.selected_provider_modal.set_enabled(true);
                                            let _ = write_env_var_to_file(".env", "LLM_PROVIDER", self.selected_provider_modal.display_name());
                                            std::env::set_var("LLM_PROVIDER", self.selected_provider_modal.display_name());
                                            self.llm_config = resolve_llm_config();

                                            if self.selected_provider_modal == LlmProvider::Local {
                                                std::thread::spawn(|| {
                                                    local_llm::init_local_llm();
                                                });
                                            }
                                            play_earcon(Earcon::Success);
                                        }
                                    } else {
                                        ui.label(egui::RichText::new(t!("ui.primary_provider_badge")).size(11.0).color(theme.accent));
                                    }
                                });
                                ui.add_space(4.0);

                                // Option de contrôle des tokens distants en arrière-plan
                                let mut allow_remote_proactive = crate::scheduler::PROACTIVE_ALLOW_REMOTE.load(Ordering::Relaxed);
                                let label_color = if allow_remote_proactive { theme.accent } else { theme.text_secondary };
                                let chk_remote = ui.checkbox(
                                    &mut allow_remote_proactive,
                                    egui::RichText::new(t!("ui.allow_remote_proactive"))
                                        .size(11.0)
                                        .color(label_color),
                                ).on_hover_text(t!("ui.allow_remote_proactive_tooltip"));
                                let chk_remote_id = ui.make_persistent_id("dwell_proactive_allow_remote");
                                if chk_remote.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, chk_remote_id, &chk_remote) {
                                    if !chk_remote.changed() {
                                        allow_remote_proactive = !allow_remote_proactive;
                                    }
                                    crate::scheduler::PROACTIVE_ALLOW_REMOTE.store(allow_remote_proactive, Ordering::SeqCst);
                                    let val_str = if allow_remote_proactive { "true" } else { "false" };
                                    let _ = write_env_var_to_file(".env", "PROACTIVE_ALLOW_REMOTE", val_str);
                                    std::env::set_var("PROACTIVE_ALLOW_REMOTE", val_str);
                                    play_earcon(Earcon::Success);
                                }
                                ui.add_space(4.0);

                                if self.selected_provider_modal == LlmProvider::Local {
                                    let active_preset = local_llm::get_active_preset();
                                    egui::Frame::new()
                                        .fill(theme.control_bg)
                                        .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("ui.local_models_header")).size(11.0).color(theme.accent).strong());
                                            });
                                            ui.add_space(4.0);

                                            let mut model_to_delete = None;
                                            for preset in local_llm::TEXT_PRESETS {
                                                let is_active = active_preset.id == preset.id;
                                                let is_installed = local_llm::is_preset_downloaded(preset);

                                                ui.horizontal(|ui| {
                                                    let radio_label = format!("{} ({})", preset.name, preset.size_desc);
                                                    let radio_resp = ui.radio(is_active, radio_label);
                                                    let radio_id = ui.make_persistent_id(format!("dwell_local_model_preset_{}", preset.id));
                                                    if (make_widget_accessible_and_activated(ui, &radio_resp, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, radio_id, &radio_resp))
                                                        && !is_active
                                                    {
                                                        self.llm_config.model = preset.name.to_string();
                                                        self.model_input = preset.name.to_string();
                                                        play_earcon(Earcon::Success);

                                                        let preset_id = preset.id;
                                                        let filename = preset.filename;
                                                        std::thread::spawn(move || {
                                                            local_llm::set_active_preset(preset_id);
                                                            let _ = write_env_var_to_file(".env", "LLM_MODEL", filename);
                                                            std::env::set_var("LLM_MODEL", filename);
                                                            let _ = write_env_var_to_file(".env", "LOCAL_LLAMA_MODEL", filename);
                                                            std::env::set_var("LOCAL_LLAMA_MODEL", filename);
                                                            local_llm::init_local_llm();
                                                        });
                                                    }

                                                    let family_badge = match preset.family {
                                                        local_llm::ModelFamily::ChatML => "ChatML",
                                                        local_llm::ModelFamily::Llama3 => "Llama 3",
                                                    };
                                                    ui.label(egui::RichText::new(family_badge).size(9.5).color(theme.text_secondary));

                                                    if is_installed {
                                                        ui.label(egui::RichText::new(t!("ui.local_model_ready")).size(10.5).color(egui::Color32::from_rgb(100, 225, 130)).strong());
                                                        let del_btn = ui.small_button("🗑").on_hover_text(t!("ui.local_model_delete_tooltip"));
                                                        let del_id = ui.make_persistent_id(format!("dwell_del_local_model_{}", preset.id));
                                                        if make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                            || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                        {
                                                            model_to_delete = Some(preset);
                                                        }
                                                    } else {
                                                        ui.label(egui::RichText::new(t!("ui.local_model_not_downloaded")).size(10.5).color(egui::Color32::from_rgb(255, 180, 80)));
                                                    }
                                                });
                                            }

                                            if let Some(p) = model_to_delete {
                                                let event_tx = self.event_sender.clone();
                                                self.api_key_error = None;
                                                std::thread::spawn(move || {
                                                    match local_llm::delete_preset_model(p) {
                                                        Ok(()) => {
                                                            play_earcon(Earcon::Success);
                                                            let _ = event_tx.send(AgentEvent::SilentNarration(t!("ui.local_model_delete_success", name = p.name).to_string()));
                                                        }
                                                        Err(e) => {
                                                            play_earcon(Earcon::Error);
                                                            let _ = event_tx.send(AgentEvent::SilentNarration(t!("ui.local_model_delete_error", name = p.name, err = e).to_string()));
                                                        }
                                                    }
                                                });
                                            }

                                            ui.add_space(6.0);
                                            let active_installed = local_llm::is_preset_downloaded(active_preset);
                                            if let Some(dl) = self.active_downloads.iter().find(|d| d.label.contains("LLM") || d.label.contains(active_preset.name)) {
                                                ui.add(egui::ProgressBar::new(dl.percent / 100.0).text(format!("{} - {:.1} % ({:.1} / {:.1} Mo - {:.1} Mo/s)", dl.label, dl.percent, dl.downloaded_mb, dl.total_mb, dl.speed_mb_s)).animate(true));
                                            } else if !active_installed {
                                                let event_tx_clone = self.event_sender.clone();
                                                let p = *active_preset;
                                                let btn_text = t!("ui.local_model_download_btn", name = p.name, size = p.size_desc).to_string();
                                                let dl_btn = ui.button(egui::RichText::new(format!("📥 {btn_text}")).strong().color(theme.accent));
                                                let dl_id = ui.make_persistent_id(format!("dwell_download_local_model_{}", p.id));
                                                if make_widget_accessible_and_activated(ui, &dl_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, dl_id, &dl_btn)
                                                {
                                                    std::thread::spawn(move || {
                                                        if local_llm::ensure_llama_model_downloaded_for_preset(&p, &event_tx_clone).is_ok() {
                                                            local_llm::init_local_llm();
                                                        }
                                                    });
                                                }
                                                ui.add_space(2.0);
                                                ui.horizontal(|ui| {
                                                    let hf_url = p.hf_url;
                                                    ui.label(egui::RichText::new("🔗 Lien direct :").size(10.0).color(theme.text_secondary));
                                                    let link_lbl = ui.add(egui::Label::new(egui::RichText::new(p.filename).size(10.0).color(theme.accent).underline()).sense(egui::Sense::click()));
                                                    if link_lbl.on_hover_text(format!("{hf_url}\n(Cliquer pour copier l'URL)")).clicked() {
                                                        crate::clipboard::set_clipboard_text(hf_url);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    let copy_btn = ui.small_button("📋").on_hover_text("Copier l'URL de téléchargement");
                                                    let copy_id = ui.make_persistent_id(format!("dwell_copy_llm_url_{}", p.id));
                                                    if make_widget_accessible_and_activated(ui, &copy_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, copy_id, &copy_btn)
                                                    {
                                                        crate::clipboard::set_clipboard_text(hf_url);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                });
                                            } else {
                                                ui.label(egui::RichText::new(t!("ui.local_model_footer_info", name = active_preset.name).to_string()).size(10.5).color(theme.text_secondary));
                                            }
                                        });
                                } else {
                                    ui.add_space(4.0);

                                    // Bloc dédié Qwen2-VL : Supplément visuel & Grounding GUI
                                    egui::Frame::new()
                                        .fill(theme.control_bg)
                                        .stroke(egui::Stroke::new(1.0, theme.accent))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(t!("ui.vlm_grounding_title"))
                                                        .size(11.5)
                                                        .color(theme.accent)
                                                        .strong(),
                                                );
                                            });
                                            ui.add_space(2.0);
                                            ui.label(
                                                egui::RichText::new(t!("ui.vlm_grounding_desc"))
                                                    .size(10.5)
                                                    .color(theme.text_secondary),
                                            );
                                            ui.add_space(4.0);

                                            let mut vlm_on = local_llm::is_vlm_grounding_enabled();
                                            let chk_vlm = ui.checkbox(&mut vlm_on, t!("ui.vlm_grounding_enable"));
                                            let chk_vlm_id = ui.make_persistent_id("dwell_vlm_grounding_enabled");
                                            if chk_vlm.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, chk_vlm_id, &chk_vlm) {
                                                if !chk_vlm.changed() {
                                                    vlm_on = !vlm_on;
                                                }
                                                local_llm::set_vlm_grounding_enabled(vlm_on);
                                                if vlm_on {
                                                    local_llm::init_vlm_async(self.event_sender.clone());
                                                }
                                                play_earcon(Earcon::Success);
                                            }

                                            ui.add_space(4.0);
                                            let active_vlm = local_llm::get_active_vlm_preset();
                                            let mut model_to_delete = None;

                                            for preset in local_llm::VLM_PRESETS {
                                                let is_active = active_vlm.id == preset.id;
                                                let is_installed = local_llm::is_preset_downloaded(preset);

                                                ui.horizontal(|ui| {
                                                    let radio_label = format!("{} ({})", preset.name, preset.size_desc);
                                                    let radio_resp = ui.radio(is_active, radio_label);
                                                    let radio_id = ui.make_persistent_id(format!("dwell_vlm_preset_{}", preset.id));
                                                    if (make_widget_accessible_and_activated(ui, &radio_resp, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, radio_id, &radio_resp))
                                                        && !is_active
                                                    {
                                                        local_llm::set_active_vlm_preset(preset.id);
                                                        if local_llm::is_vlm_grounding_enabled() {
                                                            local_llm::init_vlm_async(self.event_sender.clone());
                                                        }
                                                        play_earcon(Earcon::Success);
                                                    }

                                                    if is_installed {
                                                        ui.label(egui::RichText::new(t!("ui.vlm_installed")).size(10.5).color(egui::Color32::from_rgb(100, 225, 130)).strong());
                                                        let del_btn = ui.small_button("🗑").on_hover_text(t!("ui.vlm_del_tooltip"));
                                                        let del_id = ui.make_persistent_id(format!("dwell_del_vlm_model_{}", preset.id));
                                                        if make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                            || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                        {
                                                            model_to_delete = Some(preset);
                                                        }
                                                    } else {
                                                        ui.label(egui::RichText::new(t!("ui.local_model_not_downloaded")).size(10.5).color(egui::Color32::from_rgb(255, 180, 80)));
                                                    }
                                                });
                                            }

                                            if let Some(p) = model_to_delete {
                                                let event_tx = self.event_sender.clone();
                                                std::thread::spawn(move || {
                                                    match local_llm::delete_preset_model(p) {
                                                        Ok(()) => {
                                                            play_earcon(Earcon::Success);
                                                            let _ = event_tx.send(AgentEvent::SilentNarration(t!("ui.vlm_deleted_msg", name = p.name).to_string()));
                                                        }
                                                        Err(e) => {
                                                            play_earcon(Earcon::Error);
                                                            let _ = event_tx.send(AgentEvent::SilentNarration(t!("ui.vlm_delete_err", name = p.name, err = e).to_string()));
                                                        }
                                                    }
                                                });
                                            }

                                            ui.add_space(6.0);
                                            let active_vlm_installed = local_llm::is_preset_downloaded(active_vlm);
                                            if let Some(dl) = self.active_downloads.iter().find(|d| d.label.contains("VL") || d.label.contains("Grounding") || d.label.contains(active_vlm.name)) {
                                                ui.add(
                                                    egui::ProgressBar::new(dl.percent / 100.0)
                                                        .text(format!("{:.1}% ({:.1}/{:.1} Mo - {:.1} Mo/s)", dl.percent, dl.downloaded_mb, dl.total_mb, dl.speed_mb_s))
                                                        .animate(true),
                                                );
                                            } else if !active_vlm_installed {
                                                let event_tx_clone = self.event_sender.clone();
                                                let p = *active_vlm;
                                                let btn_text = t!("ui.local_model_download_btn", name = p.name, size = p.size_desc).to_string();
                                                let dl_btn = ui.button(egui::RichText::new(format!("📥 {btn_text}")).strong().color(theme.accent));
                                                let dl_id = ui.make_persistent_id(format!("dwell_download_vlm_model_{}", p.id));
                                                if make_widget_accessible_and_activated(ui, &dl_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, dl_id, &dl_btn)
                                                {
                                                    std::thread::spawn(move || {
                                                        let _ = local_llm::ensure_llama_model_downloaded_for_preset(&p, &event_tx_clone);
                                                    });
                                                }
                                                ui.add_space(2.0);
                                                ui.horizontal(|ui| {
                                                    let hf_url = p.hf_url;
                                                    ui.label(egui::RichText::new("🔗 Lien direct :").size(10.0).color(theme.text_secondary));
                                                    let link_lbl = ui.add(egui::Label::new(egui::RichText::new(p.filename).size(10.0).color(theme.accent).underline()).sense(egui::Sense::click()));
                                                    if link_lbl.on_hover_text(format!("{hf_url}\n(Cliquer pour copier l'URL)")).clicked() {
                                                        crate::clipboard::set_clipboard_text(hf_url);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    let copy_btn = ui.small_button("📋").on_hover_text("Copier l'URL de téléchargement");
                                                    let copy_id = ui.make_persistent_id(format!("dwell_copy_vlm_url_{}", p.id));
                                                    if make_widget_accessible_and_activated(ui, &copy_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, copy_id, &copy_btn)
                                                    {
                                                        crate::clipboard::set_clipboard_text(hf_url);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                });
                                            }
                                        });

                                    ui.add_space(6.0);

                                    ui.label(egui::RichText::new(t!("ui.api_key_label", env = env_var_target)).size(11.0).color(egui::Color32::WHITE).strong());
                                    ui.add_space(2.0);

                                    ui.horizontal(|ui| {
                                        let key_input_id = egui::Id::NULL.with("api_key_input_field");
                                        let is_key_focused = ctx.memory(|m| m.has_focus(key_input_id));

                                        let paste_key_hit = ctx.input(|i| {
                                            i.events.iter().any(|e| {
                                                matches!(e, egui::Event::Paste(_))
                                                    || matches!(e, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.ctrl || modifiers.command)
                                                    || matches!(e, egui::Event::Key { key: egui::Key::Insert, pressed: true, modifiers, .. } if modifiers.shift)
                                            })
                                        });
                                        if is_key_focused && paste_key_hit {
                                            if let Some(clip) = get_clipboard_text().or_else(get_plain_clipboard_text) {
                                                let trimmed = clip.trim().to_string();
                                                if !trimmed.is_empty() {
                                                    self.api_key_input = trimmed;
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                            ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::V));
                                            ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::V));
                                        }
                                        let key_hint = t!("ui.api_key_hint").to_string();
                                        render_accessible_input(
                                            ui,
                                            key_input_id,
                                            &mut self.api_key_input,
                                            &key_hint,
                                            false,
                                            Some(230.0),
                                            None,
                                            !self.show_api_key_plain,
                                            theme,
                                        );

                                        let eye_icon = if self.show_api_key_plain { "🔒" } else { "👁" };
                                        let eye_btn = ui.button(eye_icon).on_hover_text(t!("ui.toggle_api_key_visibility"));
                                        let eye_id = ui.make_persistent_id("dwell_toggle_api_key_visibility");
                                        if make_widget_accessible_and_activated(ui, &eye_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, eye_id, &eye_btn)
                                        {
                                            self.show_api_key_plain = !self.show_api_key_plain;
                                        }

                                        let paste_btn = ui.button("📋").on_hover_text(t!("ui.paste_from_clipboard"));
                                        let paste_id = ui.make_persistent_id("dwell_paste_api_key");
                                        if make_widget_accessible_and_activated(ui, &paste_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, paste_id, &paste_btn)
                                        {
                                            if let Some(clip) = get_clipboard_text() {
                                                self.api_key_input = clip.trim().to_string();
                                            }
                                        }
                                    });

                                    ui.add_space(5.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(t!("ui.model_label", env = env_model_target)).size(11.0).color(egui::Color32::WHITE).strong());
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let rec_btn = ui.small_button(t!("ui.btn_model_recommended")).on_hover_text(t!("ui.restore_default_model_tooltip", model = default_model_name));
                                            let rec_id = ui.make_persistent_id(format!("dwell_model_recommended_{}", self.selected_provider_modal.env_prefix()));
                                            if make_widget_accessible_and_activated(ui, &rec_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, rec_id, &rec_btn)
                                            {
                                                self.model_input = default_model_name.to_string();
                                            }
                                        });
                                    });
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        let model_input_id = egui::Id::NULL.with("model_input_field");
                                        render_accessible_input(
                                            ui,
                                            model_input_id,
                                            &mut self.model_input,
                                            default_model_name,
                                            false,
                                            Some(240.0),
                                            None,
                                            false,
                                            theme,
                                        );
                                    });

                                    ui.add_space(5.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(t!("ui.endpoint_label")).size(11.0).color(egui::Color32::WHITE).strong());
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let def_ep_btn = ui.small_button(t!("ui.btn_endpoint_default")).on_hover_text(t!("ui.btn_endpoint_default_tooltip", url = default_endpoint_url).to_string());
                                            let def_ep_id = ui.make_persistent_id(format!("dwell_endpoint_default_{}", self.selected_provider_modal.env_prefix()));
                                            if make_widget_accessible_and_activated(ui, &def_ep_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, def_ep_id, &def_ep_btn)
                                            {
                                                self.endpoint_input = default_endpoint_url.to_string();
                                            }
                                        });
                                    });
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        let endpoint_id = egui::Id::NULL.with("endpoint_input_field");
                                        render_accessible_input(
                                            ui,
                                            endpoint_id,
                                            &mut self.endpoint_input,
                                            default_endpoint_url,
                                            false,
                                            Some(320.0),
                                            None,
                                            false,
                                            theme,
                                        ).on_hover_text(t!("ui.endpoint_hint_tooltip"));
                                    });
                                }

                                if let Some(ref err) = self.api_key_error {
                                    ui.add_space(2.0);
                                    ui.label(egui::RichText::new(err).color(egui::Color32::from_rgb(255, 110, 110)).size(11.0));
                                }

                                if self.selected_provider_modal == LlmProvider::Local {
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new(t!("ui.local_engine_no_key_needed")).size(10.5).color(egui::Color32::from_rgb(140, 200, 255)));
                                    ui.add_space(2.0);
                                }

                                let enter_pressed_in_fields = ctx.memory(|m| {
                                    m.has_focus(egui::Id::NULL.with("api_key_input_field"))
                                        || m.has_focus(egui::Id::NULL.with("model_input_field"))
                                        || m.has_focus(egui::Id::NULL.with("endpoint_input_field"))
                                }) && ctx.input(|i| {
                                    i.events.iter().any(|ev| match ev {
                                        egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                        egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                        _ => false,
                                    })
                                });

                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    let save_btn = ui.button(t!("ui.btn_save_apply"));
                                    let save_btn_id = ui.make_persistent_id("dwell_save_apply_llm");
                                    let save_btn_hit = make_widget_accessible_and_activated(ui, &save_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, save_btn_id, &save_btn);
                                    if save_btn_hit || enter_pressed_in_fields {
                                        let key = self.api_key_input.trim();
                                        let model = if self.model_input.trim().is_empty() { default_model_name } else { &self.model_input };
                                        let endpoint = if self.endpoint_input.trim().is_empty() { default_endpoint_url } else { &self.endpoint_input };

                                        if self.selected_provider_modal == LlmProvider::Local {
                                            let active_p = local_llm::get_active_preset();
                                            let active_id = active_p.id;
                                            let active_filename = active_p.filename;
                                            let provider_name = self.selected_provider_modal.display_name();

                                            self.llm_config = resolve_llm_config();
                                            self.llm_config.model = active_p.name.to_string();
                                            self.show_api_key_modal = false;
                                            self.api_key_error = None;

                                            std::thread::spawn(move || {
                                                let _ = write_env_var_to_file(".env", "LLM_PROVIDER", provider_name);
                                                std::env::set_var("LLM_PROVIDER", provider_name);
                                                local_llm::set_active_preset(active_id);
                                                let _ = write_env_var_to_file(".env", "LLM_MODEL", active_filename);
                                                std::env::set_var("LLM_MODEL", active_filename);
                                                let _ = write_env_var_to_file(".env", "LOCAL_LLAMA_MODEL", active_filename);
                                                std::env::set_var("LOCAL_LLAMA_MODEL", active_filename);
                                                local_llm::init_local_llm();
                                            });
                                        } else if let Err(e) = crate::fs_util::set_secret(env_var_target, key) {
                                            self.api_key_error = Some(t!("ui.api_key_write_err", err = e).to_string());
                                        } else if let Err(e) = write_env_var_to_file(".env", env_model_target, model) {
                                            self.api_key_error = Some(t!("ui.model_write_err", err = e).to_string());
                                        } else if let Err(e) = write_env_var_to_file(".env", env_endpoint_target, endpoint) {
                                            self.api_key_error = Some(t!("ui.endpoint_write_err", err = e).to_string());
                                        } else {
                                            let _ = write_env_var_to_file(".env", "LLM_PROVIDER", self.selected_provider_modal.display_name());
                                            std::env::set_var("LLM_PROVIDER", self.selected_provider_modal.display_name());
                                            std::env::set_var(env_var_target, key);
                                            std::env::set_var(env_model_target, model);
                                            std::env::set_var(env_endpoint_target, endpoint);
                                            self.llm_config = resolve_llm_config();
                                            self.show_api_key_modal = false;
                                        }
                                    }
                                    let cancel_btn = ui.button(t!("ui.btn_cancel"));
                                    let cancel_btn_id = ui.make_persistent_id("dwell_cancel_llm");
                                    if make_widget_accessible_and_activated(ui, &cancel_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, cancel_btn_id, &cancel_btn)
                                    {
                                        self.show_api_key_modal = false;
                                        self.api_key_error = None;
                                    }
                                });
                            }
                            SettingsTab::Accessibility => {
                                // 1. Profils de handicap
                                ui.label(
                                    egui::RichText::new(t!("ui.a11y_presets_title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(t!("ui.a11y_presets_desc"))
                                        .size(11.0)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(6.0);

                                // Détection automatique Plug and Play
                                ui.horizontal(|ui| {
                                    let pnp_btn = ui.button(
                                        egui::RichText::new(t!("ui.pnp_detect_btn"))
                                            .size(11.5)
                                            .color(theme.accent)
                                            .strong(),
                                    ).on_hover_text(t!("ui.pnp_detect_tooltip"));
                                    let pnp_id = ui.make_persistent_id("dwell_detect_pnp_accessibility");
                                    if make_widget_accessible_and_activated(ui, &pnp_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, pnp_id, &pnp_btn)
                                    {
                                        let report = crate::devices::detect_system_accessibility_pnp();
                                        self.active_disability_presets.clear();
                                        for p in &report.recommended_presets {
                                            self.active_disability_presets.insert(*p);
                                        }
                                        self.apply_active_disability_presets(ctx);
                                        play_earcon(Earcon::Success);
                                    }
                                });
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        for &preset in DisabilityPreset::ALL {
                                            let mut is_checked = self.active_disability_presets.contains(&preset);
                                            let preset_label = match preset {
                                                DisabilityPreset::Mute => {
                                                    let name = preset.display_name();
                                                    if name.contains('🔇') || name.contains('🗣') || name.contains('🤐') {
                                                        name
                                                    } else {
                                                        format!("🔇 {name}")
                                                    }
                                                }
                                                DisabilityPreset::Deaf => {
                                                    let name = preset.display_name();
                                                    if name.contains('🧏') || name.contains('🦻') || name.contains('👂') {
                                                        name
                                                    } else {
                                                        format!("🧏 {name}")
                                                    }
                                                }
                                                _ => preset.display_name(),
                                            };
                                            ui.horizontal_wrapped(|ui| {
                                                let chk_resp = ui.checkbox(&mut is_checked, preset_label);
                                                let chk_id = ui.make_persistent_id(format!("dwell_preset_{:?}", preset));
                                                let is_toggle_hit = make_toggle_accessible(ui, &chk_resp, theme.accent);
                                                if chk_resp.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, chk_id, &chk_resp) || is_toggle_hit {
                                                    self.toggle_disability_preset(preset, ctx);
                                                    play_earcon(Earcon::Success);
                                                }
                                                let is_solo = is_checked && self.active_disability_presets.len() == 1;
                                                let solo_label = if is_solo { t!("ui.a11y_preset_solo_active").to_string() } else { t!("ui.a11y_preset_solo").to_string() };
                                                let solo_btn = ui.small_button(solo_label).on_hover_text(t!("ui.a11y_preset_solo_tooltip"));
                                                let solo_id = ui.make_persistent_id(format!("dwell_solo_preset_{:?}", preset));
                                                if make_widget_accessible_and_activated(ui, &solo_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, solo_id, &solo_btn)
                                                {
                                                    self.select_exclusive_disability_preset(preset, ctx);
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                            ui.add_space(2.0);
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            let reset_all_btn = ui.small_button(t!("ui.a11y_btn_reset"))
                                                .on_hover_text(t!("ui.a11y_reset_presets_tooltip"));
                                            let reset_id = ui.make_persistent_id("dwell_reset_all_presets");
                                            if make_widget_accessible_and_activated(ui, &reset_all_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, reset_id, &reset_all_btn)
                                            {
                                                self.active_disability_presets.clear();
                                                self.apply_active_disability_presets(ctx);
                                                play_earcon(Earcon::Success);
                                            }
                                            if !self.has_deaf_disability() {
                                                let open_inst_btn = ui.small_button(t!("ui.a11y_btn_rhythm"))
                                                    .on_hover_text(t!("instrument.open_btn_tooltip"));
                                                let inst_id = ui.make_persistent_id("dwell_open_inst_btn");
                                                if make_widget_accessible_and_activated(ui, &open_inst_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, inst_id, &open_inst_btn)
                                                {
                                                    self.open_instrument_card();
                                                    self.show_api_key_modal = false;
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                            if self.should_show_subtitles_button() {
                                                let is_sub_on = self.is_subtitles_open();
                                                let sub_label = if is_sub_on {
                                                    t!("ui.btn_subtitles_active").to_string()
                                                } else {
                                                    t!("ui.btn_subtitles").to_string()
                                                };
                                                let sub_tooltip = if is_sub_on {
                                                    t!("ui.btn_subtitles_active_tooltip").to_string()
                                                } else {
                                                    t!("ui.btn_subtitles_tooltip").to_string()
                                                };
                                                let sub_btn = ui.small_button(format!("💬 {}", sub_label))
                                                    .on_hover_text(sub_tooltip);
                                                let sub_id = ui.make_persistent_id("dwell_open_sub_btn");
                                                if make_widget_accessible_and_activated(ui, &sub_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, sub_id, &sub_btn)
                                                {
                                                    if is_sub_on {
                                                        self.stop_live_subtitles();
                                                    } else {
                                                        self.start_live_subtitles(None);
                                                    }
                                                    self.show_api_key_modal = false;
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                            let open_kbd_btn = ui.small_button(t!("ui.a11y_btn_keyboard"))
                                                .on_hover_text(t!("keyboard.open_btn_tooltip"));
                                            let kbd_id = ui.make_persistent_id("dwell_open_kbd_btn");
                                            if make_widget_accessible_and_activated(ui, &open_kbd_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, kbd_id, &open_kbd_btn)
                                            {
                                                self.open_keyboard_card();
                                                self.show_api_key_modal = false;
                                                play_earcon(Earcon::Success);
                                            }
                                            let aac_btn_label = {
                                                let tr = t!("ui.a11y_btn_aac").to_string();
                                                if tr == "ui.a11y_btn_aac" || tr.is_empty() {
                                                    "💬 Grille CAA".to_string()
                                                } else {
                                                    tr
                                                }
                                            };
                                            let aac_btn_tooltip = {
                                                let tr = t!("aac.open_btn_tooltip").to_string();
                                                if tr == "aac.open_btn_tooltip" || tr.is_empty() {
                                                    "Ouvrir la grille de communication par pictogrammes (CAA / ARASAAC)".to_string()
                                                } else {
                                                    tr
                                                }
                                            };
                                            let open_aac_btn = ui.small_button(aac_btn_label)
                                                .on_hover_text(aac_btn_tooltip);
                                            let aac_id = ui.make_persistent_id("dwell_open_aac_btn");
                                            if make_widget_accessible_and_activated(ui, &open_aac_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, aac_id, &open_aac_btn)
                                            {
                                                self.open_aac_card();
                                                let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                                                if let Some(ref mut state) = *guard {
                                                    state.active_category = None;
                                                    state.scan_cat_index = 0;
                                                }
                                                self.show_api_key_modal = false;
                                                play_earcon(Earcon::Success);
                                            }
                                            if self.should_show_dictate_button() {
                                                let dict_label = if self.dictation_mode {
                                                    format!("🛑 {}", t!("commands.disable_dictation"))
                                                } else {
                                                    format!("🎙️ {}", t!("keybindings.bind_dictation"))
                                                };
                                                let dict_tooltip = if self.dictation_mode {
                                                    t!("commands.disable_dictation").to_string()
                                                } else {
                                                    format!("{} (F8)", t!("keybindings.bind_dictation"))
                                                };
                                                let dict_btn = if self.dictation_mode {
                                                    ui.add(
                                                        egui::Button::new(
                                                            egui::RichText::new(&dict_label)
                                                                .color(egui::Color32::WHITE)
                                                                .strong(),
                                                        )
                                                        .fill(egui::Color32::from_rgb(220, 50, 50))
                                                        .small(),
                                                    )
                                                } else {
                                                    ui.small_button(&dict_label)
                                                }
                                                .on_hover_text(dict_tooltip);
                                                let dict_id = ui.make_persistent_id("dwell_toggle_dict_btn");
                                                if make_widget_accessible_and_activated(ui, &dict_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, dict_id, &dict_btn)
                                                {
                                                    self.toggle_dictation_mode();
                                                    self.show_api_key_modal = false;
                                                }
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 2. Options du narrateur et retours audio
                                ui.label(
                                    egui::RichText::new(t!("ui.a11y_audio_section_title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(t!("ui.a11y_narrator_voice"))
                                                .size(11.5)
                                                .strong()
                                                .color(egui::Color32::WHITE),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            for &profile in VoiceProfile::ALL {
                                                let is_selected = self.voice_gender == profile;
                                                let (icon, label) = match profile {
                                                    VoiceProfile::Denise => ("👩", t!("voice.profile_denise").to_string()),
                                                    VoiceProfile::Henri => ("👨", t!("voice.profile_henri").to_string()),
                                                    VoiceProfile::Hortense => ("🎙️", t!("voice.profile_hortense").to_string()),
                                                    VoiceProfile::Paul => ("🎩", t!("voice.profile_paul").to_string()),
                                                    VoiceProfile::Sylvie => ("🍁", t!("voice.profile_sylvie").to_string()),
                                                    VoiceProfile::Jean => ("⚡", t!("voice.profile_jean").to_string()),
                                                    VoiceProfile::Chinese => ("🇨🇳", t!("voice.profile_chinese").to_string()),
                                                    VoiceProfile::Russian => ("🇷🇺", t!("voice.profile_russian").to_string()),
                                                    VoiceProfile::Japanese => ("🇯🇵", t!("voice.profile_japanese").to_string()),
                                                    VoiceProfile::Clone => ("🧬", t!("voice.profile_clone", gender = "").to_string()),
                                                };
                                                let btn_text = format!("{icon} {label}");
                                                let resp = ui.selectable_label(is_selected, btn_text);
                                                let id = ui.make_persistent_id(format!("dwell_voice_{:?}", profile));
                                                let is_key = make_widget_accessible_and_activated(ui, &resp, theme.accent);
                                                if resp.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, id, &resp) || is_key {
                                                    if !is_selected {
                                                        self.set_voice_gender(profile);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(4.0);
                                        let mut read_msgs = self.auto_read_agent_messages;
                                        let resp_msgs = ui.checkbox(
                                            &mut read_msgs,
                                            egui::RichText::new(t!("ui.a11y_auto_read_msgs"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        );
                                        let id_msgs = ui.make_persistent_id("dwell_auto_read_msgs");
                                        let is_msgs_key = make_toggle_accessible(ui, &resp_msgs, theme.accent);
                                        if resp_msgs.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_msgs, &resp_msgs) || is_msgs_key {
                                            if resp_msgs.changed() {
                                                self.auto_read_agent_messages = read_msgs;
                                            } else {
                                                self.auto_read_agent_messages = !self.auto_read_agent_messages;
                                            }
                                            let val_str = if self.auto_read_agent_messages { "true" } else { "false" };
                                            let _ = write_env_var_to_file(".env", "AUTO_READ_MESSAGES", val_str);
                                            std::env::set_var("AUTO_READ_MESSAGES", val_str);
                                        }

                                        ui.add_space(4.0);

                                        let mut beacon_map = crate::audio_player::is_auditory_beacon_map_enabled();
                                        let resp_beacon = ui.checkbox(
                                            &mut beacon_map,
                                            egui::RichText::new(t!("ui.auditory_beacon_map_label"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.auditory_beacon_map_tooltip"));
                                        let id_beacon = ui.make_persistent_id("dwell_auditory_beacon_map_enabled");
                                        let is_beacon_key = make_toggle_accessible(ui, &resp_beacon, theme.accent);
                                        if resp_beacon.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_beacon, &resp_beacon) || is_beacon_key {
                                            let new_val = if resp_beacon.changed() { beacon_map } else { !beacon_map };
                                            crate::audio_player::set_auditory_beacon_map_enabled(new_val);
                                            play_earcon(Earcon::Success);
                                        }

                                        ui.add_space(4.0);

                                        let mut read_sugs = self.auto_read_suggestions;
                                        let resp_sugs = ui.checkbox(
                                            &mut read_sugs,
                                            egui::RichText::new(t!("ui.a11y_auto_read_sugs"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        );
                                        let id_sugs = ui.make_persistent_id("dwell_auto_read_sugs");
                                        let is_sugs_key = make_toggle_accessible(ui, &resp_sugs, theme.accent);
                                        if resp_sugs.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_sugs, &resp_sugs) || is_sugs_key {
                                            if resp_sugs.changed() {
                                                self.auto_read_suggestions = read_sugs;
                                            } else {
                                                self.auto_read_suggestions = !self.auto_read_suggestions;
                                            }
                                            let val_str = if self.auto_read_suggestions { "true" } else { "false" };
                                            let _ = write_env_var_to_file(".env", "AUTO_READ_SUGGESTIONS", val_str);
                                            std::env::set_var("AUTO_READ_SUGGESTIONS", val_str);
                                        }

                                        ui.add_space(4.0);

                                        let mut earcons = self.earcons_enabled;
                                        let resp_earcons = ui.checkbox(
                                            &mut earcons,
                                            egui::RichText::new(t!("ui.a11y_earcons"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        );
                                        let id_earcons = ui.make_persistent_id("dwell_earcons_enabled");
                                        let is_earcons_key = make_toggle_accessible(ui, &resp_earcons, theme.accent);
                                        if resp_earcons.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_earcons, &resp_earcons) || is_earcons_key {
                                            if resp_earcons.changed() {
                                                self.earcons_enabled = earcons;
                                            } else {
                                                self.earcons_enabled = !self.earcons_enabled;
                                            }
                                            crate::overlay::set_earcons_enabled(self.earcons_enabled);
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 3b. Filtres Spasticité, Parkinson & Dystonie
                                ui.label(
                                    egui::RichText::new(t!("ui.filters_title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(t!("ui.filters_desc"))
                                        .size(10.5)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let mut steady_click = is_steady_click_enabled();
                                        let resp_steady = ui.checkbox(
                                            &mut steady_click,
                                            egui::RichText::new(t!("ui.filter_steady_click"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.filter_steady_click_tooltip"));
                                        let id_steady = ui.make_persistent_id("dwell_steady_click_enabled");
                                        if resp_steady.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_steady, &resp_steady) {
                                            if !resp_steady.changed() { steady_click = !steady_click; }
                                            set_steady_click_enabled(steady_click);
                                            play_earcon(Earcon::Success);
                                        }

                                        ui.add_space(3.0);

                                        let mut prevent_drag = is_prevent_accidental_drag();
                                        let resp_drag = ui.checkbox(
                                            &mut prevent_drag,
                                            egui::RichText::new(t!("ui.filter_prevent_drag"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.filter_prevent_drag_tooltip"));
                                        let id_drag = ui.make_persistent_id("dwell_prevent_accidental_drag");
                                        if resp_drag.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_drag, &resp_drag) {
                                            if !resp_drag.changed() { prevent_drag = !prevent_drag; }
                                            set_prevent_accidental_drag(prevent_drag);
                                            play_earcon(Earcon::Success);
                                        }

                                        ui.add_space(3.0);

                                        let mut bounce_keys = is_bounce_keys_enabled();
                                        let resp_bounce = ui.checkbox(
                                            &mut bounce_keys,
                                            egui::RichText::new(t!("ui.filter_bounce_keys"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.filter_bounce_keys_tooltip"));
                                        let id_bounce = ui.make_persistent_id("dwell_bounce_keys_enabled");
                                        if resp_bounce.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_bounce, &resp_bounce) {
                                            if !resp_bounce.changed() { bounce_keys = !bounce_keys; }
                                            set_bounce_keys_enabled(bounce_keys);
                                            play_earcon(Earcon::Success);
                                        }

                                        if bounce_keys {
                                            ui.add_space(2.0);
                                            let mut cur_ms = get_bounce_keys_ms();
                                            let prev_ms = cur_ms;
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("ui.filter_bounce_keys_delay")).size(11.0).color(theme.text_secondary));
                                                let slider = egui::Slider::new(&mut cur_ms, 80..=500).suffix(" ms").step_by(10.0);
                                                ui.add(slider).on_hover_text(t!("ui.filter_bounce_keys_delay_tooltip"));
                                            });
                                            if cur_ms != prev_ms {
                                                set_bounce_keys_ms(cur_ms);
                                            }
                                        }

                                        ui.add_space(3.0);

                                        let mut tremor_filter = is_tremor_filter_enabled();
                                        let resp_tremor = ui.checkbox(
                                            &mut tremor_filter,
                                            egui::RichText::new(t!("ui.filter_tremor"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.filter_tremor_tooltip"));
                                        let id_tremor = ui.make_persistent_id("dwell_tremor_filter_enabled");
                                        if resp_tremor.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_tremor, &resp_tremor) {
                                            if !resp_tremor.changed() { tremor_filter = !tremor_filter; }
                                            set_tremor_filter_enabled(tremor_filter);
                                            let val_str = if tremor_filter { "true" } else { "false" };
                                            let _ = write_env_var_to_file(".env", "TREMOR_FILTER_ENABLED", val_str);
                                            std::env::set_var("TREMOR_FILTER_ENABLED", val_str);
                                            play_earcon(Earcon::Success);
                                        }

                                        ui.add_space(3.0);

                                        let mut shock_guard = is_spasm_shock_guard();
                                        let resp_shock = ui.checkbox(
                                            &mut shock_guard,
                                            egui::RichText::new(t!("ui.filter_shock_guard"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.filter_shock_guard_tooltip"));
                                        let id_shock = ui.make_persistent_id("dwell_spasm_shock_guard");
                                        if resp_shock.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_shock, &resp_shock) {
                                            if !resp_shock.changed() { shock_guard = !shock_guard; }
                                            set_spasm_shock_guard(shock_guard);
                                            play_earcon(Earcon::Success);
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 3. Clic par temporisation au survol (Dwell Timing)
                                ui.label(egui::RichText::new(t!("ui.dwell_timing_label")).size(12.0).color(theme.accent).strong());
                                ui.add_space(4.0);
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let mut current_dwell_ms = self.dwell_state.dwell_duration.as_millis() as u64;
                                        let prev_dwell_ms = current_dwell_ms;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("ui.dwell_delay_label")).size(11.5).strong().color(egui::Color32::WHITE));
                                            let slider = egui::Slider::new(&mut current_dwell_ms, 0..=5000).step_by(50.0).custom_formatter(|val, _| {
                                                if val <= 0.0 { t!("ui.dwell_disabled").to_string() } else { format!("{:.0} ms", val) }
                                            });
                                            let slider_resp = ui.add(slider).on_hover_text(t!("ui.dwell_tooltip"));
                                            make_slider_accessible(ui, &slider_resp, theme.accent);
                                        });
                                        if current_dwell_ms != prev_dwell_ms {
                                            self.dwell_state.dwell_duration = Duration::from_millis(current_dwell_ms);
                                            let _ = write_env_var_to_file(".env", "DWELL_TIME_MS", &current_dwell_ms.to_string());
                                            std::env::set_var("DWELL_TIME_MS", current_dwell_ms.to_string());
                                        }

                                        if current_dwell_ms > 0 {
                                            ui.add_space(3.0);
                                            let mut current_act_delay_ms = self.dwell_state.activation_delay.as_millis() as u64;
                                            let prev_act_delay_ms = current_act_delay_ms;
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("ui.dwell_gauge_delay_label")).size(11.5).strong().color(egui::Color32::WHITE));
                                                let act_slider = egui::Slider::new(&mut current_act_delay_ms, 0..=2500).step_by(50.0).custom_formatter(|val, _| {
                                                    if val <= 0.0 { t!("ui.dwell_gauge_delay_immediate").to_string() } else { format!("{:.0} ms", val) }
                                                });
                                                let act_resp = ui.add(act_slider).on_hover_text(t!("ui.dwell_gauge_delay_tooltip"));
                                                make_slider_accessible(ui, &act_resp, theme.accent);
                                            });
                                            if current_act_delay_ms != prev_act_delay_ms {
                                                self.dwell_state.activation_delay = Duration::from_millis(current_act_delay_ms);
                                                let _ = write_env_var_to_file(".env", "DWELL_ACTIVATION_DELAY_MS", &current_act_delay_ms.to_string());
                                                std::env::set_var("DWELL_ACTIVATION_DELAY_MS", current_act_delay_ms.to_string());
                                            }
                                        }

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        let mut auditory_scan = crate::app_switch::is_auditory_scanning_enabled();
                                        let resp_auditory = ui.checkbox(
                                            &mut auditory_scan,
                                            egui::RichText::new(t!("ui.auditory_scan_checkbox"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.auditory_scan_tooltip"));
                                        let id_auditory = ui.make_persistent_id("dwell_auditory_scanning_enabled");
                                        if resp_auditory.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_auditory, &resp_auditory) {
                                            let new_val = if resp_auditory.changed() { auditory_scan } else { !auditory_scan };
                                            crate::app_switch::set_auditory_scanning_enabled(new_val);
                                            play_earcon(Earcon::Success);
                                        }

                                        ui.add_space(4.0);

                                        let mut auto_scan = self.switch_auto_scroll;
                                        let resp_auto_scan = ui.checkbox(
                                            &mut auto_scan,
                                            egui::RichText::new(t!("ui.a11y_switch_auto_scan"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.a11y_switch_auto_scan_tooltip"));
                                        let id_auto_scan = ui.make_persistent_id("dwell_switch_auto_scroll");
                                        let is_scan_key = make_toggle_accessible(ui, &resp_auto_scan, theme.accent);
                                        if resp_auto_scan.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_auto_scan, &resp_auto_scan) || is_scan_key {
                                            if resp_auto_scan.changed() {
                                                self.switch_auto_scroll = auto_scan;
                                            } else {
                                                self.switch_auto_scroll = !self.switch_auto_scroll;
                                            }
                                            let val_str = if self.switch_auto_scroll { "true" } else { "false" };
                                            let _ = write_env_var_to_file(".env", "SWITCH_AUTO_SCROLL", val_str);
                                            std::env::set_var("SWITCH_AUTO_SCROLL", val_str);
                                        }

                                        // 4. Contacteur unique (Switch Access)
                                        let mut cur_long_press = SWITCH_LONG_PRESS_MS.load(Ordering::Relaxed);
                                        let prev_long_press = cur_long_press;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("ui.switch_long_press_label")).size(11.5).strong().color(egui::Color32::WHITE));
                                            let slider = egui::Slider::new(&mut cur_long_press, 400..=4000).step_by(50.0).suffix(" ms");
                                            let slider_resp = ui.add(slider).on_hover_text(t!("ui.switch_long_press_tooltip"));
                                            make_slider_accessible(ui, &slider_resp, theme.accent);
                                        });
                                        if cur_long_press != prev_long_press {
                                            SWITCH_LONG_PRESS_MS.store(cur_long_press, Ordering::Relaxed);
                                            let _ = write_env_var_to_file(".env", "SWITCH_LONG_PRESS_MS", &cur_long_press.to_string());
                                            std::env::set_var("SWITCH_LONG_PRESS_MS", cur_long_press.to_string());
                                        }

                                        let mut cur_debounce = SWITCH_DEBOUNCE_MS.load(Ordering::Relaxed);
                                        let prev_debounce = cur_debounce;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("ui.switch_debounce_label")).size(11.5).strong().color(egui::Color32::WHITE));
                                            let slider = egui::Slider::new(&mut cur_debounce, 50..=1500).step_by(25.0).suffix(" ms");
                                            let slider_resp = ui.add(slider).on_hover_text(t!("ui.switch_debounce_tooltip"));
                                            make_slider_accessible(ui, &slider_resp, theme.accent);
                                        });
                                        if cur_debounce != prev_debounce {
                                            SWITCH_DEBOUNCE_MS.store(cur_debounce, Ordering::Relaxed);
                                            let _ = write_env_var_to_file(".env", "SWITCH_DEBOUNCE_MS", &cur_debounce.to_string());
                                            std::env::set_var("SWITCH_DEBOUNCE_MS", cur_debounce.to_string());
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 5. Démarrage automatique avec le système (Autostart)
                                ui.label(
                                    egui::RichText::new(t!("ui.autostart_title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(t!("ui.autostart_desc"))
                                        .size(10.5)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let mut autostart_on = crate::autostart::is_autostart_enabled();
                                        let resp_autostart = ui.checkbox(
                                            &mut autostart_on,
                                            egui::RichText::new(t!("ui.autostart_checkbox"))
                                                .size(11.5)
                                                .color(theme.text_primary),
                                        ).on_hover_text(t!("ui.autostart_tooltip"));
                                        let id_autostart = ui.make_persistent_id("dwell_autostart_enabled");
                                        let is_autostart_key = make_toggle_accessible(ui, &resp_autostart, theme.accent);
                                        if resp_autostart.changed() || apply_dwell_to_response(ui, &mut self.dwell_state, id_autostart, &resp_autostart) || is_autostart_key {
                                            let new_val = if resp_autostart.changed() { autostart_on } else { !autostart_on };
                                            match crate::autostart::set_autostart(new_val) {
                                                Ok(_) => play_earcon(Earcon::Success),
                                                Err(_) => play_earcon(Earcon::Error),
                                            }
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let close_a11y_btn = ui.button(t!("ui.btn_close"));
                                    let close_a11y_id = ui.make_persistent_id("dwell_close_a11y_tab");
                                    if make_widget_accessible_and_activated(ui, &close_a11y_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_a11y_id, &close_a11y_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Voice => {
                                ui.label(
                                    egui::RichText::new(t!("voice.tab_desc"))
                                        .size(11.5)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(6.0);

                                // Modèle de reconnaissance vocale Whisper
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Modèle vocal Whisper")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(theme.accent),
                                            );
                                        });
                                        ui.add_space(2.0);
                                        ui.label(
                                            egui::RichText::new("Transcription vocale locale 100% hors-ligne (modèle ggml-base.bin, ~148 Mo).")
                                                .size(10.5)
                                                .color(theme.text_secondary),
                                        );
                                        ui.add_space(4.0);

                                        let whisper_installed = crate::audio::is_whisper_model_installed();
                                        let whisper_dl = self.active_downloads.iter().find(|d| d.label.contains("Whisper"));

                                        if let Some(dl) = whisper_dl {
                                            ui.add(
                                                egui::ProgressBar::new(dl.percent / 100.0)
                                                    .text(format!("{} - {:.1} % ({:.1} / {:.1} Mo - {:.1} Mo/s)", dl.label, dl.percent, dl.downloaded_mb, dl.total_mb, dl.speed_mb_s))
                                                    .animate(true),
                                            );
                                        } else if whisper_installed {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("✅ Modèle Whisper installé et prêt")
                                                        .size(11.0)
                                                        .color(egui::Color32::from_rgb(100, 225, 130))
                                                        .strong(),
                                                );
                                                let del_btn = ui.small_button("🗑").on_hover_text("Supprimer le modèle Whisper du disque");
                                                let del_id = ui.make_persistent_id("dwell_del_whisper_model");
                                                if make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                {
                                                    let _ = crate::audio::delete_whisper_model();
                                                    self.whisper_ready = false;
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        } else {
                                            ui.horizontal(|ui| {
                                                let dl_btn = ui.button(
                                                    egui::RichText::new("📥 Télécharger le modèle Whisper (148 Mo)")
                                                        .strong()
                                                        .color(theme.accent),
                                                );
                                                let dl_id = ui.make_persistent_id("dwell_download_whisper_model");
                                                if make_widget_accessible_and_activated(ui, &dl_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, dl_id, &dl_btn)
                                                {
                                                    crate::audio::trigger_whisper_download_and_init(self.event_sender.clone());
                                                    play_earcon(Earcon::Navigation);
                                                }
                                            });
                                            ui.add_space(2.0);
                                            ui.horizontal(|ui| {
                                                let whisper_url = crate::audio::WHISPER_HF_URL;
                                                ui.label(egui::RichText::new("🔗 Lien direct :").size(10.0).color(theme.text_secondary));
                                                let link_lbl = ui.add(egui::Label::new(egui::RichText::new("ggml-base.bin").size(10.0).color(theme.accent).underline()).sense(egui::Sense::click()));
                                                if link_lbl.on_hover_text(format!("{whisper_url}\n(Cliquer pour copier l'URL)")).clicked() {
                                                    crate::clipboard::set_clipboard_text(whisper_url);
                                                    play_earcon(Earcon::Success);
                                                }
                                                let copy_btn = ui.small_button("📋").on_hover_text("Copier l'URL de téléchargement");
                                                let copy_id = ui.make_persistent_id("dwell_copy_whisper_url");
                                                if make_widget_accessible_and_activated(ui, &copy_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, copy_id, &copy_btn)
                                                {
                                                    crate::clipboard::set_clipboard_text(whisper_url);
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        }
                                    });
                                ui.add_space(6.0);

                                // 1. Choix du profil vocal
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(t!("voice.active_narrator"))
                                                .size(12.0)
                                                .strong()
                                                .color(theme.accent),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            for &profile in VoiceProfile::ALL {
                                                let is_selected = self.voice_gender == profile;
                                                let (icon, label) = match profile {
                                                    VoiceProfile::Denise => ("👩", t!("voice.profile_denise").to_string()),
                                                    VoiceProfile::Henri => ("👨", t!("voice.profile_henri").to_string()),
                                                    VoiceProfile::Hortense => ("🎙️", t!("voice.profile_hortense").to_string()),
                                                    VoiceProfile::Paul => ("🎩", t!("voice.profile_paul").to_string()),
                                                    VoiceProfile::Sylvie => ("🍁", t!("voice.profile_sylvie").to_string()),
                                                    VoiceProfile::Jean => ("⚡", t!("voice.profile_jean").to_string()),
                                                    VoiceProfile::Chinese => ("🇨🇳", t!("voice.profile_chinese").to_string()),
                                                    VoiceProfile::Russian => ("🇷🇺", t!("voice.profile_russian").to_string()),
                                                    VoiceProfile::Japanese => ("🇯🇵", t!("voice.profile_japanese").to_string()),
                                                    VoiceProfile::Clone => {
                                                        let g = if self.voice_clone_gender == "male" { t!("voice.gender_male") } else { t!("voice.gender_female") };
                                                        ("🧬", t!("voice.profile_clone", gender = g).to_string())
                                                    }
                                                };
                                                let btn_text = format!("{icon} {label}");
                                                let resp = ui.selectable_label(is_selected, btn_text);
                                                let id = ui.make_persistent_id(format!("dwell_voice_tab_{:?}", profile));
                                                let is_key = make_widget_accessible_and_activated(ui, &resp, theme.accent);
                                                if resp.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, id, &resp) || is_key {
                                                    if !is_selected {
                                                        self.set_voice_gender(profile);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                }
                                            }
                                        });

                                        ui.add_space(8.0);
                                        ui.separator();
                                        ui.add_space(6.0);

                                        // Zone de test de la voix
                                        ui.label(
                                            egui::RichText::new(t!("voice.test_title"))
                                                .size(11.0)
                                                .color(egui::Color32::WHITE)
                                                .strong(),
                                        );
                                        ui.add_space(2.0);
                                        let enter_in_test_field = ctx.memory(|m| {
                                            m.has_focus(egui::Id::NULL.with("voice_test_text_input"))
                                        }) && ctx.input(|i| {
                                            i.events.iter().any(|ev| match ev {
                                                egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                                egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                                _ => false,
                                            })
                                        });

                                        ui.horizontal(|ui| {
                                            render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("voice_test_text_input"),
                                                &mut self.voice_test_text_input,
                                                &t!("voice.test_hint"),
                                                false,
                                                Some((ui.available_width() - 95.0).max(120.0)),
                                                None,
                                                false,
                                                theme,
                                            );
                                            let test_btn = ui.button(t!("voice.test_btn"));
                                            let test_btn_id = ui.make_persistent_id("dwell_voice_test_btn");
                                            let test_btn_hit = make_widget_accessible_and_activated(ui, &test_btn, theme.accent);
                                            let test_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, test_btn_id, &test_btn);
                                            if test_btn_hit || test_dwell || enter_in_test_field {
                                                let tts_text = if self.voice_test_text_input.trim().is_empty() {
                                                    t!("voice.test_default_phrase").to_string()
                                                } else {
                                                    self.voice_test_text_input.trim().to_string()
                                                };
                                                let _ = self.tts_sender.send(TtsCommand::Speak(tts_text));
                                                play_earcon(Earcon::Success);
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 2. Entraîneur de données "Click & Record" & Clonage vocal
                                let sample_path = std::path::Path::new("models/voice_reference.wav");
                                let effective_path = if sample_path.is_file() {
                                    Some(sample_path)
                                } else if !self.voice_reference_wav_input.trim().is_empty() && std::path::Path::new(self.voice_reference_wav_input.trim()).is_file() {
                                    Some(std::path::Path::new(self.voice_reference_wav_input.trim()))
                                } else {
                                    None
                                };
                                let sample_exists = effective_path.is_some();

                                if sample_exists && self.voice_sample_duration_secs <= 0.0 {
                                    if let Some(p) = effective_path {
                                        if let Some(dur) = crate::tts::get_wav_duration_secs(p) {
                                            self.voice_sample_duration_secs = dur;
                                        }
                                    }
                                }
                                let total_dur = self.voice_sample_duration_secs;

                                // Dépouillement asynchrone de la phrase guide générée par le LLM
                                if let Some(ref rx) = self.voice_guide_rx {
                                    match rx.try_recv() {
                                        Ok(phrase) => {
                                            self.voice_guide_phrase = phrase;
                                            self.voice_guide_generating = false;
                                            self.voice_guide_rx = None;
                                            ctx.request_repaint();
                                        }
                                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                            self.voice_guide_generating = false;
                                            self.voice_guide_rx = None;
                                            ctx.request_repaint();
                                        }
                                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                                            ctx.request_repaint_after(Duration::from_millis(80));
                                        }
                                    }
                                }

                                // Dépouillement des samples une fois l'enregistrement terminé
                                if let Some(ref rx) = self.voice_recorder_result_rx {
                                    if let Ok(samples) = rx.try_recv() {
                                        self.voice_is_recording_sample = false;
                                        self.voice_recorder_stop_tx = None;
                                        self.voice_recorder_result_rx = None;
                                        self.voice_record_start = None;

                                        if !samples.is_empty() {
                                            let sample_rate = 16000;
                                            let dest_path = std::path::Path::new("models/voice_reference.wav");
                                            let (saved_dur, save_res) = if self.voice_record_append {
                                                match crate::tts::append_wav_file(dest_path, &samples, sample_rate) {
                                                    Ok((_count, dur)) => (dur, Ok(())),
                                                    Err(e) => (samples.len() as f32 / sample_rate as f32, Err(e)),
                                                }
                                            } else {
                                                let dur = samples.len() as f32 / sample_rate as f32;
                                                let res = crate::tts::save_wav_file(dest_path, &samples, sample_rate);
                                                (dur, res)
                                            };

                                            if let Err(e) = save_res {
                                                self.voice_status_feedback = Some(format!("Erreur sauvegarde WAV : {e}"));
                                            } else {
                                                self.voice_sample_duration_secs = saved_dur;
                                                self.voice_reference_wav_input = "models/voice_reference.wav".to_string();
                                                let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_WAV", "models/voice_reference.wav");
                                                std::env::set_var("VOICE_REFERENCE_WAV", "models/voice_reference.wav");

                                                // Transcription automatique en direct par Whisper
                                                if let Some(transcription) = crate::audio::transcribe_audio_samples(&samples) {
                                                    let clean_tr = transcription.trim().to_string();
                                                    if !clean_tr.is_empty() {
                                                        let new_text = if self.voice_record_append && !self.voice_reference_text_input.trim().is_empty() {
                                                            let existing = self.voice_reference_text_input.trim();
                                                            let sep = if existing.ends_with('.') || existing.ends_with('!') || existing.ends_with('?') {
                                                                " "
                                                            } else {
                                                                ". "
                                                            };
                                                            format!("{}{}{}", existing, sep, clean_tr)
                                                        } else {
                                                            clean_tr
                                                        };
                                                        self.voice_reference_text_input = new_text.clone();
                                                        let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_TEXT", &new_text);
                                                        std::env::set_var("VOICE_REFERENCE_TEXT", &new_text);
                                                    }
                                                }

                                                self.set_voice_gender_silent(VoiceProfile::Clone);
                                                if self.voice_record_append {
                                                    self.voice_status_feedback = Some(t!("voice.status_append_success", duration = format!("{saved_dur:.1}")).to_string());
                                                } else {
                                                    self.voice_status_feedback = Some(t!("voice.status_save_success", duration = format!("{saved_dur:.1}")).to_string());
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        }
                                    }
                                }

                                ui.label(
                                    egui::RichText::new(t!("voice.trainer_title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(t!("voice.trainer_desc"))
                                        .size(11.0)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        // Sélecteur de genre pour la voix clonée
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(t!("voice.clone_gender_label"))
                                                    .size(11.0)
                                                    .color(egui::Color32::WHITE)
                                                    .strong(),
                                            );
                                            let is_female = self.voice_clone_gender != "male";
                                            let female_btn = ui.selectable_label(
                                                is_female,
                                                egui::RichText::new(t!("voice.gender_female_btn"))
                                                    .size(11.0)
                                                    .color(if is_female { theme.accent } else { theme.text_secondary }),
                                            ).on_hover_text(t!("voice.gender_female_tooltip"));
                                            let female_btn_id = ui.make_persistent_id("dwell_voice_clone_gender_female");
                                            let is_female_hit = make_widget_accessible_and_activated(ui, &female_btn, theme.accent);
                                            let is_female_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, female_btn_id, &female_btn);
                                            if (is_female_hit || is_female_dwell) && !is_female {
                                                self.set_voice_clone_gender("female");
                                            }

                                            let is_male = self.voice_clone_gender == "male";
                                            let male_btn = ui.selectable_label(
                                                is_male,
                                                egui::RichText::new(t!("voice.gender_male_btn"))
                                                    .size(11.0)
                                                    .color(if is_male { theme.accent } else { theme.text_secondary }),
                                            ).on_hover_text(t!("voice.gender_male_tooltip"));
                                            let male_btn_id = ui.make_persistent_id("dwell_voice_clone_gender_male");
                                            let is_male_hit = make_widget_accessible_and_activated(ui, &male_btn, theme.accent);
                                            let is_male_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, male_btn_id, &male_btn);
                                            if (is_male_hit || is_male_dwell) && !is_male {
                                                self.set_voice_clone_gender("male");
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // Phrase guide
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("voice.guide_phrase_label")).size(10.5).color(theme.text_secondary));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let btn_text = if self.voice_guide_generating {
                                                    t!("voice.guide_generating").to_string()
                                                } else {
                                                    t!("voice.guide_btn_new").to_string()
                                                };
                                                let gen_btn = ui.small_button(btn_text).on_hover_text(t!("voice.guide_btn_tooltip"));
                                                let gen_btn_id = ui.make_persistent_id("dwell_voice_gen_phrase_btn");
                                                let gen_btn_hit = make_widget_accessible_and_activated(ui, &gen_btn, theme.accent);
                                                let gen_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, gen_btn_id, &gen_btn);

                                                if (gen_btn_hit || gen_dwell) && !self.voice_guide_generating {
                                                    self.generate_new_voice_guide_phrase();
                                                    play_earcon(Earcon::Navigation);
                                                    ctx.request_repaint();
                                                }
                                            });
                                        });
                                        ui.add_space(1.0);
                                        egui::Frame::new()
                                            .fill(theme.modal_bg)
                                            .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                            .corner_radius(egui::CornerRadius::same(6))
                                            .inner_margin(egui::Margin::symmetric(8, 6))
                                            .show(ui, |ui| {
                                                let btn_w = 26.0;
                                                let spacing = 6.0;
                                                let text_w = (ui.available_width() - btn_w - spacing).max(60.0);

                                                ui.horizontal(|ui| {
                                                    ui.add_sized(
                                                        [text_w, 0.0],
                                                        egui::Label::new(
                                                            egui::RichText::new(&self.voice_guide_phrase)
                                                                .size(11.5)
                                                                .italics()
                                                                .color(egui::Color32::from_rgb(230, 240, 255)),
                                                        )
                                                        .wrap(),
                                                    );
                                                    let copy_btn = ui.small_button("📋").on_hover_text(t!("voice.guide_copy_tooltip"));
                                                    let copy_btn_id = ui.make_persistent_id("dwell_voice_copy_phrase_btn");
                                                    let copy_btn_hit = make_widget_accessible_and_activated(ui, &copy_btn, theme.accent);
                                                    let copy_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, copy_btn_id, &copy_btn);
                                                    if copy_btn_hit || copy_dwell {
                                                        crate::clipboard::set_clipboard_text(&self.voice_guide_phrase);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                });
                                            });

                                        ui.add_space(6.0);

                                        // Bouton d'enregistrement Click & Record
                                        ui.horizontal(|ui| {
                                            if !self.voice_is_recording_sample {
                                                if sample_exists {
                                                    // Bouton ➕ Ajouter un extrait vocal (Cumuler)
                                                    let append_btn = ui.button(
                                                        egui::RichText::new(t!("voice.btn_append_record"))
                                                            .strong()
                                                            .color(theme.accent),
                                                    ).on_hover_text(t!("voice.btn_append_record_tooltip"));
                                                    let append_btn_id = ui.make_persistent_id("dwell_voice_append_record_btn");
                                                    let append_btn_hit = make_widget_accessible_and_activated(ui, &append_btn, theme.accent);
                                                    let append_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, append_btn_id, &append_btn);

                                                    if append_btn_hit || append_dwell {
                                                        if self.is_recording {
                                                            self.stop_recording();
                                                        }
                                                        self.stop_speaking();
                                                        match crate::audio::record_voice_sample(16000) {
                                                            Ok((stop_tx, result_rx)) => {
                                                                self.voice_is_recording_sample = true;
                                                                self.voice_record_append = true;
                                                                self.voice_record_start = Some(Instant::now());
                                                                self.voice_recorder_stop_tx = Some(stop_tx);
                                                                self.voice_recorder_result_rx = Some(result_rx);
                                                                self.voice_status_feedback = Some(t!("voice.status_recording_append").to_string());
                                                                play_earcon(Earcon::MicOpen);
                                                            }
                                                            Err(err) => {
                                                                self.voice_status_feedback = Some(t!("voice.status_mic_error", err = err).to_string());
                                                                play_earcon(Earcon::Error);
                                                            }
                                                        }
                                                    }

                                                    // Bouton de réinitialisation
                                                    let reset_btn = ui.button(
                                                        egui::RichText::new(t!("voice.btn_reset_record"))
                                                            .color(egui::Color32::from_rgb(255, 140, 140)),
                                                    ).on_hover_text(t!("voice.btn_reset_record_tooltip"));
                                                    let reset_btn_id = ui.make_persistent_id("dwell_voice_reset_record_btn");
                                                    let reset_btn_hit = make_widget_accessible_and_activated(ui, &reset_btn, theme.accent);
                                                    let reset_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, reset_btn_id, &reset_btn);

                                                    if reset_btn_hit || reset_dwell {
                                                        if self.is_recording {
                                                            self.stop_recording();
                                                        }
                                                        self.stop_speaking();
                                                        match crate::audio::record_voice_sample(16000) {
                                                            Ok((stop_tx, result_rx)) => {
                                                                self.voice_is_recording_sample = true;
                                                                self.voice_record_append = false;
                                                                self.voice_record_start = Some(Instant::now());
                                                                self.voice_recorder_stop_tx = Some(stop_tx);
                                                                self.voice_recorder_result_rx = Some(result_rx);
                                                                self.voice_status_feedback = Some(t!("voice.status_recording").to_string());
                                                                play_earcon(Earcon::MicOpen);
                                                            }
                                                            Err(err) => {
                                                                self.voice_status_feedback = Some(t!("voice.status_mic_error", err = err).to_string());
                                                                play_earcon(Earcon::Error);
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    let rec_btn = ui.button(egui::RichText::new(t!("voice.btn_record")).strong().color(egui::Color32::WHITE));
                                                let rec_btn_id = ui.make_persistent_id("dwell_voice_start_record_btn");
                                                let rec_btn_hit = make_widget_accessible_and_activated(ui, &rec_btn, theme.accent);
                                                let rec_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, rec_btn_id, &rec_btn);

                                                if rec_btn_hit || rec_dwell {
                                                    if self.is_recording {
                                                        self.stop_recording();
                                                    }
                                                    self.stop_speaking();
                                                    match crate::audio::record_voice_sample(16000) {
                                                        Ok((stop_tx, result_rx)) => {
                                                            self.voice_is_recording_sample = true;
                                                            self.voice_record_append = false;
                                                            self.voice_record_start = Some(Instant::now());
                                                            self.voice_recorder_stop_tx = Some(stop_tx);
                                                            self.voice_recorder_result_rx = Some(result_rx);
                                                            self.voice_status_feedback = Some(t!("voice.status_recording").to_string());
                                                            play_earcon(Earcon::MicOpen);
                                                        }
                                                        Err(err) => {
                                                            self.voice_status_feedback = Some(t!("voice.status_mic_error", err = err).to_string());
                                                            play_earcon(Earcon::Error);
                                                        }
                                                    }
                                                }
                                                }
                                            } else {
                                                let elapsed = self.voice_record_start.map_or(0.0, |s| s.elapsed().as_secs_f32());
                                                let pulse = ((ui.input(|i| i.time) * 4.0).sin().abs() * 0.4 + 0.6) as f32;
                                                let red_dot = egui::Color32::from_rgb((255.0 * pulse) as u8, 40, 40);

                                                ui.label(egui::RichText::new("●").size(14.0).color(red_dot));
                                                let status_str = if self.voice_record_append {
                                                    let projected = total_dur + elapsed;
                                                    t!("voice.recording_cumulative", elapsed = format!("{:.1}", elapsed), total = format!("{:.1}", projected)).to_string()
                                                } else {
                                                    t!("voice.recording_in_progress", elapsed = format!("{:.1}", elapsed)).to_string()
                                                };
                                                ui.label(egui::RichText::new(status_str).size(11.5).strong().color(red_dot));

                                                let stop_rec_btn = ui.button(egui::RichText::new(t!("voice.btn_stop_record")).strong().color(egui::Color32::WHITE));
                                                let stop_rec_id = ui.make_persistent_id("dwell_voice_stop_record_btn");
                                                let stop_rec_hit = make_widget_accessible_and_activated(ui, &stop_rec_btn, theme.accent);
                                                let stop_rec_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, stop_rec_id, &stop_rec_btn);

                                                if stop_rec_hit || stop_rec_dwell || elapsed >= 15.0 {
                                                    if let Some(stop_tx) = self.voice_recorder_stop_tx.take() {
                                                        let _ = stop_tx.send(());
                                                    }
                                                    play_earcon(Earcon::MicClose);
                                                    if self.voice_record_append {
                                                        self.voice_status_feedback = Some(t!("voice.status_ingesting_append").to_string());
                                                    } else {
                                                        self.voice_status_feedback = Some(t!("voice.status_ingesting").to_string());
                                                    }
                                                }
                                                ctx.request_repaint();
                                            }

                                            // Bouton écouter l'échantillon existant
                                            if sample_exists && !self.voice_is_recording_sample {
                                                let play_sample_btn = ui.button(t!("voice.btn_listen_sample"));
                                                let play_sample_id = ui.make_persistent_id("dwell_voice_play_sample_btn");
                                                let play_sample_hit = make_widget_accessible_and_activated(ui, &play_sample_btn, theme.accent);
                                                let play_sample_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, play_sample_id, &play_sample_btn);

                                                if play_sample_hit || play_sample_dwell {
                                                    let p = if sample_path.is_file() {
                                                        sample_path
                                                    } else {
                                                        std::path::Path::new(self.voice_reference_wav_input.trim())
                                                    };
                                                    if let Ok(bytes) = std::fs::read(p) {
                                                        if let Some((mut samples, rate)) = crate::tts::decode_wav_to_samples(&bytes) {
                                                        crate::tts::normalize_audio_samples(&mut samples, 0.92);
                                                            if let Some(ref player) = self.voice_sample_player {
                                                                player.play_samples(samples, rate);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        });

                                        if sample_exists {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(t!("voice.sample_active"))
                                                        .size(10.5)
                                                        .color(egui::Color32::from_rgb(100, 225, 130)),
                                                );
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    ui.label(
                                                        egui::RichText::new(t!("voice.sample_total_duration", duration = format!("{total_dur:.1}")))
                                                            .size(11.0)
                                                            .strong()
                                                            .color(theme.accent),
                                                    );
                                                });
                                            });
                                        }

                                        // Champ de transcription de référence directement éditable
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(t!("voice.reference_transcript_label"))
                                                    .size(11.0)
                                                    .color(egui::Color32::WHITE)
                                                    .strong(),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if !self.voice_reference_text_input.trim().is_empty() {
                                                    let clear_btn = ui.small_button(t!("ui.btn_clear_short")).on_hover_text(t!("voice.clear_transcript_tooltip"));
                                                    let clear_id = ui.make_persistent_id("dwell_voice_clear_transcript");
                                                    if make_widget_accessible_and_activated(ui, &clear_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, clear_id, &clear_btn)
                                                    {
                                                        self.voice_reference_text_input.clear();
                                                        let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_TEXT", "");
                                                        std::env::set_var("VOICE_REFERENCE_TEXT", "");
                                                    }
                                                }
                                            });
                                        });
                                        ui.add_space(2.0);
                                        let ref_input_id = egui::Id::NULL.with("voice_reference_text_input");
                                        let ref_resp = render_accessible_input(
                                            ui,
                                            ref_input_id,
                                            &mut self.voice_reference_text_input,
                                            &t!("voice.reference_transcript_hint"),
                                            true,
                                            Some(ui.available_width()),
                                            Some(46.0),
                                            false,
                                            theme,
                                        );
                                        if ref_resp.changed() {
                                            let clean = self.voice_reference_text_input.trim();
                                            let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_TEXT", clean);
                                            std::env::set_var("VOICE_REFERENCE_TEXT", clean);
                                        }

                                        if let Some(ref fb) = self.voice_status_feedback {
                                            ui.add_space(4.0);
                                            ui.label(egui::RichText::new(fb).size(10.5).color(theme.accent));
                                        }

                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // Informations moteur natif et serveur optionnel
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("voice.native_engine_info")).size(10.5).color(theme.text_secondary));
                                        });
                                        render_accessible_input(
                                            ui,
                                            egui::Id::NULL.with("voice_clone_url_input"),
                                            &mut self.voice_clone_url_input,
                                            "http://127.0.0.1:8020/tts",
                                            false,
                                            Some(ui.available_width()),
                                            None,
                                            false,
                                            theme,
                                        );

                                        let enter_in_clone_fields = ctx.memory(|m| {
                                            m.has_focus(egui::Id::NULL.with("voice_clone_url_input"))
                                        }) && ctx.input(|i| {
                                            i.events.iter().any(|ev| match ev {
                                                egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                                egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                                _ => false,
                                            })
                                        });

                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let save_clone_btn = ui.button(egui::RichText::new(t!("voice.save_and_activate_btn")).strong().color(theme.accent));
                                            let save_clone_id = ui.make_persistent_id("dwell_voice_save_clone_btn");
                                            let save_btn_hit = make_widget_accessible_and_activated(ui, &save_clone_btn, theme.accent);
                                            let save_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, save_clone_id, &save_clone_btn);
                                            if save_btn_hit || save_dwell || enter_in_clone_fields {
                                                let url = self.voice_clone_url_input.trim();
                                                let wav = self.voice_reference_wav_input.trim();
                                                let text = self.voice_reference_text_input.trim();

                                                let _ = write_env_var_to_file(".env", "VOICE_CLONE_URL", url);
                                                std::env::set_var("VOICE_CLONE_URL", url);
                                                let _ = write_env_var_to_file(".env", "VOICE_CLONE_GENDER", &self.voice_clone_gender);
                                                std::env::set_var("VOICE_CLONE_GENDER", &self.voice_clone_gender);
                                                if !wav.is_empty() {
                                                    let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_WAV", wav);
                                                    std::env::set_var("VOICE_REFERENCE_WAV", wav);
                                                }
                                                if !text.is_empty() {
                                                    let _ = write_env_var_to_file(".env", "VOICE_REFERENCE_TEXT", text);
                                                    std::env::set_var("VOICE_REFERENCE_TEXT", text);
                                                }

                                                self.set_voice_gender_silent(VoiceProfile::Clone);
                                                self.voice_status_feedback = Some(t!("voice.status_saved_and_activated").to_string());
                                                play_earcon(Earcon::Success);
                                            }
                                        });
                                    });

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let close_voice_btn = ui.button(t!("ui.btn_close"));
                                    let close_voice_id = ui.make_persistent_id("dwell_close_voice_tab");
                                    let is_close_key = make_widget_accessible_and_activated(ui, &close_voice_btn, theme.accent);
                                    let is_close_dwell = apply_dwell_to_response(ui, &mut self.dwell_state, close_voice_id, &close_voice_btn);
                                    if is_close_key || is_close_dwell {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Theme => {
                                // 1. Sélection du thème et des contrastes
                                ui.label(egui::RichText::new(t!("ui.theme_profiles_label")).size(11.5).color(theme.text_secondary));
                                ui.add_space(6.0);

                                let mut current_theme = self.theme;
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(t!("ui.theme_label")).size(12.0).strong().color(egui::Color32::WHITE));
                                    egui::ComboBox::from_id_salt("settings_theme_combobox")
                                        .selected_text(localized_theme_name(current_theme))
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for &t in AppTheme::ALL {
                                                let t_colors = t.colors();
                                                ui.horizontal(|ui| {
                                                    if ui.selectable_value(&mut current_theme, t, localized_theme_name(t)).clicked() {
                                                        self.set_theme(t);
                                                    }
                                                    let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, 12.0), egui::Sense::hover());
                                                    let p = ui.painter();
                                                    p.rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(10.0, 12.0)), egui::CornerRadius::same(2), t_colors.control_bg);
                                                    p.rect_filled(egui::Rect::from_min_size(egui::pos2(rect.min.x + 11.0, rect.min.y), egui::vec2(10.0, 12.0)), egui::CornerRadius::same(2), t_colors.border);
                                                    p.rect_filled(egui::Rect::from_min_size(egui::pos2(rect.min.x + 22.0, rect.min.y), egui::vec2(10.0, 12.0)), egui::CornerRadius::same(2), t_colors.accent);
                                                    p.rect_filled(egui::Rect::from_min_size(egui::pos2(rect.min.x + 33.0, rect.min.y), egui::vec2(10.0, 12.0)), egui::CornerRadius::same(2), t_colors.text_user);
                                                });
                                            }
                                        });
                                });

                                if current_theme != self.theme {
                                    self.set_theme(current_theme);
                                }

                                ui.add_space(8.0);
                                let cur_colors = self.theme.colors();
                                egui::Frame::new()
                                    .fill(cur_colors.control_bg)
                                    .stroke(egui::Stroke::new(1.0, cur_colors.border))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(localized_theme_name(self.theme)).strong().size(12.0).color(cur_colors.accent));
                                        });
                                        ui.add_space(3.0);
                                        ui.label(egui::RichText::new(localized_theme_desc(self.theme)).size(10.5).color(cur_colors.text_secondary).italics());
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(4.0);

                                // 2. Taille de police & Facteur de zoom
                                ui.label(egui::RichText::new(t!("ui.font_size_label")).size(11.5).color(theme.text_secondary));
                                ui.add_space(6.0);
                                let mut current_zoom = self.zoom_factor;
                                let prev_zoom = current_zoom;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(egui::RichText::new(t!("ui.font_label")).size(12.0).strong().color(egui::Color32::WHITE));

                                    let btn_minus = egui::Button::new(egui::RichText::new("A −").size(13.0).strong().color(egui::Color32::WHITE)).min_size(egui::vec2(52.0, 30.0)).corner_radius(egui::CornerRadius::same(6));
                                    let resp_minus = ui.add(btn_minus).on_hover_text(t!("ui.font_minus_tooltip"));
                                    let id_minus = ui.make_persistent_id("dwell_zoom_minus");
                                    let is_minus_key = make_widget_accessible_and_activated(ui, &resp_minus, theme.accent);
                                    if apply_dwell_to_response(ui, &mut self.dwell_state, id_minus, &resp_minus) || is_minus_key {
                                        current_zoom = ((current_zoom - 0.10).max(0.70) * 100.0).round() / 100.0;
                                    }

                                    ui.add(egui::Label::new(egui::RichText::new(format!("{:.0} %", current_zoom * 100.0)).size(13.0).strong().color(theme.accent)));

                                    let btn_plus = egui::Button::new(egui::RichText::new("A +").size(13.0).strong().color(egui::Color32::WHITE)).min_size(egui::vec2(52.0, 30.0)).corner_radius(egui::CornerRadius::same(6));
                                    let resp_plus = ui.add(btn_plus).on_hover_text(t!("ui.font_plus_tooltip"));
                                    let id_plus = ui.make_persistent_id("dwell_zoom_plus");
                                    let is_plus_key = make_widget_accessible_and_activated(ui, &resp_plus, theme.accent);
                                    if apply_dwell_to_response(ui, &mut self.dwell_state, id_plus, &resp_plus) || is_plus_key {
                                        current_zoom = ((current_zoom + 0.10).min(2.50) * 100.0).round() / 100.0;
                                    }

                                    let btn_reset = egui::Button::new(egui::RichText::new("100 %").size(12.0).color(theme.text_secondary)).min_size(egui::vec2(52.0, 30.0)).corner_radius(egui::CornerRadius::same(6));
                                    let resp_reset = ui.add(btn_reset).on_hover_text(t!("ui.font_reset_tooltip"));
                                    let id_reset = ui.make_persistent_id("dwell_zoom_reset");
                                    let is_reset_key = make_widget_accessible_and_activated(ui, &resp_reset, theme.accent);
                                    if apply_dwell_to_response(ui, &mut self.dwell_state, id_reset, &resp_reset) || is_reset_key {
                                        current_zoom = 1.0;
                                    }
                                });
                                if (current_zoom - prev_zoom).abs() > 0.001 {
                                    self.set_zoom_factor(current_zoom);
                                    ctx.set_zoom_factor(self.zoom_factor);
                                }

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let close_theme_btn = ui.button(t!("ui.btn_close"));
                                    let close_theme_id = ui.make_persistent_id("dwell_close_theme_tab");
                                    if make_widget_accessible_and_activated(ui, &close_theme_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_theme_id, &close_theme_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Language => {
                                ui.label(egui::RichText::new(t!("ui.language_heading")).size(11.5).color(theme.text_secondary));
                                ui.add_space(6.0);

                                let mut selected_lang = self.app_language.clone();
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                    let options = [
                                        ("auto", "🌐 Système (Auto)"),
                                        ("fr", "🇫🇷 Français"),
                                        ("en", "🇬🇧 English"),
                                        ("de", "🇩🇪 Deutsch"),
                                        ("es", "🇪🇸 Español"),
                                        ("it", "🇮🇹 Italiano"),
                                        ("pt", "🇵🇹 Português"),
                                        ("ru", "🇷🇺 Русский"),
                                        ("ja", "🇯🇵 日本語"),
                                        ("zh", "🇨🇳 中文"),
                                    ];

                                    for (code, label) in options {
                                        let is_selected = selected_lang == code;
                                        let btn = ui.selectable_label(is_selected, label);
                                        let btn_id = ui.make_persistent_id(format!("dwell_lang_{code}"));
                                        let is_lang_key = make_widget_accessible_and_activated(ui, &btn, theme.accent);
                                        if apply_dwell_to_response(ui, &mut self.dwell_state, btn_id, &btn) || is_lang_key {
                                            selected_lang = code.to_string();
                                        }
                                    }
                                });
                                if selected_lang != self.app_language {
                                    self.set_app_language(&selected_lang);
                                    ctx.request_repaint();
                                }

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                ui.horizontal(|ui| {
                                    let close_lang_btn = ui.button(t!("ui.btn_close"));
                                    let close_lang_id = ui.make_persistent_id("dwell_close_lang_tab");
                                    if make_widget_accessible_and_activated(ui, &close_lang_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_lang_id, &close_lang_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Macros => {
                                ui.label(egui::RichText::new(t!("ui.macros_description")).size(11.5).color(theme.text_secondary));
                                ui.add_space(6.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(t!("ui.macros_new_header")).size(11.0).color(theme.accent).strong());
                                        ui.add_space(3.0);

                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("ui.macros_shortcut_label")).size(11.0).color(egui::Color32::WHITE));
                                            let sc_hint = t!("ui.macros_shortcut_hint").to_string();
                                            render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("macro_shortcut_input"),
                                                &mut self.macro_shortcut_input,
                                                &sc_hint,
                                                false,
                                                Some(120.0),
                                                None,
                                                false,
                                                theme,
                                            );
                                        });
                                        ui.add_space(3.0);

                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("ui.macros_text_label")).size(11.0).color(egui::Color32::WHITE));
                                            let tx_hint = t!("ui.macros_text_hint").to_string();
                                            render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("macro_text_input"),
                                                &mut self.macro_text_input,
                                                &tx_hint,
                                                false,
                                                Some(260.0),
                                                None,
                                                false,
                                                theme,
                                            );
                                        });
                                        ui.add_space(4.0);

                                        if let Some(ref err) = self.macro_error {
                                            ui.label(egui::RichText::new(err).color(egui::Color32::from_rgb(255, 110, 110)).size(10.5));
                                            ui.add_space(2.0);
                                        }

                                        let enter_in_macro_input = ctx.memory(|m| {
                                            m.has_focus(egui::Id::NULL.with("macro_shortcut_input"))
                                                || m.has_focus(egui::Id::NULL.with("macro_text_input"))
                                        }) && ctx.input(|i| {
                                            i.events.iter().any(|ev| match ev {
                                                egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                                egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                                _ => false,
                                            })
                                        });

                                        ui.horizontal(|ui| {
                                            let add_btn = ui.button(egui::RichText::new(t!("ui.macros_add_btn")).strong().color(theme.accent));
                                            let add_btn_id = ui.make_persistent_id("dwell_macros_add_btn");
                                            let add_btn_hit = make_widget_accessible_and_activated(ui, &add_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, add_btn_id, &add_btn);
                                            if add_btn_hit || enter_in_macro_input {
                                                let sc = self.macro_shortcut_input.trim().to_string();
                                                let tx = self.macro_text_input.trim().to_string();
                                                if sc.is_empty() {
                                                    self.macro_error = Some(t!("ui.macros_error_empty_shortcut").to_string());
                                                } else if tx.is_empty() {
                                                    self.macro_error = Some(t!("ui.macros_error_empty_text").to_string());
                                                } else {
                                                    self.macros.retain(|(k, _)| !k.eq_ignore_ascii_case(&sc));
                                                    self.macros.push((sc, tx));
                                                    let _ = save_macros(&self.macros);
                                                    self.macro_shortcut_input.clear();
                                                    self.macro_text_input.clear();
                                                    self.macro_error = None;
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                ui.label(egui::RichText::new(t!("ui.macros_active_title", count = self.macros.len()).to_string()).size(11.5).strong().color(egui::Color32::WHITE));
                                ui.add_space(4.0);

                                let mut to_remove = None;
                                egui::ScrollArea::vertical().max_height(140.0).auto_shrink([false, false]).show(ui, |ui| {
                                    if self.macros.is_empty() {
                                        ui.label(egui::RichText::new(t!("ui.macros_none")).size(11.0).italics().color(theme.text_secondary));
                                    } else {
                                        for (idx, (sc, tx)) in self.macros.iter().enumerate() {
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(format!("⚡ {}", sc)).size(11.0).color(theme.accent).strong());
                                                ui.label(egui::RichText::new("➔").size(10.0).color(theme.text_secondary));
                                                let preview = if tx.len() > 38 { format!("{}...", &tx[..35]) } else { tx.clone() };
                                                ui.label(egui::RichText::new(preview).size(11.0).color(egui::Color32::WHITE)).on_hover_text(tx);
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    let del_macro_btn = ui.small_button("🗑").on_hover_text(t!("ui.macros_delete_tooltip"));
                                                    let del_macro_id = ui.make_persistent_id(format!("dwell_del_macro_{idx}"));
                                                    if make_widget_accessible_and_activated(ui, &del_macro_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, del_macro_id, &del_macro_btn)
                                                    {
                                                        to_remove = Some(idx);
                                                    }
                                                });
                                            });
                                            ui.add_space(2.0);
                                        }
                                    }
                                });

                                if let Some(idx) = to_remove {
                                    self.macros.remove(idx);
                                    let _ = save_macros(&self.macros);
                                    play_earcon(Earcon::Success);
                                }

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let close_macros_btn = ui.button(t!("ui.btn_close"));
                                    let close_macros_id = ui.make_persistent_id("dwell_close_macros_tab");
                                    if make_widget_accessible_and_activated(ui, &close_macros_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_macros_id, &close_macros_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Devices => {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(t!("ui.devices_tab_desc")).size(11.5).color(theme.text_secondary));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let ref_btn = ui.button(t!("ui.devices_refresh_btn")).on_hover_text(t!("ui.devices_refresh_btn"));
                                        let ref_btn_id = ui.make_persistent_id("dwell_devices_refresh_btn");
                                        if make_widget_accessible_and_activated(ui, &ref_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, ref_btn_id, &ref_btn)
                                        {
                                            self.refresh_devices();
                                            play_earcon(Earcon::Success);
                                        }
                                    });
                                });
                                ui.add_space(6.0);
                                ui.label(egui::RichText::new(t!("ui.devices_mic_header")).size(12.0).color(egui::Color32::WHITE).strong());
                                ui.add_space(2.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let default_mic_name = crate::devices::get_default_microphone().unwrap_or_else(|| t!("ui.devices_default_mic").to_string());
                                        let is_auto = self.selected_microphone == "auto" || self.selected_microphone.is_empty();
                                        let auto_label = t!("ui.devices_mic_auto_prefix", name = default_mic_name).to_string();
                                        let mut current_selection = if is_auto { "auto".to_string() } else { self.selected_microphone.clone() };
                                        let mut changed = false;

                                        egui::ComboBox::from_id_salt("mic_select_combobox")
                                            .selected_text(if is_auto { &auto_label } else { &self.selected_microphone })
                                            .width(ui.available_width().max(240.0))
                                            .show_ui(ui, |ui| {
                                                if ui.selectable_value(&mut current_selection, "auto".to_string(), &auto_label).clicked() {
                                                    changed = true;
                                                }
                                                ui.separator();
                                                for mic in &self.detected_microphones {
                                                    let is_system_default = Some(mic) == crate::devices::get_default_microphone().as_ref();
                                                    let display_text = if is_system_default { format!("🎙️ {mic} ★") } else { format!("🎙️ {mic}") };
                                                    if ui.selectable_value(&mut current_selection, mic.clone(), display_text).clicked() {
                                                        changed = true;
                                                    }
                                                }
                                            });

                                        if changed {
                                            self.selected_microphone = current_selection.clone();
                                            let _ = crate::devices::set_active_microphone(&current_selection);
                                            play_earcon(Earcon::Success);
                                        }
                                    });

                                ui.add_space(10.0);
                                ui.label(egui::RichText::new(t!("ui.devices_pointing_header")).size(12.0).color(egui::Color32::WHITE).strong());
                                ui.add_space(2.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        if self.detected_pointing_devices.is_empty() {
                                            ui.label(egui::RichText::new(t!("ui.devices_pointing_none")).size(11.0).color(theme.text_secondary).italics());
                                        } else {
                                            for (idx, dev) in self.detected_pointing_devices.iter().enumerate() {
                                                let icon = if dev.kind.contains("Trackball") { "🔴" } else if dev.kind.contains("Tactile") || dev.kind.contains("Touchpad") { "👆" } else if dev.kind.contains("Stylet") || dev.kind.contains("Tablette") { "🖊️" } else { "🖱️" };
                                                ui.horizontal(|ui| {
                                                    ui.label(egui::RichText::new(icon).size(13.0));
                                                    ui.vertical(|ui| {
                                                        ui.label(egui::RichText::new(&dev.name).size(11.5).color(theme.accent).strong());
                                                        ui.label(egui::RichText::new(format!("{} — {}", dev.kind, dev.details)).size(10.0).color(theme.text_secondary));
                                                    });
                                                });
                                                if idx + 1 < self.detected_pointing_devices.len() {
                                                    ui.add_space(2.0);
                                                    ui.separator();
                                                    ui.add_space(2.0);
                                                }
                                            }
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // Contrôle par le regard (Eye-Tracking webcam sans matériel)
                                ui.label(
                                    egui::RichText::new(t!("eyetracking.title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        // Sélecteur de source de tracking (Webcam vs Hardware)
                                        let cur_source = crate::eyetracking::get_eye_tracker_source();
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("eyetracking.source_header")).size(11.0).color(egui::Color32::WHITE).strong());
                                        });
                                        ui.add_space(2.0);
                                        ui.horizontal_wrapped(|ui| {
                                            let is_webcam = cur_source == crate::eyetracking::EyeTrackerSource::WebcamNeural;
                                            let btn_wc = ui.selectable_label(is_webcam, t!("eyetracking.source_webcam"));
                                            let wc_id = ui.make_persistent_id("dwell_eye_source_webcam");
                                            if (btn_wc.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, wc_id, &btn_wc)) && !is_webcam {
                                                crate::eyetracking::set_eye_tracker_source(crate::eyetracking::EyeTrackerSource::WebcamNeural);
                                                play_earcon(Earcon::Success);
                                            }
                                            let is_opengaze = cur_source == crate::eyetracking::EyeTrackerSource::OpenGazeTcp;
                                            let btn_og = ui.selectable_label(is_opengaze, t!("eyetracking.source_opengaze"));
                                            let og_id = ui.make_persistent_id("dwell_eye_source_opengaze");
                                            if (btn_og.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, og_id, &btn_og)) && !is_opengaze {
                                                crate::eyetracking::set_eye_tracker_source(crate::eyetracking::EyeTrackerSource::OpenGazeTcp);
                                                play_earcon(Earcon::Success);
                                            }
                                            let is_opentrack = cur_source == crate::eyetracking::EyeTrackerSource::OpenTrackUdp;
                                            let btn_ot = ui.selectable_label(is_opentrack, t!("eyetracking.source_opentrack"));
                                            let ot_id = ui.make_persistent_id("dwell_eye_source_opentrack");
                                            if (btn_ot.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, ot_id, &btn_ot)) && !is_opentrack {
                                                crate::eyetracking::set_eye_tracker_source(crate::eyetracking::EyeTrackerSource::OpenTrackUdp);
                                                play_earcon(Earcon::Success);
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        let mut eye_on = crate::eyetracking::is_eye_tracking_enabled();
                                        if ui.checkbox(&mut eye_on, t!("eyetracking.enable_checkbox")).changed() {
                                            crate::eyetracking::set_eye_tracking_enabled(eye_on);
                                            play_earcon(Earcon::Success);
                                        }
                                        ui.add_space(3.0);

                                        let mut auto_calib_on = crate::eyetracking::is_auto_calibration_enabled();
                                        let auto_calib_label = t!("eyetracking.auto_calib_checkbox").to_string();
                                        let auto_calib_tooltip = t!("eyetracking.auto_calib_tooltip").to_string();
                                        if ui.checkbox(&mut auto_calib_on, auto_calib_label).on_hover_text(auto_calib_tooltip).changed() {
                                            crate::eyetracking::set_auto_calibration_enabled(auto_calib_on);
                                            play_earcon(Earcon::Success);
                                        }
                                        ui.add_space(3.0);

                                        // Réglage fin du Pitch caméra / hauteur du regard
                                        let current_pitch = crate::eyetracking::get_camera_pitch_offset();
                                        let mut pitch_val = current_pitch;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("eyetracking.pitch_label")).size(11.0).color(theme.text_secondary));
                                            let btn_minus = ui.small_button("➖").on_hover_text(t!("eyetracking.pitch_minus_tooltip"));
                                            let minus_id = ui.make_persistent_id("dwell_pitch_minus");
                                            if btn_minus.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, minus_id, &btn_minus) {
                                                crate::eyetracking::set_camera_pitch_offset(current_pitch - 1.0);
                                            }
                                            let slider = egui::Slider::new(&mut pitch_val, -60.0..=30.0)
                                                .step_by(0.5)
                                                .suffix("°")
                                                .show_value(true);
                                            if ui.add(slider).on_hover_text(t!("eyetracking.pitch_slider_tooltip")).changed() {
                                                crate::eyetracking::set_camera_pitch_offset(pitch_val);
                                            }
                                            let btn_plus = ui.small_button("➕").on_hover_text(t!("eyetracking.pitch_plus_tooltip"));
                                            let plus_id = ui.make_persistent_id("dwell_pitch_plus");
                                            if btn_plus.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, plus_id, &btn_plus) {
                                                crate::eyetracking::set_camera_pitch_offset(current_pitch + 1.0);
                                            }
                                            let btn_tare = ui.small_button(t!("eyetracking.pitch_tare_btn")).on_hover_text(t!("eyetracking.pitch_tare_tooltip"));
                                            let tare_id = ui.make_persistent_id("dwell_pitch_tare");
                                            if btn_tare.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, tare_id, &btn_tare) {
                                                crate::eyetracking::tare_camera_pitch_to_current_gaze();
                                            }
                                        });
                                        ui.add_space(3.0);

                                        ui.horizontal(|ui| {
                                            let mut inv_x = crate::eyetracking::is_eye_invert_x();
                                            if ui.checkbox(&mut inv_x, t!("eyetracking.invert_x")).on_hover_text(t!("eyetracking.invert_x_tooltip")).changed() {
                                                crate::eyetracking::set_eye_invert_x(inv_x);
                                            }
                                            let mut inv_y = crate::eyetracking::is_eye_invert_y();
                                            if ui.checkbox(&mut inv_y, t!("eyetracking.invert_y")).on_hover_text(t!("eyetracking.invert_y_tooltip")).changed() {
                                                crate::eyetracking::set_eye_invert_y(inv_y);
                                            }
                                        });
                                        ui.add_space(3.0);

                                        // Sensibilité d'échelle du regard
                                        let mut sens = crate::eyetracking::get_eye_tracking_sensitivity();
                                        let prev_sens = sens;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("eyetracking.sensitivity_label")).size(11.0).color(theme.text_secondary));
                                            let slider = egui::Slider::new(&mut sens, 0.20..=2.00)
                                                .step_by(0.05)
                                                .custom_formatter(|v, _| format!("{:.2}x", v));
                                            ui.add(slider).on_hover_text(t!("eyetracking.sensitivity_tooltip"));
                                            let btn_reset_sens = ui.small_button("0.75").on_hover_text(t!("eyetracking.sensitivity_reset_tooltip"));
                                            let reset_sens_id = ui.make_persistent_id("dwell_eye_reset_sens");
                                            if btn_reset_sens.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, reset_sens_id, &btn_reset_sens) {
                                                sens = 0.75;
                                            }
                                        });
                                        if (sens - prev_sens).abs() > 0.001 {
                                            crate::eyetracking::set_eye_tracking_sensitivity(sens);
                                            self.eye_tracker.sensitivity = sens;
                                        }
                                        ui.add_space(3.0);

                                        let mut snapping_on = crate::eyetracking::is_eye_snapping_enabled();
                                        if ui.checkbox(&mut snapping_on, t!("eyetracking.snapping_checkbox")).changed() {
                                            crate::eyetracking::set_eye_snapping_enabled(snapping_on);
                                            self.eye_tracker.snapping_enabled = snapping_on;
                                            play_earcon(Earcon::Success);
                                        }
                                        ui.add_space(3.0);

                                        if snapping_on {
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("eyetracking.snap_radius_label")).size(11.0).color(theme.text_secondary));
                                                let slider = egui::Slider::new(&mut self.eye_tracker.snap_radius, 40.0..=220.0)
                                                    .suffix(" px")
                                                    .step_by(5.0);
                                                if ui.add(slider).on_hover_text(t!("eyetracking.snap_radius_tooltip")).changed() {
                                                    let val_str = format!("{:.0}", self.eye_tracker.snap_radius);
                                                    let _ = write_env_var_to_file(".env", "EYE_SNAP_RADIUS", &val_str);
                                                    std::env::set_var("EYE_SNAP_RADIUS", &val_str);
                                                }
                                            });
                                            ui.add_space(3.0);
                                        }
                                        ui.add_space(3.0);

                                        let mut debounce_ms = self.eye_tracker.mouse_override_debounce.as_millis() as u64;
                                        let prev_ms = debounce_ms;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("eyetracking.mouse_debounce_label")).size(11.0).color(theme.text_secondary));
                                            let slider = egui::Slider::new(&mut debounce_ms, 500..=5000)
                                                .suffix(" ms")
                                                .step_by(250.0);
                                            ui.add(slider).on_hover_text(t!("eyetracking.mouse_debounce_tooltip"));
                                        });
                                        if debounce_ms != prev_ms {
                                            self.eye_tracker.mouse_override_debounce = Duration::from_millis(debounce_ms);
                                            let val_str = debounce_ms.to_string();
                                            let _ = write_env_var_to_file(".env", "EYE_MOUSE_DEBOUNCE_MS", &val_str);
                                            std::env::set_var("EYE_MOUSE_DEBOUNCE_MS", &val_str);
                                        }
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new(t!("eyetracking.escape_tip")).size(10.0).italics().color(theme.text_secondary));
                                        ui.add_space(3.0);

                                        // Statut de la calibration persistée
                                        let is_trained = self.eye_tracker.model.is_trained;
                                        ui.horizontal(|ui| {
                                            if is_trained {
                                                let rms = self.eye_tracker.model.rms_error_px;
                                                let prec = (100.0 - (rms / 250.0 * 100.0)).clamp(10.0, 99.0);
                                                let calib_str = t!("eyetracking.calibrated_status", precision = format!("{:.0}", prec), rms = format!("{:.1}", rms)).to_string();
                                                ui.label(egui::RichText::new(calib_str).size(11.0).color(egui::Color32::from_rgb(0, 230, 118)).strong());
                                                let btn_del_cal = ui.small_button("🗑").on_hover_text(t!("eyetracking.delete_calib_tooltip"));
                                                let del_cal_id = ui.make_persistent_id("dwell_eye_del_calib");
                                                if btn_del_cal.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, del_cal_id, &btn_del_cal) {
                                                    self.eye_tracker.reset_calibration();
                                                }
                                            } else {
                                                ui.label(egui::RichText::new(t!("eyetracking.uncalibrated_status")).size(11.0).color(theme.text_secondary));
                                            }
                                        });
                                        ui.add_space(4.0);

                                        let cam_active = crate::eyetracking::is_camera_active();
                                        let cam_name = crate::eyetracking::get_camera_device_name();
                                        ui.horizontal(|ui| {
                                            if cam_active {
                                                let display = if !cam_name.is_empty() { cam_name } else { t!("eyetracking.camera_default_name").to_string() };
                                                let active_cam_str = t!("eyetracking.camera_active", name = display).to_string();
                                                ui.label(egui::RichText::new(active_cam_str).size(11.0).color(egui::Color32::from_rgb(0, 230, 118)).strong());
                                            } else {
                                                ui.label(egui::RichText::new(t!("eyetracking.camera_idle")).size(11.0).color(theme.text_secondary));
                                            }
                                        });

                                        if let Some(measurement) = crate::eyetracking::get_latest_raw_gaze() {
                                            ui.add_space(2.0);
                                            let iris_str = t!(
                                                "eyetracking.iris_detected",
                                                x = format!("{:+.2}", measurement.eye_x),
                                                y = format!("{:+.2}", measurement.eye_y),
                                                yaw = format!("{:+.2}", measurement.head_yaw)
                                            ).to_string();
                                            ui.label(
                                                egui::RichText::new(iris_str)
                                                .size(10.5)
                                                .color(theme.accent),
                                            );
                                        }

                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new(t!("eyetracking.tech_description"))
                                                .size(10.5)
                                                .color(theme.text_secondary),
                                        );
                                        ui.add_space(6.0);

                                        let is_installed = crate::eyetracking::is_eyetracking_model_installed();
                                        let eye_dl = self.active_downloads.iter().find(|dl| dl.label.contains("Eye-Tracking") || dl.label.contains("Iris"));

                                        if let Some(dl) = eye_dl {
                                            let prog_str = t!(
                                                "eyetracking.model_downloading",
                                                percent = format!("{:.1}", dl.percent),
                                                downloaded = format!("{:.1}", dl.downloaded_mb),
                                                total = format!("{:.1}", dl.total_mb),
                                                speed = format!("{:.1}", dl.speed_mb_s)
                                            ).to_string();
                                            ui.add(egui::ProgressBar::new(dl.percent / 100.0).text(prog_str).animate(true));
                                        } else if is_installed {
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("eyetracking.model_installed")).size(11.0).color(egui::Color32::from_rgb(100, 225, 130)).strong());
                                                let btn_del_model = ui.small_button("🗑").on_hover_text(t!("eyetracking.model_delete_tooltip"));
                                                let del_model_id = ui.make_persistent_id("dwell_eye_del_model");
                                                if btn_del_model.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, del_model_id, &btn_del_model) {
                                                    let _ = crate::eyetracking::delete_eyetracking_model();
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        } else {
                                            ui.horizontal(|ui| {
                                                let event_tx_clone = self.event_sender.clone();
                                                let btn_dl_model = ui.button(egui::RichText::new(format!("📥 {}", t!("eyetracking.download_model_btn"))).strong().color(theme.accent)).on_hover_text(t!("eyetracking.download_model_tooltip"));
                                                let dl_model_id = ui.make_persistent_id("dwell_eye_dl_model");
                                                if btn_dl_model.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, dl_model_id, &btn_dl_model) {
                                                    std::thread::spawn(move || {
                                                        let _ = crate::eyetracking::ensure_eyetracking_model_downloaded(&event_tx_clone);
                                                    });
                                                    play_earcon(Earcon::Navigation);
                                                }
                                            });
                                            ui.add_space(2.0);
                                            ui.horizontal(|ui| {
                                                let eye_url = "https://github.com/google/mediapipe/raw/master/mediapipe/modules/face_landmark/face_landmark_front_cpu.tflite";
                                                ui.label(egui::RichText::new("🔗 Lien direct :").size(10.0).color(theme.text_secondary));
                                                let link_lbl = ui.add(egui::Label::new(egui::RichText::new("face_landmark_front_cpu.tflite").size(10.0).color(theme.accent).underline()).sense(egui::Sense::click()));
                                                if link_lbl.on_hover_text(format!("{eye_url}\n(Cliquer pour copier l'URL)")).clicked() {
                                                    crate::clipboard::set_clipboard_text(eye_url);
                                                    play_earcon(Earcon::Success);
                                                }
                                                let copy_btn = ui.small_button("📋").on_hover_text("Copier l'URL de téléchargement");
                                                let copy_id = ui.make_persistent_id("dwell_copy_eye_url");
                                                if make_widget_accessible_and_activated(ui, &copy_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, copy_id, &copy_btn)
                                                {
                                                    crate::clipboard::set_clipboard_text(eye_url);
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // Section Passerelle Contacteur Déporté (BLE / Wi-Fi / Smartphone / ESP32)
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(0, 230, 118)))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let companion_url = crate::keyboard_hook::get_local_companion_url();
                                        let is_running = crate::keyboard_hook::is_companion_server_running();
                                        let clients = crate::keyboard_hook::COMPANION_CLIENTS_COUNT.load(Ordering::Relaxed);

                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.companion_header")).size(12.0).color(egui::Color32::from_rgb(0, 230, 118)).strong());
                                            let status_str = if is_running && clients > 0 {
                                                t!("keybindings.companion_connected", count = clients, plural = if clients > 1 { "s" } else { "" }).to_string()
                                            } else if is_running {
                                                t!("keybindings.companion_listening").to_string()
                                            } else {
                                                t!("keybindings.companion_idle").to_string()
                                            };
                                            let status_col = if is_running { egui::Color32::from_rgb(0, 230, 118) } else { theme.text_secondary };
                                            ui.label(egui::RichText::new(status_str).size(10.5).color(status_col));
                                        });
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new(t!("keybindings.companion_desc")).size(10.5).color(theme.text_secondary));
                                        ui.add_space(4.0);

                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            ui.label(egui::RichText::new(t!("keybindings.companion_link")).size(11.0).color(Color32::WHITE).strong());
                                            ui.label(egui::RichText::new(&companion_url).size(11.5).color(theme.accent).underline());

                                            let copy_btn = ui.small_button(t!("keybindings.companion_copy")).on_hover_text(t!("keybindings.companion_copy_tooltip"));
                                            let copy_id = ui.make_persistent_id("dwell_copy_companion_url");
                                            if make_widget_accessible_and_activated(ui, &copy_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, copy_id, &copy_btn)
                                            {
                                                crate::clipboard::set_clipboard_text(&companion_url);
                                                play_earcon(Earcon::Success);
                                            }
                                            let open_btn = ui.small_button(t!("keybindings.companion_open")).on_hover_text(t!("keybindings.companion_open_tooltip"));
                                            let open_id = ui.make_persistent_id("dwell_open_companion_url");
                                            if make_widget_accessible_and_activated(ui, &open_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, open_id, &open_btn)
                                            {
                                                crate::automation::open_browser_smart(&companion_url);
                                            }
                                        });

                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            ui.label(egui::RichText::new(t!("keybindings.companion_udp_port", port = crate::keyboard_hook::COMPANION_UDP_PORT).to_string()).size(10.5).color(theme.text_secondary));
                                            let test_switch_btn = ui.small_button(t!("keybindings.companion_test_btn"));
                                            let test_sw_id = ui.make_persistent_id("dwell_test_switch_companion");
                                            if make_widget_accessible_and_activated(ui, &test_switch_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, test_sw_id, &test_switch_btn)
                                            {
                                                crate::keyboard_hook::inject_switch_event(crate::types::SwitchKeyEvent::Select);
                                                play_earcon(Earcon::Success);
                                            }
                                        });

                                        if let Ok(last_ev) = crate::keyboard_hook::LAST_COMPANION_EVENT.lock() {
                                            if let Some((ref name, ref time)) = *last_ev {
                                                let elapsed = time.elapsed().as_secs();
                                                if elapsed < 15 {
                                                    ui.add_space(2.0);
                                                    ui.label(egui::RichText::new(t!("keybindings.companion_last_signal", name = name, elapsed = elapsed).to_string()).size(10.5).color(egui::Color32::from_rgb(255, 214, 0)));
                                                }
                                            }
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // Section BCI / EEG / EMG via Lab Streaming Layer (LSL)
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(180, 70, 240)))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let is_connected = crate::keyboard_hook::is_bci_lsl_connected();
                                        let packets = crate::keyboard_hook::BCI_LSL_PACKETS_COUNT.load(Ordering::Relaxed);
                                        let port = crate::keyboard_hook::get_bci_lsl_port();

                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.bci_header")).size(12.0).color(egui::Color32::from_rgb(205, 95, 255)).strong());
                                            let status_str = if is_connected {
                                                t!("keybindings.bci_connected", count = packets).to_string()
                                            } else {
                                                t!("keybindings.bci_listening", port = port).to_string()
                                            };
                                            let status_col = if is_connected { egui::Color32::from_rgb(0, 230, 118) } else { theme.text_secondary };
                                            ui.label(egui::RichText::new(status_str).size(10.5).color(status_col));
                                        });
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new(t!("keybindings.bci_desc")).size(10.5).color(theme.text_secondary));
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new(t!("keybindings.bci_iir_filter_info")).size(10.0).color(egui::Color32::from_rgb(0, 230, 118)));
                                        ui.add_space(6.0);

                                        // 1. Ajustement du nombre de canaux actifs
                                        let mut channel_count = crate::keyboard_hook::get_bci_channel_count();
                                        let prev_channel_count = channel_count;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.bci_active_channels")).size(11.0).color(Color32::WHITE));
                                            let channels_suffix = t!("keybindings.bci_channels_suffix").to_string();
                                            let slider = egui::Slider::new(&mut channel_count, 1..=crate::keyboard_hook::MAX_BCI_CHANNELS)
                                                .suffix(channels_suffix)
                                                .step_by(1.0);
                                            ui.add(slider).on_hover_text(t!("keybindings.bci_channels_tooltip"));
                                        });
                                        if channel_count != prev_channel_count {
                                            crate::keyboard_hook::set_bci_channel_count(channel_count);
                                        }

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // 2. Routage individuel par canal
                                        ui.label(egui::RichText::new(t!("keybindings.bci_routing_title")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);

                                        const BCI_AVAILABLE_ACTIONS: [Option<crate::types::SwitchKeyEvent>; 15] = [
                                            None,
                                            Some(crate::types::SwitchKeyEvent::Select),
                                            Some(crate::types::SwitchKeyEvent::Next),
                                            Some(crate::types::SwitchKeyEvent::Prev),
                                            Some(crate::types::SwitchKeyEvent::Back),
                                            Some(crate::types::SwitchKeyEvent::Escape),
                                            Some(crate::types::SwitchKeyEvent::GazeClick),
                                            Some(crate::types::SwitchKeyEvent::ScrollDown),
                                            Some(crate::types::SwitchKeyEvent::ScrollUp),
                                            Some(crate::types::SwitchKeyEvent::Scroll),
                                            Some(crate::types::SwitchKeyEvent::ToggleSwitch),
                                            Some(crate::types::SwitchKeyEvent::ToggleDictation),
                                            Some(crate::types::SwitchKeyEvent::ToggleVoice),
                                            Some(crate::types::SwitchKeyEvent::Clear),
                                            Some(crate::types::SwitchKeyEvent::StopSpeech),
                                        ];

                                        let get_bci_action_label = |act: Option<crate::types::SwitchKeyEvent>| -> String {
                                            match act {
                                                None => t!("keybindings.bci_action_disabled").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Select) => t!("keybindings.bci_action_select").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Next) => t!("keybindings.bci_action_next").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Prev) => t!("keybindings.bci_action_prev").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Back) => t!("keybindings.bci_action_back").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Escape) => t!("keybindings.bci_action_escape").to_string(),
                                                Some(crate::types::SwitchKeyEvent::GazeClick) => t!("keybindings.bci_action_gaze_click").to_string(),
                                                Some(crate::types::SwitchKeyEvent::ScrollDown) => t!("keybindings.bci_action_scroll_down").to_string(),
                                                Some(crate::types::SwitchKeyEvent::ScrollUp) => t!("keybindings.bci_action_scroll_up").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Scroll) => t!("keybindings.bci_action_scroll").to_string(),
                                                Some(crate::types::SwitchKeyEvent::ToggleSwitch) => t!("keybindings.bci_action_toggle_switch").to_string(),
                                                Some(crate::types::SwitchKeyEvent::ToggleDictation) => t!("keybindings.bci_action_toggle_dictation").to_string(),
                                                Some(crate::types::SwitchKeyEvent::ToggleVoice) => t!("keybindings.bci_action_toggle_voice").to_string(),
                                                Some(crate::types::SwitchKeyEvent::Clear) => t!("keybindings.bci_action_clear").to_string(),
                                                Some(crate::types::SwitchKeyEvent::StopSpeech) => t!("keybindings.bci_action_stop_speech").to_string(),
                                            }
                                        };

                                        for ch in 0..channel_count {
                                            let cur_type = crate::keyboard_hook::get_bci_channel_type(ch);
                                            let cur_action = crate::keyboard_hook::get_bci_channel_action(ch);

                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("keybindings.bci_channel_num", num = ch + 1)).size(10.5).strong().color(theme.accent));

                                                let type_label = match cur_type {
                                                    crate::keyboard_hook::BciSignalType::Emg => t!("keybindings.bci_type_emg").to_string(),
                                                    crate::keyboard_hook::BciSignalType::EogBlink => t!("keybindings.bci_type_eog").to_string(),
                                                };
                                                egui::ComboBox::from_id_salt(format!("combo_bci_ch_{ch}_type"))
                                                    .selected_text(&type_label)
                                                    .width(85.0)
                                                    .show_ui(ui, |ui| {
                                                        if ui.selectable_label(cur_type == crate::keyboard_hook::BciSignalType::Emg, t!("keybindings.bci_type_emg_full")).clicked() {
                                                            crate::keyboard_hook::set_bci_channel_type(ch, crate::keyboard_hook::BciSignalType::Emg);
                                                        }
                                                        if ui.selectable_label(cur_type == crate::keyboard_hook::BciSignalType::EogBlink, t!("keybindings.bci_type_eog_full")).clicked() {
                                                            crate::keyboard_hook::set_bci_channel_type(ch, crate::keyboard_hook::BciSignalType::EogBlink);
                                                        }
                                                    });

                                                let action_label = get_bci_action_label(cur_action);
                                                egui::ComboBox::from_id_salt(format!("combo_bci_ch_{ch}_action"))
                                                    .selected_text(&action_label)
                                                    .width(135.0)
                                                    .show_ui(ui, |ui| {
                                                        for &act in &BCI_AVAILABLE_ACTIONS {
                                                            let label = get_bci_action_label(act);
                                                            if ui.selectable_label(cur_action == act, &label).clicked() {
                                                                crate::keyboard_hook::set_bci_channel_action(ch, act);
                                                            }
                                                        }
                                                    });
                                            });
                                            ui.add_space(2.0);
                                        }

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // 3. Seuil de sensibilité EMG
                                        let mut emg_th = crate::keyboard_hook::get_bci_emg_threshold();
                                        let prev_th = emg_th;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.bci_emg_threshold")).size(11.0).color(Color32::WHITE));
                                            let slider = egui::Slider::new(&mut emg_th, 0.010..=0.200)
                                                .step_by(0.005)
                                                .custom_formatter(|v, _| format!("{:.3} RMS", v));
                                            ui.add(slider).on_hover_text(t!("keybindings.bci_emg_threshold_tooltip"));
                                            let def_emg_btn = ui.small_button(t!("keybindings.bci_emg_default"));
                                            let def_emg_id = ui.make_persistent_id("dwell_default_bci_emg_th");
                                            if def_emg_btn.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, def_emg_id, &def_emg_btn) {
                                                emg_th = 0.065;
                                            }
                                        });
                                        if (emg_th - prev_th).abs() > 0.001 {
                                            crate::keyboard_hook::set_bci_emg_threshold(emg_th);
                                        }

                                        ui.add_space(4.0);

                                        // 4. Seuil et calibration temporelle EOG
                                        let mut blink_th = crate::keyboard_hook::get_bci_blink_threshold();
                                        let prev_blink_th = blink_th;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.bci_eog_threshold")).size(11.0).color(Color32::WHITE));
                                            let slider = egui::Slider::new(&mut blink_th, 0.010..=0.400)
                                                .step_by(0.005)
                                                .custom_formatter(|v, _| format!("{:.3}", v));
                                            ui.add(slider).on_hover_text(t!("keybindings.bci_eog_threshold_tooltip"));
                                            let def_blink_btn = ui.small_button(t!("keybindings.bci_eog_default"));
                                            let def_blink_id = ui.make_persistent_id("dwell_default_bci_blink_th");
                                            if def_blink_btn.clicked() || apply_dwell_to_response(ui, &mut self.dwell_state, def_blink_id, &def_blink_btn) {
                                                blink_th = 0.080;
                                            }
                                        });
                                        if (blink_th - prev_blink_th).abs() > 0.001 {
                                            crate::keyboard_hook::set_bci_blink_threshold(blink_th);
                                        }

                                        ui.add_space(2.0);

                                        let (mut min_ms, mut max_ms) = crate::keyboard_hook::get_bci_blink_window_ms();
                                        let (prev_min_ms, prev_max_ms) = (min_ms, max_ms);
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.bci_eog_window")).size(11.0).color(Color32::WHITE));
                                            let min_suffix = t!("keybindings.bci_eog_min_suffix").to_string();
                                            let slider_min = egui::Slider::new(&mut min_ms, 80..=500).suffix(min_suffix);
                                            ui.add(slider_min).on_hover_text(t!("keybindings.bci_eog_min_tooltip"));
                                            let max_suffix = t!("keybindings.bci_eog_max_suffix").to_string();
                                            let slider_max = egui::Slider::new(&mut max_ms, (min_ms + 50)..=1500).suffix(max_suffix);
                                            ui.add(slider_max).on_hover_text(t!("keybindings.bci_eog_max_tooltip"));
                                        });
                                        if min_ms != prev_min_ms || max_ms != prev_max_ms {
                                            crate::keyboard_hook::set_bci_blink_window_ms(min_ms, max_ms);
                                        }

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            ui.label(egui::RichText::new(t!("keybindings.bci_lsl_port", port = port).to_string()).size(10.5).color(theme.text_secondary));
                                            let test_bci_btn = ui.small_button(t!("keybindings.bci_test_btn"));
                                            let test_bci_id = ui.make_persistent_id("dwell_test_bci_trigger");
                                            if make_widget_accessible_and_activated(ui, &test_bci_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, test_bci_id, &test_bci_btn)
                                            {
                                                crate::keyboard_hook::inject_switch_event(crate::types::SwitchKeyEvent::Select);
                                                if let Ok(mut last) = crate::keyboard_hook::LAST_BCI_EVENT.lock() {
                                                    *last = Some((t!("keybindings.bci_manual_test_name").to_string(), Instant::now()));
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        });

                                        if let Ok(last_bci) = crate::keyboard_hook::LAST_BCI_EVENT.lock() {
                                            if let Some((ref desc, ref time)) = *last_bci {
                                                let elapsed = time.elapsed().as_secs();
                                                if elapsed < 20 {
                                                    ui.add_space(2.0);
                                                    ui.label(egui::RichText::new(t!("keybindings.bci_last_signal", name = desc, elapsed = elapsed).to_string()).size(10.5).color(egui::Color32::from_rgb(0, 230, 118)));
                                                }
                                            }
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let close_dev_btn = ui.button(t!("ui.btn_close"));
                                    let close_dev_id = ui.make_persistent_id("dwell_close_devices_tab");
                                    if make_widget_accessible_and_activated(ui, &close_dev_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_dev_id, &close_dev_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Keybindings => {
                                ui.label(egui::RichText::new(t!("keybindings.desc")).size(11.5).color(theme.text_secondary));
                                ui.add_space(6.0);

                                // 1. Section Clavier Virtuel Adapté
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.accent))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(t!("keybindings.kbd_header")).size(12.0).color(theme.accent).strong());
                                            let is_kbd_open = self.is_keyboard_open();
                                            let status_str = if is_kbd_open { t!("keybindings.kbd_status_connected") } else { t!("keybindings.kbd_status_idle") };
                                            let status_color = if is_kbd_open { egui::Color32::from_rgb(0, 230, 118) } else { theme.text_secondary };
                                            ui.label(egui::RichText::new(status_str).size(10.5).color(status_color));
                                        });
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new(t!("keybindings.kbd_desc")).size(10.5).color(theme.text_secondary));
                                        ui.add_space(4.0);

                                        let is_kbd_open = self.is_keyboard_open();
                                        let btn_label = if is_kbd_open { t!("keybindings.btn_reconnect_kbd").to_string() } else { t!("keybindings.btn_open_kbd").to_string() };
                                        let connect_btn = ui.add(egui::Button::new(egui::RichText::new(btn_label).strong().color(theme.control_bg)).fill(theme.accent));
                                        let connect_id = ui.make_persistent_id("dwell_connect_virtual_kbd");
                                        if make_widget_accessible_and_activated(ui, &connect_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, connect_id, &connect_btn)
                                        {
                                            if !is_kbd_open {
                                                self.open_keyboard_card();
                                            }
                                            play_earcon(Earcon::Success);
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 2. Section Rebinding des touches
                                ui.label(egui::RichText::new(t!("keybindings.rebind_title")).size(12.0).color(egui::Color32::WHITE).strong());
                                ui.add_space(2.0);
                                ui.label(egui::RichText::new(t!("keybindings.rebind_desc")).size(10.5).color(theme.text_secondary));
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let bindings: [(String, &std::sync::atomic::AtomicU32, &str); 11] = [
                                            (t!("keybindings.bind_switch").to_string(), &crate::keyboard_hook::KEY_BIND_SWITCH, "KEY_BIND_SWITCH"),
                                            (t!("keybindings.bind_dictation").to_string(), &crate::keyboard_hook::KEY_BIND_DICTATION, "KEY_BIND_DICTATION"),
                                            (t!("keybindings.bind_voice").to_string(), &crate::keyboard_hook::KEY_BIND_VOICE, "KEY_BIND_VOICE"),
                                            (t!("keybindings.bind_clear").to_string(), &crate::keyboard_hook::KEY_BIND_CLEAR, "KEY_BIND_CLEAR"),
                                            (t!("keybindings.bind_stop_speech").to_string(), &crate::keyboard_hook::KEY_BIND_STOP_SPEECH, "KEY_BIND_STOP_SPEECH"),
                                            (t!("keybindings.bind_emergency").to_string(), &crate::keyboard_hook::KEY_BIND_EMERGENCY, "KEY_BIND_EMERGENCY"),
                                            (t!("keybindings.bind_gaze_click").to_string(), &crate::keyboard_hook::KEY_BIND_GAZE_CLICK, "KEY_BIND_GAZE_CLICK"),
                                            (t!("keybindings.bind_select").to_string(), &crate::keyboard_hook::KEY_BIND_SELECT, "KEY_BIND_SELECT"),
                                            (t!("keybindings.bind_next").to_string(), &crate::keyboard_hook::KEY_BIND_NEXT, "KEY_BIND_NEXT"),
                                            (t!("keybindings.bind_prev").to_string(), &crate::keyboard_hook::KEY_BIND_PREV, "KEY_BIND_PREV"),
                                            (t!("keybindings.bind_back").to_string(), &crate::keyboard_hook::KEY_BIND_BACK, "KEY_BIND_BACK"),
                                        ];

                                        let listening_var = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock().ok().and_then(|g| g.clone());
                                        if listening_var.is_some() {
                                            ctx.request_repaint();
                                        }

                                        // Capture par écoute d'événement egui
                                        let mut captured_vk: Option<u32> = None;
                                        let mut cancel_capture = false;
                                        if listening_var.is_some() {
                                            let hook_mods = crate::keyboard_hook::get_currently_pressed_modifiers();
                                            ctx.input(|i| {
                                                let mut egui_mods = 0u32;
                                                if i.modifiers.ctrl || i.modifiers.command || i.modifiers.mac_cmd { egui_mods |= crate::keyboard_hook::MOD_CTRL; }
                                                if i.modifiers.alt { egui_mods |= crate::keyboard_hook::MOD_ALT; }
                                                if i.modifiers.shift { egui_mods |= crate::keyboard_hook::MOD_SHIFT; }
                                                let current_mods = hook_mods | egui_mods;
                                                for ev in &i.events {
                                                    match ev {
                                                        egui::Event::Key { key, pressed: true, .. } => {
                                                            if *key == egui::Key::Escape && current_mods == 0 {
                                                                cancel_capture = true;
                                                            } else if let Some(base_vk) = crate::keyboard_hook::egui_key_to_vk(*key) {
                                                                captured_vk = Some((base_vk & crate::keyboard_hook::VK_KEY_MASK) | current_mods);
                                                            }
                                                        }
                                                        egui::Event::Text(ref text) => {
                                                            if let Some(base_vk) = crate::keyboard_hook::azerty_char_to_vk(text) {
                                                                captured_vk = Some((base_vk & crate::keyboard_hook::VK_KEY_MASK) | current_mods);
                                                            }
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            });
                                        }

                                        if cancel_capture {
                                            if let Ok(mut lock) = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock() {
                                                *lock = None;
                                            }
                                            play_earcon(Earcon::Navigation);
                                        } else if let Some(vk) = captured_vk {
                                            if let Ok(mut lock) = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock() {
                                                if let Some(target_var) = lock.take() {
                                                    apply_rebound_key(&target_var, vk);
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                        }

                                        for (label, atomic_key, env_var) in bindings {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                                ui.label(egui::RichText::new(label).size(11.0).color(theme.text_primary));
                                                let cur_val = atomic_key.load(Ordering::Relaxed);
                                                let is_listening_this = listening_var.as_deref() == Some(env_var);

                                                if is_listening_this {
                                                    let pulse = ((ui.input(|i| i.time) * 4.0).sin().abs() * 0.4 + 0.6) as f32;
                                                    let live_mods = crate::keyboard_hook::get_currently_pressed_modifiers();
                                                    let mod_labels = crate::keyboard_hook::modifiers_to_labels(live_mods);
                                                    let prompt_text = if !mod_labels.is_empty() {
                                                        t!("keybindings.listening_mods_prompt", mods = mod_labels.join(" + ")).to_string()
                                                    } else {
                                                        t!("keybindings.listening_key_prompt").to_string()
                                                    };
                                                    let listen_btn = ui.button(
                                                        egui::RichText::new(prompt_text)
                                                            .size(11.0)
                                                            .strong()
                                                            .color(egui::Color32::from_rgb((255.0 * pulse) as u8, 80, 80)),
                                                    );
                                                    if listen_btn.clicked() {
                                                        if let Ok(mut lock) = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock() {
                                                            *lock = None;
                                                        }
                                                        play_earcon(Earcon::Navigation);
                                                    }
                                                } else {
                                                    let base_vk = cur_val & crate::keyboard_hook::VK_KEY_MASK;
                                                    let key_name = crate::keyboard_hook::vk_to_label(cur_val);
                                                    let btn_text = format!("⌨ {key_name}");
                                                    let rebind_btn = ui.button(
                                                        egui::RichText::new(btn_text)
                                                            .size(11.0)
                                                            .strong()
                                                            .color(theme.accent),
                                                    ).on_hover_text(t!("keybindings.btn_rebind_tooltip"));
                                                    let rebind_id = ui.make_persistent_id(format!("dwell_rebind_btn_{}", env_var));
                                                    if make_widget_accessible_and_activated(ui, &rebind_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, rebind_id, &rebind_btn)
                                                    {
                                                        if let Ok(mut lock) = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock() {
                                                            *lock = Some(env_var.to_string());
                                                        }
                                                        play_earcon(Earcon::Navigation);
                                                    }

                                                    let mut selected_base_vk = base_vk;
                                                    let combo_id = format!("combo_rebind_{}", env_var);
                                                    egui::ComboBox::from_id_salt(combo_id)
                                                        .selected_text("▾")
                                                        .width(40.0)
                                                        .show_ui(ui, |ui| {
                                                            for &(vk_code, k_label) in crate::keyboard_hook::AVAILABLE_REBIND_KEYS {
                                                                if ui.selectable_value(&mut selected_base_vk, vk_code, k_label).clicked() {
                                                                    let new_full = (vk_code & crate::keyboard_hook::VK_KEY_MASK) | (cur_val & !crate::keyboard_hook::VK_KEY_MASK);
                                                                    apply_rebound_key(env_var, new_full);
                                                                    play_earcon(Earcon::Success);
                                                                }
                                                            }
                                                        });

                                                    // Modificateurs configurables indépendamment
                                                    let mut ctrl_on = (cur_val & crate::keyboard_hook::MOD_CTRL) != 0;
                                                    let mut alt_on = (cur_val & crate::keyboard_hook::MOD_ALT) != 0;
                                                    let mut shift_on = (cur_val & crate::keyboard_hook::MOD_SHIFT) != 0;
                                                    let mut win_on = (cur_val & crate::keyboard_hook::MOD_WIN) != 0;
                                                    let mut mod_changed = false;

                                                    if ui.checkbox(&mut ctrl_on, "Ctrl").changed() { mod_changed = true; }
                                                    if ui.checkbox(&mut alt_on, "Alt").changed() { mod_changed = true; }
                                                    if ui.checkbox(&mut shift_on, "Shift").changed() { mod_changed = true; }
                                                    if ui.checkbox(&mut win_on, "Win").changed() { mod_changed = true; }

                                                    if mod_changed {
                                                        let mut new_val = base_vk;
                                                        if ctrl_on { new_val |= crate::keyboard_hook::MOD_CTRL; }
                                                        if alt_on { new_val |= crate::keyboard_hook::MOD_ALT; }
                                                        if shift_on { new_val |= crate::keyboard_hook::MOD_SHIFT; }
                                                        if win_on { new_val |= crate::keyboard_hook::MOD_WIN; }
                                                        apply_rebound_key(env_var, new_val);
                                                        play_earcon(Earcon::Success);
                                                    }
                                                }
                                            });
                                            ui.add_space(2.0);
                                        }

                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            let reset_keys_btn = ui.small_button(t!("keybindings.btn_reset_defaults"));
                                            let reset_keys_id = ui.make_persistent_id("dwell_reset_all_keybindings");
                                            if make_widget_accessible_and_activated(ui, &reset_keys_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, reset_keys_id, &reset_keys_btn)
                                            {
                                                let default_bindings: [(&str, u32); 11] = [
                                                    ("KEY_BIND_SWITCH", 0x76),         // F7
                                                    ("KEY_BIND_DICTATION", 0x77),      // F8
                                                    ("KEY_BIND_VOICE", 0x78),          // F9
                                                    ("KEY_BIND_CLEAR", 0x73),          // F4
                                                    ("KEY_BIND_STOP_SPEECH", 0x13),    // Pause / Break
                                                    ("KEY_BIND_EMERGENCY", 0x1B),      // Échap
                                                    ("KEY_BIND_GAZE_CLICK", 0x0D),     // Entrée
                                                    ("KEY_BIND_SELECT", 0x20),         // Espace
                                                    ("KEY_BIND_NEXT", 0x27),           // Flèche Droite
                                                    ("KEY_BIND_PREV", 0x25),           // Flèche Gauche
                                                    ("KEY_BIND_BACK", 0x08),           // Retour arrière
                                                ];
                                                for (env_var, def_vk) in default_bindings {
                                                    apply_rebound_key(env_var, def_vk);
                                                }
                                                if let Ok(mut lock) = crate::keyboard_hook::REBIND_LISTENING_TARGET.lock() {
                                                    *lock = None;
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 3. Section Remappage Universel de Touches (Key Remapper)
                                ui.label(egui::RichText::new(t!("keybindings.remap_title")).size(12.0).color(egui::Color32::WHITE).strong());
                                ui.add_space(2.0);
                                ui.label(egui::RichText::new(t!("keybindings.remap_desc")).size(10.5).color(theme.text_secondary));
                                ui.add_space(4.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        // Sélecteur d'ajout d'une nouvelle règle de remappage
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            ui.label(egui::RichText::new(t!("keybindings.remap_source")).size(11.0).color(Color32::WHITE));
                                            let mut source_vk = ui.data_mut(|d| d.get_temp::<u32>(egui::Id::NULL.with("new_remap_from_vk"))).unwrap_or(0x74); // F5 par défaut
                                            egui::ComboBox::from_id_salt("combo_remap_source")
                                                .selected_text(crate::keyboard_hook::vk_to_label(source_vk))
                                                .width(100.0)
                                                .show_ui(ui, |ui| {
                                                    for &(vk, label) in crate::keyboard_hook::AVAILABLE_REBIND_KEYS {
                                                        ui.selectable_value(&mut source_vk, vk, label);
                                                    }
                                                });
                                            ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_from_vk"), source_vk));

                                            ui.label(egui::RichText::new(t!("keybindings.remap_dest")).size(11.0).color(Color32::WHITE));
                                            let dest_vk = ui.data_mut(|d| d.get_temp::<u32>(egui::Id::NULL.with("new_remap_to_vk"))).unwrap_or(0x20); // Espace par défaut
                                            let mut dest_ctrl = ui.data_mut(|d| d.get_temp::<bool>(egui::Id::NULL.with("new_remap_to_ctrl"))).unwrap_or(false);
                                            let mut dest_alt = ui.data_mut(|d| d.get_temp::<bool>(egui::Id::NULL.with("new_remap_to_alt"))).unwrap_or(false);
                                            let mut dest_shift = ui.data_mut(|d| d.get_temp::<bool>(egui::Id::NULL.with("new_remap_to_shift"))).unwrap_or(false);
                                            let mut dest_win = ui.data_mut(|d| d.get_temp::<bool>(egui::Id::NULL.with("new_remap_to_win"))).unwrap_or(false);

                                            let base_dest = dest_vk & crate::keyboard_hook::VK_KEY_MASK;
                                            let mut selected_base = base_dest;
                                            egui::ComboBox::from_id_salt("combo_remap_dest")
                                                .selected_text(crate::keyboard_hook::vk_to_label(base_dest))
                                                .width(100.0)
                                                .show_ui(ui, |ui| {
                                                    for &(vk, label) in crate::keyboard_hook::AVAILABLE_REBIND_KEYS {
                                                        ui.selectable_value(&mut selected_base, vk, label);
                                                    }
                                                });

                                            if ui.checkbox(&mut dest_ctrl, "Ctrl").changed() {
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_to_ctrl"), dest_ctrl));
                                            }
                                            if ui.checkbox(&mut dest_alt, "Alt").changed() {
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_to_alt"), dest_alt));
                                            }
                                            if ui.checkbox(&mut dest_shift, "Shift").changed() {
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_to_shift"), dest_shift));
                                            }
                                            if ui.checkbox(&mut dest_win, "Win").changed() {
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_to_win"), dest_win));
                                            }

                                            let mut final_dest = selected_base;
                                            if dest_ctrl { final_dest |= crate::keyboard_hook::MOD_CTRL; }
                                            if dest_alt { final_dest |= crate::keyboard_hook::MOD_ALT; }
                                            if dest_shift { final_dest |= crate::keyboard_hook::MOD_SHIFT; }
                                            if dest_win { final_dest |= crate::keyboard_hook::MOD_WIN; }
                                            ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("new_remap_to_vk"), final_dest));

                                            let add_btn = ui.button(egui::RichText::new(t!("keybindings.remap_add_btn")).strong().color(theme.accent));
                                            let add_remap_id = ui.make_persistent_id("dwell_add_custom_key_remap");
                                            if add_btn.clicked()
                                                || make_widget_accessible_and_activated(ui, &add_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, add_remap_id, &add_btn)
                                            {
                                                let mut remaps = match crate::keyboard_hook::CUSTOM_KEY_REMAPS.lock() {
                                                    Ok(guard) => guard,
                                                    Err(poisoned) => poisoned.into_inner(),
                                                };
                                                remaps.retain(|r| r.from_key != source_vk);
                                                remaps.push(CustomKeyRemap {
                                                    from_key: source_vk,
                                                    to_key: final_dest,
                                                    enabled: true,
                                                });
                                                let from_name = crate::keyboard_hook::vk_to_label(source_vk);
                                                let to_name = crate::keyboard_hook::vk_to_label(final_dest);
                                                match save_custom_key_remaps(&remaps) {
                                                    Ok(()) => println!("[KeyRemaps] Remappage ajouté : {from_name} ➔ {to_name}"),
                                                    Err(e) => eprintln!("[KeyRemaps] Erreur sauvegarde remappage : {e}"),
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        });

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // Liste des règles actives
                                        let mut remaps = match crate::keyboard_hook::CUSTOM_KEY_REMAPS.lock() {
                                            Ok(guard) => guard,
                                            Err(poisoned) => poisoned.into_inner(),
                                        };
                                        if remaps.is_empty() {
                                            ui.label(egui::RichText::new(t!("keybindings.remap_none")).size(10.5).italics().color(theme.text_secondary));
                                        } else {
                                            let mut remap_to_remove = None;
                                            let mut remap_changed = false;

                                            for (idx, remap) in remaps.iter_mut().enumerate() {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                                    let mut is_on = remap.enabled;
                                                    if ui.checkbox(&mut is_on, "").changed() {
                                                        remap.enabled = is_on;
                                                        remap_changed = true;
                                                    }

                                                    let from_label = crate::keyboard_hook::vk_to_label(remap.from_key);
                                                    let to_label = crate::keyboard_hook::vk_to_label(remap.to_key);

                                                    let text_color = if remap.enabled { theme.accent } else { theme.text_secondary };
                                                    ui.label(egui::RichText::new(format!("⌨ {from_label}")).size(11.0).strong().color(text_color));
                                                    ui.label(egui::RichText::new("➔").size(10.5).color(theme.text_secondary));
                                                    ui.label(egui::RichText::new(format!("🎯 {to_label}")).size(11.0).strong().color(Color32::WHITE));

                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let del_btn = ui.small_button("🗑").on_hover_text(t!("keybindings.remap_del_tooltip"));
                                                        let del_id = ui.make_persistent_id(format!("dwell_del_remap_rule_{idx}"));
                                                        if del_btn.clicked()
                                                            || make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                            || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                        {
                                                            remap_to_remove = Some(idx);
                                                        }
                                                    });
                                                });
                                                ui.add_space(2.0);
                                            }

                                            if let Some(del_idx) = remap_to_remove {
                                                let removed = remaps.remove(del_idx);
                                                let from_name = crate::keyboard_hook::vk_to_label(removed.from_key);
                                                let to_name = crate::keyboard_hook::vk_to_label(removed.to_key);
                                                match save_custom_key_remaps(&remaps) {
                                                    Ok(()) => println!("[KeyRemaps] Remappage supprimé : {from_name} ➔ {to_name}"),
                                                    Err(e) => eprintln!("[KeyRemaps] Erreur sauvegarde suppression : {e}"),
                                                }
                                                play_earcon(Earcon::Success);
                                            } else if remap_changed {
                                                match save_custom_key_remaps(&remaps) {
                                                    Ok(()) => println!("[KeyRemaps] Statut du remappage mis à jour"),
                                                    Err(e) => eprintln!("[KeyRemaps] Erreur sauvegarde statut : {e}"),
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        }

                                        if !remaps.is_empty() {
                                            ui.add_space(4.0);
                                            let clear_all_btn = ui.small_button(t!("keybindings.remap_clear_all"));
                                            let clear_all_id = ui.make_persistent_id("dwell_clear_all_remaps");
                                            if clear_all_btn.clicked()
                                                || make_widget_accessible_and_activated(ui, &clear_all_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, clear_all_id, &clear_all_btn)
                                            {
                                                remaps.clear();
                                                match save_custom_key_remaps(&remaps) {
                                                    Ok(()) => println!("[KeyRemaps] Toutes les redirections ont été effacées"),
                                                    Err(e) => eprintln!("[KeyRemaps] Erreur sauvegarde effacement total : {e}"),
                                                }
                                                play_earcon(Earcon::Success);
                                            }
                                        }
                                    });

                                ui.add_space(8.0);
                                ui.label(egui::RichText::new(t!("keybindings.escape_tip")).size(10.5).italics().color(theme.text_secondary));
                                ui.add_space(6.0);

                                ui.horizontal(|ui| {
                                    let close_btn = ui.button(t!("ui.btn_close"));
                                    let close_kb_id = ui.make_persistent_id("dwell_close_keybindings_tab");
                                    if make_widget_accessible_and_activated(ui, &close_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_kb_id, &close_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::HomeAutomation => {
                                ui.label(egui::RichText::new(t!("home_automation.tab_desc")).size(11.5).color(theme.text_secondary));
                                ui.add_space(2.0);
                                ui.label(egui::RichText::new(t!("home_automation.tab_subdesc")).size(10.5).color(theme.text_secondary));
                                ui.add_space(6.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(egui::RichText::new(t!("home_automation.server_header")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);

                                        render_accessible_input(
                                            ui,
                                            egui::Id::NULL.with("hass_url_input_field"),
                                            &mut self.hass_url_input,
                                            "http://homeassistant.local:8123",
                                            false,
                                            Some(ui.available_width().max(240.0)),
                                            None,
                                            false,
                                            theme,
                                        ).on_hover_text(t!("home_automation.url_tooltip"));

                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new(t!("home_automation.token_header")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);

                                        ui.horizontal(|ui| {
                                            let token_id = egui::Id::NULL.with("hass_token_input_field");
                                            render_accessible_input(
                                                ui,
                                                token_id,
                                                &mut self.hass_token_input,
                                                "eyJhbGciOiJIUzI1NiIsIn...",
                                                false,
                                                Some((ui.available_width() - 40.0).max(180.0)),
                                                None,
                                                !self.show_api_key_plain,
                                                theme,
                                            ).on_hover_text(t!("home_automation.token_tooltip"));

                                            let paste_btn = ui.button("📋").on_hover_text(t!("home_automation.paste_token_tooltip"));
                                            let paste_id = ui.make_persistent_id("dwell_paste_hass_token");
                                            if make_widget_accessible_and_activated(ui, &paste_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, paste_id, &paste_btn)
                                            {
                                                if let Some(clip) = get_clipboard_text().or_else(get_plain_clipboard_text) {
                                                    self.hass_token_input = clip.trim().to_string();
                                                    play_earcon(Earcon::Success);
                                                }
                                            }
                                        });

                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new(t!("home_automation.knx_header")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);
                                        render_accessible_input(
                                            ui,
                                            egui::Id::NULL.with("knx_gateway_input_field"),
                                            &mut self.knx_gateway_input,
                                            "224.0.23.12:3671",
                                            false,
                                            Some(ui.available_width().max(240.0)),
                                            None,
                                            false,
                                            theme,
                                        ).on_hover_text(t!("home_automation.knx_tooltip"));

                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new("Automate BACnet/IP de chambre hospitalière").size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);
                                        let mut bacnet_ip = ui.data_mut(|d| d.get_temp::<String>(egui::Id::NULL.with("temp_bacnet_ip")))
                                            .unwrap_or_else(crate::home_automation::get_bacnet_gateway_ip);
                                        render_accessible_input(
                                            ui,
                                            egui::Id::NULL.with("bacnet_gateway_input_field"),
                                            &mut bacnet_ip,
                                            "192.168.1.200:47808",
                                            false,
                                            Some(ui.available_width().max(240.0)),
                                            None,
                                            false,
                                            theme,
                                        );
                                        ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("temp_bacnet_ip"), bacnet_ip.clone()));

                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new("Nœud Matter / Thread local").size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(2.0);
                                        let mut matter_ip = ui.data_mut(|d| d.get_temp::<String>(egui::Id::NULL.with("temp_matter_ip")))
                                            .unwrap_or_else(crate::home_automation::get_matter_device_ip);
                                        render_accessible_input(
                                            ui,
                                            egui::Id::NULL.with("matter_device_input_field"),
                                            &mut matter_ip,
                                            "192.168.1.150:5540",
                                            false,
                                            Some(ui.available_width().max(240.0)),
                                            None,
                                            false,
                                            theme,
                                        );
                                        ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("temp_matter_ip"), matter_ip.clone()));

                                        if let Some(ref feedback) = self.hass_status_feedback {
                                            ui.add_space(4.0);
                                            let fb_low = feedback.to_lowercase();
                                            let is_err = fb_low.contains("erreur") || fb_low.contains("error") || fb_low.contains("fehler") || fb_low.contains("fallo") || fb_low.contains("errore") || fb_low.contains("falha") || fb_low.contains("ошибка") || fb_low.contains("エラー") || fb_low.contains("失败") || fb_low.contains('✕');
                                            let color = if is_err { Color32::from_rgb(255, 110, 110) } else { Color32::from_rgb(0, 230, 118) };
                                            ui.label(egui::RichText::new(feedback).size(10.5).color(color));
                                        }

                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            let test_btn = ui.button(t!("home_automation.btn_test_connection"));
                                    let test_id = ui.make_persistent_id("dwell_test_home_assistant_btn");
                                    if make_widget_accessible_and_activated(ui, &test_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, test_id, &test_btn)
                                    {
                                                let url = self.hass_url_input.trim();
                                                let token = self.hass_token_input.trim();
                                                let _ = crate::home_automation::set_home_assistant_config(url, token);
                                                match crate::home_automation::test_home_assistant_connection() {
                                                    Ok(msg) => {
                                                        self.hass_status_feedback = Some(format!("✓ {msg}"));
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    Err(err) => {
                                                        self.hass_status_feedback = Some(t!("home_automation.conn_error", err = err).to_string());
                                                        play_earcon(Earcon::Error);
                                                    }
                                                }
                                            }

                                            let save_btn = ui.button(egui::RichText::new(t!("home_automation.btn_save_apply")).strong().color(theme.accent));
                                    let save_id = ui.make_persistent_id("dwell_save_home_assistant_btn");
                                    if make_widget_accessible_and_activated(ui, &save_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, save_id, &save_btn)
                                    {
                                                let url = self.hass_url_input.trim();
                                                let token = self.hass_token_input.trim();
                                                let knx_ip = self.knx_gateway_input.trim();
                                                let _ = crate::home_automation::set_bacnet_gateway_ip(&bacnet_ip);
                                                let _ = crate::home_automation::set_matter_device_ip(&matter_ip);
                                                let _ = crate::home_automation::set_knx_gateway_ip(knx_ip);
                                                match crate::home_automation::set_home_assistant_config(url, token) {
                                                    Ok(()) => {
                                                        self.hass_status_feedback = Some(t!("home_automation.saved_feedback").to_string());
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    Err(e) => {
                                                        self.hass_status_feedback = Some(t!("home_automation.save_error", err = e).to_string());
                                                        play_earcon(Earcon::Error);
                                                    }
                                                }
                                            }
                                        });

                                        ui.add_space(8.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // Section Adresses de groupe KNX (X/Y/Z) & Fonctions nommées
                                        ui.label(
                                            egui::RichText::new(t!("home_automation.knx_functions_title"))
                                                .size(11.5)
                                                .color(Color32::WHITE)
                                                .strong(),
                                        );
                                        ui.add_space(2.0);
                                        ui.label(
                                            egui::RichText::new(t!("home_automation.knx_functions_desc"))
                                            .size(10.5)
                                            .color(theme.text_secondary),
                                        );
                                        ui.add_space(4.0);

                                        egui::Frame::new()
                                            .fill(theme.control_bg)
                                            .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                            .corner_radius(egui::CornerRadius::same(8))
                                            .inner_margin(egui::Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    egui::RichText::new(t!("home_automation.knx_new_func_title"))
                                                        .size(11.0)
                                                        .color(theme.accent)
                                                        .strong(),
                                                );
                                                ui.add_space(5.0);

                                                let avail = ui.available_width();
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                                    ui.label(egui::RichText::new(t!("home_automation.knx_name_label")).size(11.0).color(Color32::WHITE));
                                                    let name_input_id = egui::Id::NULL.with("knx_alias_name_input_field");
                                                    let name_w = ((avail - 210.0) * 0.58).clamp(130.0, 220.0);
                                                    let name_ph = t!("home_automation.knx_name_placeholder").to_string();
                                                    render_accessible_input(
                                                        ui,
                                                        name_input_id,
                                                        &mut self.knx_alias_name_input,
                                                        &name_ph,
                                                        false,
                                                        Some(name_w),
                                                        None,
                                                        false,
                                                        theme,
                                                    ).on_hover_text(t!("home_automation.knx_name_tooltip"));

                                                    let addr_w = ((avail - 210.0) * 0.42).clamp(100.0, 140.0);
                                                    ui.label(egui::RichText::new(t!("home_automation.knx_addr_label")).size(11.0).color(Color32::WHITE));
                                                    let addr_input_id = egui::Id::NULL.with("knx_alias_addr_input_field");
                                                    let addr_ph = t!("home_automation.knx_addr_placeholder").to_string();
                                                    render_accessible_input(
                                                        ui,
                                                        addr_input_id,
                                                        &mut self.knx_alias_addr_input,
                                                        &addr_ph,
                                                        false,
                                                        Some(addr_w),
                                                        None,
                                                        false,
                                                        theme,
                                                    ).on_hover_text(t!("home_automation.knx_addr_tooltip"));
                                                });
                                                ui.add_space(4.0);

                                                if let Some(ref err) = self.knx_alias_error {
                                                    let is_success = err.starts_with('✓');
                                                    let err_col = if is_success { Color32::from_rgb(0, 230, 118) } else { Color32::from_rgb(255, 110, 110) };
                                                    ui.label(egui::RichText::new(err).color(err_col).size(10.5));
                                                    ui.add_space(2.0);
                                                }

                                                let enter_in_knx_alias = ctx.memory(|m| {
                                                    m.has_focus(egui::Id::NULL.with("knx_alias_name_input_field"))
                                                        || m.has_focus(egui::Id::NULL.with("knx_alias_addr_input_field"))
                                                }) && ctx.input(|i| {
                                                    i.events.iter().any(|ev| match ev {
                                                        egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                                        egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                                        _ => false,
                                                    })
                                                });

                                                ui.horizontal(|ui| {
                                                    let add_knx_btn = ui.button(egui::RichText::new(t!("home_automation.knx_btn_add")).strong().color(theme.accent));
                                                    let add_knx_id = ui.make_persistent_id("dwell_knx_alias_add_btn");
                                                    let add_btn_hit = make_widget_accessible_and_activated(ui, &add_knx_btn, theme.accent)
                                                        || apply_dwell_to_response(ui, &mut self.dwell_state, add_knx_id, &add_knx_btn);

                                                    if add_btn_hit || enter_in_knx_alias {
                                                        let name = self.knx_alias_name_input.trim().to_lowercase().replace([' ', '-'], "_");
                                                        let addr = self.knx_alias_addr_input.trim().to_string();

                                                        if name.is_empty() {
                                                            self.knx_alias_error = Some(t!("home_automation.knx_err_empty_name").to_string());
                                                        } else if addr.is_empty() {
                                                            self.knx_alias_error = Some(t!("home_automation.knx_err_empty_addr").to_string());
                                                        } else if crate::home_automation::parse_knx_group_address(&addr).is_none() {
                                                            self.knx_alias_error = Some(t!("home_automation.knx_err_invalid_addr").to_string());
                                                        } else {
                                                            self.knx_aliases.retain(|(k, _)| k.to_lowercase().replace([' ', '-'], "_") != name);
                                                            self.knx_aliases.push((name.clone(), addr.clone()));
                                                            let _ = crate::home_automation::save_knx_aliases(&self.knx_aliases);
                                                            self.knx_alias_name_input.clear();
                                                            self.knx_alias_addr_input.clear();
                                                            self.knx_alias_error = Some(t!("home_automation.knx_saved_success", name = name, addr = addr).to_string());
                                                            play_earcon(Earcon::Success);
                                                        }
                                                    }
                                                });
                                            });

                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new(t!("home_automation.knx_active_title", count = self.knx_aliases.len()).to_string())
                                                .size(11.0)
                                                .color(Color32::WHITE)
                                                .strong(),
                                        );
                                        ui.add_space(3.0);

                                        let mut to_remove_knx = None;
                                        let mut knx_test_result = None;

                                        egui::ScrollArea::vertical()
                                            .id_salt("knx_aliases_scroll_area")
                                            .max_height(140.0)
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                if self.knx_aliases.is_empty() {
                                                    ui.label(egui::RichText::new(t!("home_automation.knx_none")).size(10.5).italics().color(theme.text_secondary));
                                                } else {
                                                    for (idx, (name, addr)) in self.knx_aliases.iter().enumerate() {
                                                        let current_state = crate::home_automation::get_knx_state(name)
                                                            .or_else(|| crate::home_automation::get_knx_state(addr));

                                                        ui.horizontal(|ui| {
                                                            ui.set_width(ui.available_width());

                                                            // Pastille visuelle et statut d'état ON/OFF
                                                            let (state_icon, state_text, state_color, state_bg) = match current_state {
                                                                Some(true) => (
                                                                    "🟢",
                                                                    "ON",
                                                                    Color32::from_rgb(0, 230, 118),
                                                                    Color32::from_rgba_unmultiplied(0, 230, 118, 25),
                                                                ),
                                                                Some(false) => (
                                                                    "⚪",
                                                                    "OFF",
                                                                    Color32::from_rgb(180, 185, 195),
                                                                    Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                                                                ),
                                                                None => (
                                                                    "❓",
                                                                    "--",
                                                                    Color32::from_rgb(255, 180, 80),
                                                                    Color32::from_rgba_unmultiplied(255, 180, 80, 20),
                                                                ),
                                                            };

                                                            // Badge d'état interactif cliquable pour basculer (Toggle)
                                                            let toggle_badge = egui::Frame::new()
                                                                .fill(state_bg)
                                                                .stroke(egui::Stroke::new(1.0, state_color))
                                                                .corner_radius(egui::CornerRadius::same(5))
                                                                .inner_margin(egui::Margin::symmetric(6, 2))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        ui.spacing_mut().item_spacing.x = 3.0;
                                                                        ui.label(egui::RichText::new(state_icon).size(10.0));
                                                                        ui.label(
                                                                            egui::RichText::new(state_text)
                                                                                .size(10.5)
                                                                                .color(state_color)
                                                                                .strong(),
                                                                        );
                                                                    });
                                                            }).response
                                                            .on_hover_text(t!("home_automation.knx_badge_tooltip", state = state_text).to_string());

                                                            let toggle_id = ui.make_persistent_id(format!("dwell_toggle_knx_{idx}"));
                                                            let toggle_clicked = toggle_badge.clicked()
                                                                || apply_dwell_to_response(ui, &mut self.dwell_state, toggle_id, &toggle_badge);

                                                            if toggle_clicked {
                                                                let next_val = match current_state {
                                                                    Some(true) => 0u8,
                                                                    _ => 1u8,
                                                                };
                                                                let res = crate::home_automation::call_home_control_multi(
                                                                    Some("knx"), "knx", "send", None, Some(addr), Some(&serde_json::json!({ "payload": next_val })),
                                                                );
                                                                crate::home_automation::set_knx_state(name, next_val != 0);
                                                                crate::home_automation::set_knx_state(addr, next_val != 0);
                                                                play_earcon(Earcon::Success);
                                                                knx_test_result = Some(res);
                                                            }

                                                            ui.label(
                                                                egui::RichText::new(format!("🏷️ {}", name))
                                                                    .size(11.0)
                                                                    .color(theme.accent)
                                                                    .strong(),
                                                            ).on_hover_text(t!("home_automation.knx_alias_tooltip", name = name).to_string());

                                                            ui.label(egui::RichText::new("➔").size(10.0).color(theme.text_secondary));
                                                            ui.label(egui::RichText::new(format!("⚡ {}", addr)).size(11.0).color(Color32::WHITE).strong())
                                                                .on_hover_text(t!("home_automation.knx_addr_badge_tooltip", addr = addr).to_string());

                                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                let del_btn = ui.small_button("🗑").on_hover_text(t!("home_automation.knx_del_tooltip", name = name).to_string());
                                                                let del_id = ui.make_persistent_id(format!("dwell_del_knx_alias_{idx}"));
                                                                if make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                                {
                                                                    to_remove_knx = Some(idx);
                                                                }

                                                                // Bouton de rafraîchissement d'état
                                                                let refresh_btn = ui.small_button("🔄")
                                                                    .on_hover_text(t!("home_automation.knx_refresh_tooltip"));
                                                                let refresh_id = ui.make_persistent_id(format!("dwell_refresh_knx_{idx}"));
                                                                if make_widget_accessible_and_activated(ui, &refresh_btn, theme.accent)
                                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, refresh_id, &refresh_btn)
                                                                {
                                                                    let n = name.clone();
                                                                    let a = addr.clone();
                                                                    let ctx_c = ctx.clone();
                                                                    std::thread::spawn(move || {
                                                                        let _ = crate::home_automation::fetch_knx_state_from_ha_or_cache(&n, &a);
                                                                        ctx_c.request_repaint();
                                                                    });
                                                                    play_earcon(Earcon::Navigation);
                                                                }

                                                                let test_off_btn = ui.small_button("OFF (0)")
                                                                    .on_hover_text(t!("home_automation.knx_send_off_tooltip", addr = addr).to_string());
                                                                let test_off_id = ui.make_persistent_id(format!("dwell_test_off_knx_{idx}"));
                                                                if make_widget_accessible_and_activated(ui, &test_off_btn, theme.accent)
                                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, test_off_id, &test_off_btn)
                                                                {
                                                                    let res = crate::home_automation::call_home_control_multi(
                                                                        Some("knx"), "knx", "send", None, Some(addr), Some(&serde_json::json!({ "payload": 0 })),
                                                                    );
                                                                    crate::home_automation::set_knx_state(name, false);
                                                                    crate::home_automation::set_knx_state(addr, false);
                                                                    play_earcon(Earcon::Success);
                                                                    knx_test_result = Some(res);
                                                                }

                                                                let test_on_btn = ui.small_button(egui::RichText::new("ON (1)").strong().color(Color32::from_rgb(0, 230, 118)))
                                                                    .on_hover_text(t!("home_automation.knx_send_on_tooltip", addr = addr).to_string());
                                                                let test_on_id = ui.make_persistent_id(format!("dwell_test_on_knx_{idx}"));
                                                                if make_widget_accessible_and_activated(ui, &test_on_btn, theme.accent)
                                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, test_on_id, &test_on_btn)
                                                                {
                                                                    let res = crate::home_automation::call_home_control_multi(
                                                                        Some("knx"), "knx", "send", None, Some(addr), Some(&serde_json::json!({ "payload": 1 })),
                                                                    );
                                                                    crate::home_automation::set_knx_state(name, true);
                                                                    crate::home_automation::set_knx_state(addr, true);
                                                                    play_earcon(Earcon::Success);
                                                                    knx_test_result = Some(res);
                                                                }
                                                            });
                                                        });
                                                        ui.add_space(2.0);
                                                    }
                                                }
                                            });

                                        if let Some(msg) = knx_test_result {
                                            self.hass_status_feedback = Some(msg);
                                        }

                                        if let Some(idx) = to_remove_knx {
                                            self.knx_aliases.remove(idx);
                                            let _ = crate::home_automation::save_knx_aliases(&self.knx_aliases);
                                            play_earcon(Earcon::Success);
                                        }

                                        if !self.knx_aliases.is_empty() {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                let sync_all_btn = ui.small_button(t!("home_automation.knx_btn_sync_all"))
                                                    .on_hover_text(t!("home_automation.knx_sync_all_tooltip"));
                                                let sync_id = ui.make_persistent_id("dwell_sync_all_knx_states");
                                                if make_widget_accessible_and_activated(ui, &sync_all_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, sync_id, &sync_all_btn)
                                                {
                                                    let aliases_all = self.knx_aliases.clone();
                                                    let ctx_c = ctx.clone();
                                                    std::thread::spawn(move || {
                                                        for (n, a) in &aliases_all {
                                                            let _ = crate::home_automation::fetch_knx_state_from_ha_or_cache(n, a);
                                                            ctx_c.request_repaint();
                                                        }
                                                    });
                                                    play_earcon(Earcon::Success);
                                                }

                                                let clear_all_knx_btn = ui.small_button(t!("home_automation.knx_btn_clear_all"))
                                                    .on_hover_text(t!("home_automation.knx_clear_all_tooltip"));
                                                let clear_all_id = ui.make_persistent_id("dwell_clear_all_knx_aliases");
                                                if make_widget_accessible_and_activated(ui, &clear_all_knx_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, clear_all_id, &clear_all_knx_btn)
                                                {
                                                    self.knx_aliases.clear();
                                                    let _ = crate::home_automation::save_knx_aliases(&self.knx_aliases);
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        }

                                        ui.add_space(8.0);
                                        ui.separator();
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new(t!("home_automation.medical_scenes_title")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(3.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            let sleep_btn = ui.button(t!("home_automation.btn_test_sleep"))
                                                .on_hover_text(t!("home_automation.sleep_tooltip"));
                                            let sleep_id = ui.make_persistent_id("dwell_test_mode_sommeil_btn");
                                            if make_widget_accessible_and_activated(ui, &sleep_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, sleep_id, &sleep_btn)
                                            {
                                                let res = crate::home_automation::execute_medical_scene("sleep");
                                                self.hass_status_feedback = Some(res);
                                                play_earcon(Earcon::Success);
                                            }
                                            let meal_btn = ui.button(t!("home_automation.btn_test_meal"))
                                                .on_hover_text(t!("home_automation.meal_tooltip"));
                                            let meal_id = ui.make_persistent_id("dwell_test_mode_repas_btn");
                                            if make_widget_accessible_and_activated(ui, &meal_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, meal_id, &meal_btn)
                                            {
                                                let res = crate::home_automation::execute_medical_scene("meal_work");
                                                self.hass_status_feedback = Some(res);
                                                play_earcon(Earcon::Success);
                                            }
                                            let relax_btn = ui.button(t!("home_automation.btn_test_relax"))
                                                .on_hover_text(t!("home_automation.relax_tooltip"));
                                            let relax_id = ui.make_persistent_id("dwell_test_mode_relax_btn");
                                            if make_widget_accessible_and_activated(ui, &relax_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, relax_id, &relax_btn)
                                            {
                                                let res = crate::home_automation::execute_medical_scene("relax");
                                                self.hass_status_feedback = Some(res);
                                                play_earcon(Earcon::Success);
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(4.0);
                                        ui.label(egui::RichText::new(t!("home_automation.examples_header")).size(11.0).strong().color(Color32::WHITE));
                                ui.add_space(2.0);
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                                ui.label(egui::RichText::new(t!("home_automation.example_lights")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_shutters")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_knx")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_knx_alias")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_climate")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_bed")).size(10.5).color(theme.text_secondary));
                                                ui.label(egui::RichText::new(t!("home_automation.example_relax")).size(10.5).color(theme.text_secondary));
                                    });

                                ui.add_space(6.0);
                                let close_ha_btn = ui.button(t!("ui.btn_close"));
                                let close_ha_id = ui.make_persistent_id("dwell_close_home_automation_tab");
                                if make_widget_accessible_and_activated(ui, &close_ha_btn, theme.accent)
                                    || apply_dwell_to_response(ui, &mut self.dwell_state, close_ha_id, &close_ha_btn)
                                {
                                    self.show_api_key_modal = false;
                                }
                            }
                            SettingsTab::Profiles => {
                                ui.label(
                                    egui::RichText::new(t!("vault.title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(t!("vault.desc"))
                                        .size(10.5)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(6.0);

                                // Section Mode kiosque résident & Bilan d'ergothérapie pour établissements de santé
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, Color32::from_rgb(0, 230, 118)))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("kiosk.section_title")).size(11.5).color(Color32::from_rgb(0, 230, 118)).strong());
                                        });
                                        ui.add_space(3.0);
                                        ui.label(egui::RichText::new(t!("kiosk.section_desc")).size(10.5).color(theme.text_secondary));
                                        ui.add_space(6.0);

                                        let mut is_kiosk_on = crate::fs_util::is_kiosk_mode_configured();
                                        let is_locked = crate::fs_util::is_kiosk_locked();
                                        ui.horizontal(|ui| {
                                            if is_locked {
                                                let mut dummy = true;
                                                ui.add_enabled(false, egui::Checkbox::new(&mut dummy, t!("kiosk.restricted_checkbox")));
                                                ui.label(egui::RichText::new(t!("kiosk.locked_badge")).size(10.5).color(Color32::from_rgb(255, 180, 80)).strong());
                                            } else {
                                                if ui.checkbox(&mut is_kiosk_on, t!("kiosk.enable_checkbox")).changed() {
                                                    let _ = crate::fs_util::set_kiosk_mode_configured(is_kiosk_on);
                                                    play_earcon(Earcon::Success);
                                                }
                                                if is_kiosk_on {
                                                    ui.label(egui::RichText::new(t!("kiosk.unlocked_badge")).size(10.5).color(Color32::from_rgb(0, 230, 118)).strong());
                                                    let relock_btn = ui.small_button(t!("kiosk.relock_btn"));
                                                    if relock_btn.clicked() {
                                                        crate::fs_util::lock_kiosk();
                                                        play_earcon(Earcon::Success);
                                                    }
                                                }
                                            }
                                        });
                                        ui.add_space(4.0);

                                        if is_locked {
                                            // Déverrouillage soignant préalable obligatoire
                                            let mut candidate_pin = ui.data_mut(|d| d.get_temp::<String>(egui::Id::NULL.with("kiosk_temp_pin_prof"))).unwrap_or_default();
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("kiosk.caregiver_pin_label")).size(11.0).color(Color32::WHITE).strong());
                                                render_accessible_input(
                                                    ui,
                                                    egui::Id::NULL.with("kiosk_unlock_pin_profiles"),
                                                    &mut candidate_pin,
                                                    "••••",
                                                    false,
                                                    Some(110.0),
                                                    None,
                                                    true,
                                                    theme,
                                                );
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin_prof"), candidate_pin.clone()));

                                                let unlock_btn = ui.button(egui::RichText::new(t!("kiosk.unlock_btn")).strong().color(theme.accent));
                                                let unlock_id = ui.make_persistent_id("dwell_unlock_kiosk_profiles_btn");
                                                if unlock_btn.clicked()
                                                    || make_widget_accessible_and_activated(ui, &unlock_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, unlock_id, &unlock_btn)
                                                {
                                                    if crate::fs_util::unlock_kiosk(&candidate_pin) {
                                                        play_earcon(Earcon::Success);
                                                        ui.data_mut(|d| d.remove::<String>(egui::Id::NULL.with("kiosk_temp_pin_prof")));
                                                    } else {
                                                        play_earcon(Earcon::Error);
                                                    }
                                                }
                                            });
                                            ui.add_space(3.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                                for digit in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
                                                    let b = ui.small_button(egui::RichText::new(digit).size(12.0).strong());
                                                    if b.clicked() {
                                                        candidate_pin.push_str(digit);
                                                        ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin_prof"), candidate_pin.clone()));
                                                    }
                                                }
                                                let clr = ui.small_button(t!("kiosk.clear_btn"));
                                                if clr.clicked() {
                                                    candidate_pin.clear();
                                                    ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_temp_pin_prof"), candidate_pin.clone()));
                                                }
                                            });
                                        } else {
                                            // Configuration du code PIN soignant (accessible uniquement après déverrouillage)
                                            let mut new_pin_val = ui.data_mut(|d| d.get_temp::<String>(egui::Id::NULL.with("kiosk_config_pin"))).unwrap_or_default();
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(t!("kiosk.set_pin_label")).size(11.0).color(Color32::WHITE));
                                                render_accessible_input(
                                                    ui,
                                                    egui::Id::NULL.with("kiosk_set_pin_field"),
                                                    &mut new_pin_val,
                                                    &t!("kiosk.set_pin_placeholder"),
                                                    false,
                                                    Some(110.0),
                                                    None,
                                                    true,
                                                    theme,
                                                );
                                                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("kiosk_config_pin"), new_pin_val.clone()));

                                                let save_pin_btn = ui.small_button(t!("kiosk.save_pin_btn"));
                                                if save_pin_btn.clicked() && !new_pin_val.trim().is_empty() {
                                                    match crate::fs_util::set_kiosk_pin(&new_pin_val) {
                                                        Ok(()) => {
                                                            self.vault_status_message = Some((t!("kiosk.pin_updated").to_string(), false));
                                                            play_earcon(Earcon::Success);
                                                            ui.data_mut(|d| d.remove::<String>(egui::Id::NULL.with("kiosk_config_pin")));
                                                        }
                                                        Err(e) => {
                                                            self.vault_status_message = Some((e, true));
                                                            play_earcon(Earcon::Error);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                        ui.add_space(6.0);

                                        // Export du bilan d'autonomie et d'ergothérapie (PDF)
                                        ui.horizontal(|ui| {
                                            let export_pdf_btn = ui.button(egui::RichText::new(t!("kiosk.export_report_btn")).strong().color(theme.accent));
                                            let export_pdf_id = ui.make_persistent_id("dwell_export_ergonomy_pdf");
                                            if export_pdf_btn.clicked()
                                                || make_widget_accessible_and_activated(ui, &export_pdf_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, export_pdf_id, &export_pdf_btn)
                                            {
                                                let export_dir = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
                                                    .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                                                    .unwrap_or_else(|_| std::path::PathBuf::from("."));
                                                let dest = export_dir.join("bilan_ergotherapie_libertide.pdf");
                                                match crate::fs_util::export_ergonomy_report_pdf(&dest, 30) {
                                                    Ok(()) => {
                                                        self.vault_status_message = Some((t!("kiosk.report_generated", path = dest.display().to_string()).to_string(), false));
                                                        let _ = crate::fs_util::open_path_with_default_app(&dest.to_string_lossy());
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    Err(e) => {
                                                        self.vault_status_message = Some((t!("kiosk.pdf_error", err = e).to_string(), true));
                                                        play_earcon(Earcon::Error);
                                                    }
                                                }
                                            }
                                        });
                                    });
                                ui.add_space(6.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 0. Espaces de travail et dispositions sauvegardées
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new("🗃️ Espaces de travail sauvegardés").size(11.5).color(Color32::WHITE).strong());
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let save_ws_btn = ui.button(egui::RichText::new("💾 Sauvegarder l'espace actuel").strong().color(theme.accent));
                                                let save_ws_id = ui.make_persistent_id("dwell_save_current_workspace_btn");
                                                if make_widget_accessible_and_activated(ui, &save_ws_btn, theme.accent)
                                                    || apply_dwell_to_response(ui, &mut self.dwell_state, save_ws_id, &save_ws_btn)
                                                {
                                                    let new_ws = crate::fs_util::capture_current_workspace(None);
                                                    let mut all_ws = crate::fs_util::load_saved_workspaces();
                                                    all_ws.insert(0, new_ws.clone());
                                                    let _ = crate::fs_util::save_all_workspaces_to_disk(&all_ws);
                                                    self.vault_status_message = Some((format!("Espace « {} » sauvegardé.", new_ws.name), false));
                                                    play_earcon(Earcon::Success);
                                                }
                                            });
                                        });
                                        ui.add_space(4.0);

                                        let all_ws = crate::fs_util::load_saved_workspaces();
                                        if all_ws.is_empty() {
                                            ui.label(egui::RichText::new("Aucun espace sauvegardé. Dites « Laisse tomber pour l'instant » ou cliquez ci-dessus pour préserver vos fenêtres.").size(10.5).italics().color(theme.text_secondary));
                                        } else {
                                            let mut ws_to_restore = None;
                                            let mut ws_to_delete = None;

                                            for ws in &all_ws {
                                                ui.horizontal(|ui| {
                                                    ui.label(egui::RichText::new(format!("📁 {}", ws.name)).size(11.0).color(theme.accent).strong());
                                                    ui.label(egui::RichText::new(format!("({} fenêtre(s) · {})", ws.windows.len(), ws.created_at)).size(10.0).color(theme.text_secondary));

                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let del_btn = ui.small_button("🗑").on_hover_text("Supprimer cet espace de travail");
                                                        let del_id = ui.make_persistent_id(format!("dwell_del_ws_{}", ws.id));
                                                        if make_widget_accessible_and_activated(ui, &del_btn, theme.accent)
                                                            || apply_dwell_to_response(ui, &mut self.dwell_state, del_id, &del_btn)
                                                        {
                                                            ws_to_delete = Some(ws.id.clone());
                                                        }

                                                        let restore_btn = ui.small_button(egui::RichText::new("Restaurer").strong().color(Color32::from_rgb(0, 230, 118)));
                                                        let rest_id = ui.make_persistent_id(format!("dwell_restore_ws_{}", ws.id));
                                                        if make_widget_accessible_and_activated(ui, &restore_btn, theme.accent)
                                                            || apply_dwell_to_response(ui, &mut self.dwell_state, rest_id, &restore_btn)
                                                        {
                                                            ws_to_restore = Some(ws.clone());
                                                        }
                                                    });
                                                });
                                                ui.add_space(2.0);
                                            }

                                            if let Some(ws) = ws_to_restore {
                                                match crate::fs_util::restore_workspace_layout_entry(&ws) {
                                                    Ok(msg) => {
                                                        self.vault_status_message = Some((msg, false));
                                                        play_earcon(Earcon::Success);
                                                    }
                                                    Err(err) => {
                                                        self.vault_status_message = Some((err, true));
                                                        play_earcon(Earcon::Error);
                                                    }
                                                }
                                            }

                                            if let Some(del_id) = ws_to_delete {
                                                let _ = crate::fs_util::delete_saved_workspace(&del_id);
                                                play_earcon(Earcon::Success);
                                            }
                                        }
                                    });

                                ui.add_space(6.0);
                                ui.separator();
                                ui.add_space(6.0);

                                // 1. Clés USB et coffres détectés
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("vault.drives_header")).size(11.0).color(Color32::WHITE).strong());
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let rescan_btn = ui.small_button(t!("vault.rescan_btn")).on_hover_text(t!("vault.rescan_tooltip"));
                                                if rescan_btn.clicked() {
                                                    self.detected_usb_vaults = crate::fs_util::scan_removable_drives_for_vaults();
                                                    play_earcon(Earcon::Navigation);
                                                }
                                            });
                                        });
                                        ui.add_space(4.0);

                                        if self.detected_usb_vaults.is_empty() {
                                            ui.label(egui::RichText::new(t!("vault.no_profiles_found")).size(10.5).italics().color(theme.text_secondary));
                                        } else {
                                            let mut to_load = None;
                                            for (idx, vault_path) in self.detected_usb_vaults.iter().enumerate() {
                                                ui.horizontal(|ui| {
                                                    let fname = vault_path.file_name().and_then(|n| n.to_str()).unwrap_or("profil.vault");
                                                    ui.label(egui::RichText::new(format!("🔑 {fname}")).size(11.0).color(theme.accent).strong());
                                                    ui.label(egui::RichText::new(format!("({})", vault_path.display())).size(9.5).color(theme.text_secondary));
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let load_btn = ui.small_button(egui::RichText::new(t!("vault.import_btn")).strong().color(Color32::from_rgb(0, 230, 118)));
                                                        if load_btn.clicked() {
                                                            to_load = Some(vault_path.clone());
                                                        }
                                                    });
                                                });
                                                if idx + 1 < self.detected_usb_vaults.len() {
                                                    ui.add_space(2.0);
                                                }
                                            }

                                            let enter_in_pwd = ctx.memory(|m| m.has_focus(egui::Id::NULL.with("vault_pwd_input")))
                                                && ctx.input(|i| {
                                                    i.events.iter().any(|ev| match ev {
                                                        egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => true,
                                                        egui::Event::Text(t) if t == "\n" || t == "\r" => true,
                                                        _ => false,
                                                    })
                                                });

                                            if to_load.is_none() && enter_in_pwd {
                                                to_load = self.detected_usb_vaults.first().cloned();
                                            }

                                            if let Some(path) = to_load {
                                                let pwd = self.vault_password_input.trim();
                                                if pwd.is_empty() {
                                                    self.vault_status_message = Some((t!("vault.pin_required_prompt").to_string(), true));
                                                    play_earcon(Earcon::Warning);
                                                } else {
                                                    match crate::fs_util::import_profile_from_vault_file(&path, pwd) {
                                                        Ok(package) => {
                                                            match crate::fs_util::apply_imported_user_profile(&package) {
                                                                Ok(()) => {
                                                                    self.apply_active_disability_presets(ctx);
                                                                    self.vault_status_message = Some((t!("vault.import_success", name = package.profile_name).to_string(), false));
                                                                    play_earcon(Earcon::Success);
                                                                    self.vault_password_input.clear();
                                                                }
                                                                Err(err) => {
                                                                    self.vault_status_message = Some((t!("vault.import_apply_err", err = err).to_string(), true));
                                                                    play_earcon(Earcon::Error);
                                                                }
                                                            }
                                                        }
                                                        Err(err) => {
                                                            self.vault_status_message = Some((t!("vault.decrypt_err", err = err).to_string(), true));
                                                            play_earcon(Earcon::Error);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    });

                                ui.add_space(6.0);

                                // 2. Code PIN ou Mot de passe de chiffrement
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("vault.pwd_header")).size(11.0).color(Color32::WHITE).strong());
                                            let pwd_ph = t!("vault.pwd_placeholder").to_string();
                                            render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("vault_pwd_input"),
                                                &mut self.vault_password_input,
                                                &pwd_ph,
                                                false,
                                                Some(180.0),
                                                None,
                                                !self.vault_show_password,
                                                theme,
                                            );
                                            let eye = if self.vault_show_password { "🔒" } else { "👁" };
                                            if ui.small_button(eye).clicked() {
                                                self.vault_show_password = !self.vault_show_password;
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new(t!("vault.pwd_notice")).size(10.0).italics().color(theme.text_secondary));
                                    });

                                ui.add_space(6.0);

                                // 3. Exporter le profil courant vers un fichier coffre
                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(t!("vault.export_header")).size(11.0).color(Color32::WHITE).strong());
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("vault.profile_name_label")).size(11.0).color(theme.text_secondary));
                                            let pname_ph = t!("vault.profile_name_placeholder").to_string();
                                            render_accessible_input(
                                                ui,
                                                egui::Id::NULL.with("vault_pname_input"),
                                                &mut self.vault_profile_name_input,
                                                &pname_ph,
                                                false,
                                                Some(160.0),
                                                None,
                                                false,
                                                theme,
                                            );

                                            let export_btn = ui.button(egui::RichText::new(t!("vault.export_btn")).strong().color(theme.accent));
                                            if export_btn.clicked() {
                                                let pwd = self.vault_password_input.trim();
                                                if pwd.is_empty() {
                                                    self.vault_status_message = Some((t!("vault.export_pwd_required").to_string(), true));
                                                    play_earcon(Earcon::Warning);
                                                } else {
                                                    let name = self.vault_profile_name_input.trim();
                                                    let clean_name = if name.is_empty() { "MonProfil" } else { name };
                                                    let package = crate::fs_util::bundle_current_user_profile(clean_name);

                                                    let export_dir = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
                                                        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                                                        .unwrap_or_else(|_| std::path::PathBuf::from("."));
                                                    let dest = export_dir.join(format!("{clean_name}.vault"));

                                                    match crate::fs_util::export_profile_to_vault_file(&package, pwd, &dest) {
                                                        Ok(()) => {
                                                            self.vault_status_message = Some((t!("vault.export_success", path = dest.display()).to_string(), false));
                                                            play_earcon(Earcon::Success);
                                                        }
                                                        Err(e) => {
                                                            self.vault_status_message = Some((t!("vault.export_err", err = e).to_string(), true));
                                                            play_earcon(Earcon::Error);
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });

                                if let Some((ref msg, is_err)) = self.vault_status_message {
                                    ui.add_space(4.0);
                                    let col = if is_err { Color32::from_rgb(255, 110, 110) } else { Color32::from_rgb(0, 230, 118) };
                                    ui.label(egui::RichText::new(msg).size(11.0).color(col).strong());
                                }

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let close_btn = ui.button(t!("ui.btn_close"));
                                    let close_id = ui.make_persistent_id("dwell_close_vault_tab");
                                    if make_widget_accessible_and_activated(ui, &close_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_id, &close_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                            SettingsTab::Credits => {
                                ui.label(
                                    egui::RichText::new(t!("credits.title"))
                                        .size(12.0)
                                        .color(theme.accent)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(t!("credits.desc"))
                                        .size(10.5)
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(6.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("credits.app_label")).size(11.0).color(Color32::WHITE).strong());
                                            ui.label(egui::RichText::new(format!("Libertide v{}", env!("CARGO_PKG_VERSION"))).size(11.0).color(theme.accent).strong());
                                        });
                                        ui.add_space(2.0);
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(t!("credits.author_label")).size(11.0).color(Color32::WHITE).strong());
                                            ui.label(egui::RichText::new("anonympins").size(11.0).color(theme.text_primary));
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                            let repo_btn = ui.button(t!("credits.btn_github"));
                                            let repo_id = ui.make_persistent_id("dwell_open_github_repo");
                                            if make_widget_accessible_and_activated(ui, &repo_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, repo_id, &repo_btn)
                                            {
                                                crate::automation::open_browser_smart("https://github.com/anonympins/libertide");
                                            }

                                            let changelog_btn = ui.button(t!("credits.btn_changelog"));
                                            let changelog_id = ui.make_persistent_id("dwell_open_github_changelog");
                                            if make_widget_accessible_and_activated(ui, &changelog_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, changelog_id, &changelog_btn)
                                            {
                                                let cached_content = crate::floating_window::CHANGELOG_CACHE.lock().ok().and_then(|g| g.clone());
                                                let initial_text = cached_content.unwrap_or_else(|| t!("credits.changelog_loading").to_string());

                                                if let Some(card) = self.floating_cards.iter_mut().find(|c| c.id == "card_changelog") {
                                                    card.open = true;
                                                    if let crate::floating_window::FloatingContentType::Markdown { ref mut text } = card.content {
                                                        if text.is_empty() || *text == t!("credits.changelog_loading") {
                                                            *text = initial_text;
                                                        }
                                                    }
                                                } else {
                                                    self.floating_cards.push(crate::floating_window::FloatingCard::new(
                                                        "card_changelog",
                                                        t!("credits.changelog_title"),
                                                        crate::floating_window::FloatingContentType::Markdown { text: initial_text },
                                                    ));
                                                }
                                                crate::floating_window::update_open_floating_cards(&self.floating_cards);
                                                crate::floating_window::fetch_changelog_async(ctx.clone());
                                                play_earcon(Earcon::Success);
                                            }

                                            let issues_btn = ui.button(t!("credits.btn_issues"));
                                            let issues_id = ui.make_persistent_id("dwell_open_github_issues");
                                            if make_widget_accessible_and_activated(ui, &issues_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, issues_id, &issues_btn)
                                            {
                                                crate::automation::open_browser_smart("https://github.com/anonympins/libertide/issues");
                                            }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(t!("credits.tech_title"))
                                        .size(11.5)
                                        .color(Color32::WHITE)
                                        .strong(),
                                );
                                ui.add_space(2.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(t!("credits.tech_lang")).size(10.5).color(theme.text_secondary));
                                        ui.label(egui::RichText::new(t!("credits.tech_models")).size(10.5).color(theme.text_secondary));
                                        ui.label(egui::RichText::new(t!("credits.tech_aac")).size(10.5).color(theme.text_secondary));
                                        ui.label(egui::RichText::new(t!("credits.tech_gaze_bci")).size(10.5).color(theme.text_secondary));
                                    });

                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(6.0);

                                ui.label(
                                    egui::RichText::new(t!("credits.bug_report_title"))
                                        .size(11.5)
                                        .color(Color32::WHITE)
                                        .strong(),
                                );
                                ui.add_space(2.0);

                                egui::Frame::new()
                                    .fill(theme.control_bg)
                                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        let log_path = crate::logger::get_log_file_path();

                                        ui.label(egui::RichText::new(t!("credits.log_location", path = log_path.display())).size(10.0).color(theme.text_secondary));
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);

                                            let report_bug_btn = ui.button(egui::RichText::new(t!("credits.btn_report_bug")).strong().color(theme.accent));
                                            let report_bug_id = ui.make_persistent_id("dwell_report_bug_btn");
                                            if make_widget_accessible_and_activated(ui, &report_bug_btn, theme.accent)
                                                || apply_dwell_to_response(ui, &mut self.dwell_state, report_bug_id, &report_bug_btn)
                                            {
                                                crate::automation::open_browser_smart("https://github.com/anonympins/libertide/issues/new");
                                            }

                                            let open_log_btn = ui.button(t!("credits.btn_open_log"));
                                        let open_log_id = ui.make_persistent_id("dwell_open_log_file_btn");
                                        if make_widget_accessible_and_activated(ui, &open_log_btn, theme.accent)
                                            || apply_dwell_to_response(ui, &mut self.dwell_state, open_log_id, &open_log_btn)
                                        {
                                            let view_path = std::env::temp_dir().join("libertide_view.log");
                                            let target_path = if log_path.exists() && std::fs::copy(&log_path, &view_path).is_ok() {
                                                view_path
                                            } else if !log_path.exists() {
                                                let _ = std::fs::write(&log_path, format!("--- Démarrage de Libertide (v{}) ---\n", env!("CARGO_PKG_VERSION")));
                                                log_path
                                            } else {
                                                log_path
                                            };
                                            let _ = crate::fs_util::open_path_with_default_app(&target_path.to_string_lossy());
                                            play_earcon(Earcon::Success);
                                        }
                                        });
                                    });

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let close_btn = ui.button(t!("ui.btn_close"));
                                    let close_id = ui.make_persistent_id("dwell_close_credits_tab");
                                    if make_widget_accessible_and_activated(ui, &close_btn, theme.accent)
                                        || apply_dwell_to_response(ui, &mut self.dwell_state, close_id, &close_btn)
                                    {
                                        self.show_api_key_modal = false;
                                    }
                                });
                            }
                        }
                    });
            });
    }
}