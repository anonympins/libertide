use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::automation::*;
use crate::overlay::*;
use crate::types::*;
use crate::keyboard_hook::*;
use crate::ui;
use crate::window_util::*;
use crate::overlay::play_earcon_spatial;
use crate::OverlayApp;
use crate::fs_util::{write_env_var_to_file};
use crate::tts::sanitize_for_tts;

static PROACTIVE_CHANGE_STATE: Mutex<Option<(isize, usize, Instant)>> = Mutex::new(None);

/// Calcule un pseudo-identifiant de fenêtre négatif stable pour une fenêtre volante
pub fn floating_card_pseudo_id(card_id: &str) -> isize {
    use std::hash::{Hash, Hasher};
    let mut s = std::collections::hash_map::DefaultHasher::new();
    card_id.hash(&mut s);
    -(200_000 + ((s.finish() & 0x7FFF_FFFF) as isize))
}

pub static AUDITORY_SCANNING_ENABLED: AtomicBool = AtomicBool::new(true);
pub static PREDICTIVE_SCANNING_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn is_auditory_scanning_enabled() -> bool {
    AUDITORY_SCANNING_ENABLED.load(Ordering::Relaxed)
}

pub fn set_auditory_scanning_enabled(enabled: bool) {
    AUDITORY_SCANNING_ENABLED.store(enabled, Ordering::Relaxed);
    let val_str = if enabled { "true" } else { "false" };
    let _ = write_env_var_to_file(".env", "AUDITORY_SCANNING_ENABLED", val_str);
    std::env::set_var("AUDITORY_SCANNING_ENABLED", val_str);
}

pub fn is_predictive_scanning_enabled() -> bool {
    PREDICTIVE_SCANNING_ENABLED.load(Ordering::Relaxed)
}

pub fn set_predictive_scanning_enabled(enabled: bool) {
    PREDICTIVE_SCANNING_ENABLED.store(enabled, Ordering::Relaxed);
    let val_str = if enabled { "true" } else { "false" };
    let _ = write_env_var_to_file(".env", "PREDICTIVE_SCANNING_ENABLED", val_str);
    std::env::set_var("PREDICTIVE_SCANNING_ENABLED", val_str);
}

impl OverlayApp {
    pub const BADGES_CHUNK_SIZE: usize = 150;

    /// Réordonne de façon prédictive les cibles pour réduire jusqu'à 60% le nombre d'impulsions
    pub fn reorder_targets_predictively(
        targets: &mut [NumberedElementTarget],
        win_title: &str,
        apply_llm: bool,
    ) {
        if targets.len() <= 2 || !is_predictive_scanning_enabled() {
            return;
        }

        // Étape 1 : Heuristique réflexe instantanée (0 ms)
        for t in targets.iter_mut() {
            let lower = t.name.to_lowercase();
            let mut score = 0.0f32;

            // 1. Consentement cookies et popups bloquantes (priorité absolue)
            if lower.contains("tout accepter") || lower.contains("accepter tout") || lower.contains("j'accepte") || lower == "accepter" {
                score += 100.0;
            } else if lower.contains("continuer sans accepter") || lower.contains("refuser tout") || lower.contains("tout refuser") {
                score += 80.0;
            } else if lower == "fermer" || lower == "close" || lower == "ignorer" || lower == "passer" {
                score += 50.0;
            }

            // 2. Boutons d'action principale et validation de formulaires
            if t.role == "bouton" || t.role == "button" {
                if lower.contains("valider") || lower.contains("envoyer") || lower.contains("confirmer") || lower.contains("submit") || lower.contains("rechercher") {
                    score += 60.0;
                } else if lower.contains("suivant") || lower.contains("continuer") || lower.contains("connexion") || lower.contains("se connecter") {
                    score += 45.0;
                } else if lower.contains("play") || lower.contains("lecture") || lower.contains("direct") || lower.contains("écouter") {
                    score += 55.0;
                } else {
                    score += 10.0;
                }
            } else if t.role == "champ de saisie" || t.role == "zone de texte" {
                score += 25.0;
            }

            t.prediction_score = score;
        }

        // Étape 2 : Prédiction sémantique par le LLM local (si activé)
        if apply_llm {
            let summary: Vec<(&str, &str, usize)> = targets
                .iter()
                .map(|t| (t.role.as_str(), t.name.as_str(), t.index))
                .collect();

            let predicted_priority_ids = crate::local_llm::predict_target_priorities(win_title, &summary);
            for (boost_rank, &p_idx) in predicted_priority_ids.iter().enumerate() {
                if let Some(target) = targets.iter_mut().find(|t| t.index == p_idx) {
                    // Bonus décroissant : 150 pour le 1er choix LLM, 120 pour le 2nd, etc.
                    let bonus = 150.0 - (boost_rank as f32 * 30.0).min(90.0);
                    target.prediction_score += bonus;
                }
            }
        }

        // Étape 3 : Tri stable par score décroissant puis réindexation de 1 à N
        targets.sort_by(|a, b| {
            b.prediction_score
                .partial_cmp(&a.prediction_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        for (i, t) in targets.iter_mut().enumerate() {
            t.index = i + 1;
        }
    }

    /// Construit une annonce vocale complète incluant l'indice du badge, le rôle, le nom et la valeur éventuelle
    pub fn build_auditory_scan_announcement(target: &NumberedElementTarget) -> String {
        Self::build_auditory_scan_announcement_with_prefix(None, target)
    }

    pub fn build_auditory_scan_announcement_with_prefix(
        prefix: Option<&str>,
        target: &NumberedElementTarget,
    ) -> String {
        let role_label = match target.role.as_str() {
            "bouton" | "button" => t!("roles.button").to_string(),
            "lien" | "link" => t!("roles.link").to_string(),
            "champ de saisie" | "input" => t!("roles.input").to_string(),
            "zone de texte" | "textarea" => t!("roles.textarea").to_string(),
            "onglet" | "tab" => t!("roles.tab").to_string(),
            "lecture textuelle" => t!("roles.text_reader").to_string(),
            "étiquette" | "label" => t!("roles.label").to_string(),
            "visuel (ocr)" | "ocr" => t!("roles.ocr").to_string(),
            "case à cocher" | "checkbox" => t!("roles.checkbox").to_string(),
            "liste déroulante" | "select" | "combobox" => t!("roles.combobox").to_string(),
            "curseur" | "slider" => t!("roles.slider").to_string(),
            "lecteur multimédia" | "media" => t!("roles.media").to_string(),
            s if s.contains("qwen") || s.contains("vlm") => t!("roles.vlm").to_string(),
            other => other.to_string(),
        };

        let effective_name = if target.role == "fenêtre" && !is_human_friendly_window_title(&target.name) {
            #[cfg(windows)]
            {
                let wid = target.window_id.unwrap_or(0);
                let (_pid, exe_name) = get_window_process_info(windows::Win32::Foundation::HWND(wid as _));
                let resolved = resolve_human_friendly_window_title(&target.name, &exe_name);
                if !resolved.trim().is_empty() {
                    resolved
                } else if !exe_name.trim().is_empty() {
                    exe_name.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()
                } else {
                    "Fenêtre".to_string()
                }
            }
            #[cfg(not(windows))]
            {
                "Fenêtre".to_string()
            }
        } else {
            target.name.trim().to_string()
        };

        let clean_val = target.value.trim();
        let target_desc = if effective_name.is_empty() {
            t!("commands.target_desc_role", index = target.index, role = role_label).to_string()
        } else if clean_val.is_empty() {
            t!("commands.target_desc_name_role", index = target.index, name = effective_name, role = role_label).to_string()
        } else {
            t!("commands.target_desc_full", index = target.index, name = effective_name, role = role_label, value = clean_val).to_string()
        };

        if let Some(p) = prefix {
            let p_clean = p.trim();
            if !p_clean.is_empty() { format!("{p_clean} {target_desc}") } else { target_desc }
        } else {
            target_desc
        }
    }

    pub fn narrate_numbered_target(&mut self, target: &NumberedElementTarget) {
        self.narrate_numbered_target_with_prefix(None, target);
    }

    pub fn narrate_numbered_target_with_prefix(&mut self, prefix: Option<&str>, target: &NumberedElementTarget) {
        #[cfg(windows)]
        {
            if let Some(wid) = target.window_id {
                let hwnd = windows::Win32::Foundation::HWND(wid as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    restore_if_iconic(hwnd);
                }
            }
            focus_element_target(target);
            set_global_cursor_pos(target.click_x, target.click_y);
        }
        #[cfg(not(windows))]
        {
            focus_element_target(target);
            set_global_cursor_pos(target.click_x, target.click_y);
        }
        self.hover_last_cursor_pos = Some((target.click_x, target.click_y));
        self.hover_cursor_still_since = Instant::now();

        // Retour audio 3D binaural spatialisé (découplé sur canal audio autonome)
        let cx = target.click_x;
        let cy = target.click_y;
        std::thread::spawn(move || {
            play_earcon_spatial(Earcon::Navigation, cx, cy);
        });

        let speech = Self::build_auditory_scan_announcement_with_prefix(prefix, target);
        if !speech.trim().is_empty() {
            self.status = AgentStatus::Speaking;
            let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&speech)));
        }
    }

    pub fn sync_switch_access_overlays(&self) {
        if self.switch_access_mode {
            let active_wid = self.switch_active_window_id.unwrap_or(0);
            self.notify_proactive_interface_change(active_wid, self.numbered_targets.len());
            match self.switch_step {
                SwitchAccessStep::Windows => {
                    let focused_idx = Some(self.switch_focus_index + 1);
                    if !self.switch_zones.is_empty() {
                        let zone_infos: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
                            ZoneOverlayInfo {
                                index: i + 1,
                                title: z.title.clone(),
                                rect: z.rect,
                                is_focused: false,
                            }
                        }).collect();
                        draw_screen_zones_and_targets(&zone_infos, &self.numbered_targets, self.zoom_factor, focused_idx);
                    } else {
                        draw_screen_numbered_badges(&self.numbered_targets, self.zoom_factor, focused_idx);
                    }
                }
                SwitchAccessStep::Zones => {
                    if !self.switch_zones.is_empty() {
                        let num_zones = self.switch_zones.len();
                        let zone_infos: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
                            ZoneOverlayInfo {
                                index: i + 1,
                                title: z.title.clone(),
                                rect: z.rect,
                                is_focused: (self.switch_focus_index % num_zones) == i,
                            }
                        }).collect();
                    draw_screen_zones_and_targets(&zone_infos, &self.numbered_targets, self.zoom_factor, None);
                    } else if !self.numbered_targets.is_empty() {
                        let focused_idx = self.numbered_targets.first().map(|t| t.index);
                        draw_screen_numbered_badges(&self.numbered_targets, self.zoom_factor, focused_idx);
                    } else {
                        clear_screen_numbered_badges();
                    }
                }
                SwitchAccessStep::Elements => {
                    let focused_target = self.numbered_targets.get(self.switch_focus_index % self.numbered_targets.len().max(1));
                    let focused_idx = focused_target.map(|t| t.index);
                    let focused_border = focused_target.map(|t| (t.rect, t.role == "lecture textuelle"));
                    let active_zone_opt = self.switch_active_zone_index.and_then(|idx| self.switch_zones.get(idx));
                    let chunk_start = self.numbered_chunk_offset.min(self.numbered_targets.len());
                    let chunk_end = (chunk_start + 50).min(self.numbered_targets.len());
                    let visible_targets = if self.numbered_targets.len() > 50 {
                        &self.numbered_targets[chunk_start..chunk_end]
                    } else {
                        &self.numbered_targets[..]
                    };

                    set_overlay_focused_border(focused_border);

                    if let Some(zone) = active_zone_opt {
                        let zone_info = vec![ZoneOverlayInfo {
                            index: self.switch_active_zone_index.unwrap_or(0) + 1,
                            title: zone.title.clone(),
                            rect: zone.rect,
                            is_focused: true,
                        }];
                        draw_screen_zones_and_targets(&zone_info, visible_targets, self.zoom_factor, focused_idx);
                    } else if !visible_targets.is_empty() {
                        draw_screen_numbered_badges(visible_targets, self.zoom_factor, focused_idx);
                    } else {
                        clear_screen_numbered_badges();
                    }
                }
            }
        } else {
            clear_screen_numbered_badges();
        }
    }

    /// Notifie de manière proactive les changements d'interface avec un debounce anti-surcharge
    pub fn notify_proactive_interface_change(&self, window_id: isize, new_count: usize) {
        if !self.switch_access_mode || new_count == 0 {
            return;
        }

        const PROACTIVE_DEBOUNCE_SECS: u64 = 2;
        let should_notify = {
            let mut guard = PROACTIVE_CHANGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((prev_win, prev_count, last_time)) = *guard {
                if prev_win == window_id && prev_count == new_count {
                    false
                } else if last_time.elapsed() < Duration::from_secs(PROACTIVE_DEBOUNCE_SECS) {
                    false
                } else {
                    *guard = Some((window_id, new_count, Instant::now()));
                    true
                }
            } else {
                *guard = Some((window_id, new_count, Instant::now()));
                true
            }
        };

        if should_notify {
            play_earcon(Earcon::Navigation);
            if is_auditory_scanning_enabled() && self.status != AgentStatus::Speaking {
                let msg = format!("Interface actualisée : {} éléments disponibles.", new_count);
                let _ = self.tts_sender.send(TtsCommand::Enqueue(sanitize_for_tts(&msg)));
            }
            if crate::audio_player::is_auditory_beacon_map_enabled() && !self.numbered_targets.is_empty() {
                crate::window_util::trigger_screen_auditory_beacon_sweep(&self.numbered_targets);
            }
        }
    }

    /// Fait défiler le plus grand contenu principal scrollable (dans la fenêtre active ou Libertide),
    /// qu'il possède le focus ou non.
    pub fn scroll_main_content(&mut self, scroll_down: bool) {
        self.stop_speaking();

        let target_wid = self.switch_active_window_id
            .or(self.numbered_last_hwnd)
            .unwrap_or_else(|| self.get_libertide_window_id());

        let is_libertide = self.is_libertide_window_id(target_wid);
        let floating_card_match = self.find_floating_card_by_window_id(target_wid).cloned();

        if is_libertide {
            if let Some(ctx) = crate::automation::get_egui_context() {
                let delta_y = if scroll_down { -120.0 } else { 120.0 };
                ctx.input_mut(|i| {
                    i.events.push(eframe::egui::Event::MouseWheel {
                        unit: eframe::egui::MouseWheelUnit::Line,
                        delta: eframe::egui::vec2(0.0, delta_y),
                        modifiers: eframe::egui::Modifiers::NONE,
                        phase: eframe::egui::TouchPhase::Move,
                        source: eframe::egui::MouseWheelSource::Wheel,
                    });
                });
                ctx.request_repaint();
            }
        } else if let Some(ref card) = floating_card_match {
            if let Some(ctx) = crate::automation::get_egui_context() {
                let vp_id = eframe::egui::ViewportId::from_hash_of(&card.id);
                let delta_y = if scroll_down { -120.0 } else { 120.0 };
                ctx.input_mut_for(vp_id, |i| {
                    i.events.push(eframe::egui::Event::MouseWheel {
                        unit: eframe::egui::MouseWheelUnit::Line,
                        delta: eframe::egui::vec2(0.0, delta_y),
                        modifiers: eframe::egui::Modifiers::NONE,
                        phase: eframe::egui::TouchPhase::Move,
                        source: eframe::egui::MouseWheelSource::Wheel,
                    });
                });
                ctx.request_repaint_of(vp_id);
            }
        } else {
            #[cfg(windows)]
            {
                let hwnd = windows::Win32::Foundation::HWND(target_wid as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    crate::ui::scroll_largest_content_in_window(hwnd, scroll_down);
                }
            }
            #[cfg(not(windows))]
            {
                crate::ui::scroll_largest_content_in_window(target_wid, scroll_down);
            }
        }

        clear_screen_numbered_badges();
        self.numbered_last_refresh = Instant::now() - Duration::from_millis(2200);

        play_earcon(Earcon::Navigation);
    }

    pub fn click_numbered_target_by_index(&mut self, idx: usize) {
        self.stop_speaking();

        // 1. Chercher en priorité absolue la cible directement parmi les cibles affichées
        let mut found_target = self.numbered_targets.iter().find(|t| t.index == idx).cloned();

        // 2. Si non trouvée dans la zone active courante, chercher dans l'ensemble des zones de la fenêtre
        if found_target.is_none() {
            for (z_idx, zone) in self.switch_zones.iter().enumerate() {
                if let Some(t) = zone.targets.iter().find(|t| t.index == idx) {
                    found_target = Some(t.clone());
                    self.switch_active_zone_index = Some(z_idx);
                    break;
                }
            }
        }

        // 3. Repli : si AUCUNE cible ne porte ce numéro et qu'on est en sélection de zone ou de fenêtre,
        // alors seulement le numéro sert à basculer vers la zone correspondante
        if found_target.is_none() && self.switch_access_mode && (self.switch_step == SwitchAccessStep::Zones || self.switch_step == SwitchAccessStep::Windows) {
            if idx >= 1 && idx <= self.switch_zones.len() {
                self.select_switch_zone(idx - 1);
                return;
            }
        }

        if let Some(target) = found_target {
            if self.switch_step == SwitchAccessStep::Zones {
                self.switch_step = SwitchAccessStep::Elements;
            }
            if target.role == "fenêtre" {
                if let Some(wid) = target.window_id {
                    self.switch_active_window_id = Some(wid);
                    self.transition_to_zones_for_window(wid, &target.name);
                    return;
                }
            }

            if let Ok(mut g) = crate::eyetracking::LAST_GROUND_TRUTH_CLICK.lock() {
                *g = Some(((target.click_x, target.click_y), Instant::now()));
            }

            if let Some(wid) = target.window_id {
                if self.is_libertide_window_id(wid) || self.find_floating_card_by_window_id(wid).is_some() {
                    self.handle_libertide_target_action(&target);
                    if self.switch_access_mode {
                        if let Some(card_id) = self.find_floating_card_by_window_id(wid).map(|c| c.id.clone()) {
                            self.setup_floating_card_navigation_zones(&card_id);
                            let zone_info: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
                                ZoneOverlayInfo {
                                    index: i + 1,
                                    title: z.title.clone(),
                                    rect: z.rect,
                                    is_focused: true,
                                }
                            }).collect();
                            draw_screen_zones_and_targets(&zone_info, &self.numbered_targets, self.zoom_factor, Some(1));
                        }
                    }
                    return;
                }
            }

            self.numbered_targets.clear();
            self.switch_zones.clear();
            self.switch_active_zone_index = None;
            clear_screen_numbered_badges();
            #[cfg(windows)]
            {
                if let Some(wid) = target.window_id {
                    let hwnd = windows::Win32::Foundation::HWND(wid as _);
                    if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                        force_foreground_window(hwnd);
                        restore_if_iconic(hwnd);
                    }
                }
                let pt = windows::Win32::Foundation::POINT { x: target.click_x, y: target.click_y };
                unsafe {
                    let target_child = windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(pt);
                    if !target_child.is_invalid() {
                        let root = windows::Win32::UI::WindowsAndMessaging::GetAncestor(
                            target_child,
                            windows::Win32::UI::WindowsAndMessaging::GA_ROOT,
                        );
                        let top_hwnd = if !root.is_invalid() { root } else { target_child };
                        force_foreground_window(top_hwnd);
                        restore_if_iconic(top_hwnd);
                    }
                }
                let mut uia_elem = None;
                let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
                if let Ok(automation) = unsafe {
                    windows::Win32::System::Com::CoCreateInstance::<_, windows::Win32::UI::Accessibility::IUIAutomation>(
                        &windows::Win32::UI::Accessibility::CUIAutomation,
                        None,
                        windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                    )
                } {
                    if let Ok(elem) = unsafe { automation.ElementFromPoint(pt) } {
                        uia_elem = Some(elem);
                    }
                }
                ui::click_element(target.click_x, target.click_y, uia_elem.as_ref(), None);
            }
            #[cfg(not(windows))]
            {
                clear_screen_numbered_badges();
                ui::click_element(target.click_x, target.click_y, None, None);
            }
            if target.role == "champ de saisie" || target.role == "zone de texte" {
                IS_EXTERNAL_TEXT_INPUT_FOCUSED.store(true, Ordering::SeqCst);
                self.dictation_mode = true;
                self.dictation_origin_target = Some(target.clone());
                IS_DICTATION_ACTIVE.store(true, Ordering::SeqCst);
                self.continuous_mode = true;
                if let Ok(mut guard) = LAST_FOCUSED_RECT.lock() {
                    *guard = Some(target.rect);
                }
            }
            let t_cx = target.click_x;
            let t_cy = target.click_y;
            std::thread::spawn(move || {
                play_earcon_spatial(Earcon::Success, t_cx, t_cy);
            });
            let target_desc = if !target.name.is_empty() {
                t!("commands.click_target_named", index = idx, name = target.name).to_string()
            } else {
                t!("commands.click_target_num", index = idx).to_string()
            };
            self.chat_history.push(ChatEntry {
                role: ChatRole::Agent,
                text: target_desc.clone(),
                timestamp: current_time_str(),
                quick_suggestions: vec![QuickSuggestionItem::Text(t!("commands.close_badges").to_string())],
                screen_size_kb: None,
                attached_file: None,
            });
            let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&target_desc)));

            self.switch_focus_index = 0;

            // Régénération automatique des numéros/badges après le clic pour enchaîner
            if self.switch_access_mode {
                #[cfg(windows)]
                {
                    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                    let target_hwnd = if !fg.0.is_null() && !is_window_hung(fg) {
                        fg.0 as isize
                    } else {
                        target.window_id.unwrap_or(0)
                    };
                    if target_hwnd != 0 {
                        self.refresh_numbered_targets_for_window(target_hwnd);

                        // Ré-échantillonnage différé pour capturer les menus déroulants après leur animation d'ouverture
                        let req_tx = self.targets_request_tx.clone();
                        self.scan_sequence_counter += 1;
                        let follow_up_seq = self.scan_sequence_counter;
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(180));
                            let req = TargetsScanRequest {
                                hwnd: target_hwnd,
                                win_rect: None,
                                previous: Vec::new(),
                                sequence: follow_up_seq,
                            };
                            let _ = req_tx.send(req);
                        });
                    }
                }
                #[cfg(not(windows))]
                {
                    self.refresh_numbered_targets_for_window(0);
                }
            }
        } else {
            let max_idx = self.numbered_targets.iter().map(|t| t.index).max()
                .unwrap_or(0);
            play_earcon(Earcon::Error);
            let msg = if max_idx > 0 {
                t!("commands.target_not_found_range", index = idx, max = max_idx).to_string()
            } else {
                t!("commands.target_not_found_none", index = idx).to_string()
            };
            self.chat_history.push(ChatEntry {
                role: ChatRole::Agent,
                text: msg.clone(),
                timestamp: current_time_str(),
                quick_suggestions: vec![QuickSuggestionItem::Text(t!("commands.close_badges").to_string())],
                screen_size_kb: None,
                attached_file: None,
            });
            let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&msg)));
        }
    }

    /// Démarre le mode survol / switch access au niveau du défilement des fenêtres (niveau 1)
    pub fn start_switch_windows_navigation(&mut self) {
        let is_return = self.switch_step == SwitchAccessStep::Zones
            || self.switch_step == SwitchAccessStep::Elements;
        let prefix = if is_return {
            Some("Retour aux fenêtres")
        } else {
            None
        };
        self.start_switch_windows_navigation_with_prefix(prefix);
    }

    /// Peuple la liste des fenêtres candidates en incluant la fenêtre principale et toutes les sous-fenêtres volantes ouvertes
    pub fn populate_switch_windows(&mut self) {
        self.switch_windows = collect_switch_candidate_windows();

        let overlay_id = self.get_libertide_window_id();
        let (win_x, win_y, win_w, win_h) = {
            let p = self.window_pos.unwrap_or(eframe::egui::pos2(100.0, 100.0));
            (p.x as i32, p.y as i32, self.current_win_w as i32, self.current_win_h as i32)
        };
        if !self.switch_windows.iter().any(|w| w.id == overlay_id) {
            self.switch_windows.insert(0, SwitchWindowTarget {
                id: overlay_id,
                title: "Libertide".to_string(),
                click_x: win_x + win_w / 2,
                click_y: win_y + 20,
                rect: [win_x, win_y, win_x + win_w, win_y + win_h],
            });
        }

        // 1. Insertion des sous-fenêtres volantes Libertide immédiatement après la fenêtre Libertide
        let mut libertide_cards = Vec::new();
        for (c_idx, card) in self.floating_cards.iter().enumerate() {
            if !card.open {
                continue;
            }
            let pseudo_id = floating_card_pseudo_id(&card.id);
            if !self.switch_windows.iter().any(|w| w.id == pseudo_id) {
                let card_target = self.build_floating_card_window_target(card, c_idx);
                libertide_cards.push(card_target);
            }
        }

        if let Some(pos) = self.switch_windows.iter().position(|w| w.id == overlay_id) {
            for (i, card_target) in libertide_cards.into_iter().enumerate() {
                self.switch_windows.insert(pos + 1 + i, card_target);
            }
        } else {
            self.switch_windows.extend(libertide_cards);
        }

        // 2. Regroupement hiérarchique sous Windows : placer les dialogues/sous-fenêtres possédés juste après leur propriétaire
        #[cfg(windows)]
        {
            use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_OWNER};
            let mut reordered: Vec<SwitchWindowTarget> = Vec::with_capacity(self.switch_windows.len());
            let mut placed_ids = std::collections::HashSet::new();

            // Insérer d'abord les fenêtres principales et insérer immédiatement derrière leurs boîtes de dialogue possédées
            for w in &self.switch_windows {
                if placed_ids.contains(&w.id) {
                    continue;
                }
                let is_owned = if w.id > 0 {
                    let hwnd = windows::Win32::Foundation::HWND(w.id as _);
                    let owner = unsafe { GetWindow(hwnd, GW_OWNER) }
                        .unwrap_or(windows::Win32::Foundation::HWND(std::ptr::null_mut()));
                    !owner.0.is_null() && self.switch_windows.iter().any(|candidate| candidate.id == (owner.0 as isize))
                } else {
                    false
                };

                if !is_owned {
                    reordered.push(w.clone());
                    placed_ids.insert(w.id);

                    // Rechercher toutes les sous-fenêtres/dialogues appartenant à cette fenêtre principale
                    for child in &self.switch_windows {
                        if child.id > 0 && !placed_ids.contains(&child.id) {
                            let child_hwnd = windows::Win32::Foundation::HWND(child.id as _);
                            let owner = unsafe { GetWindow(child_hwnd, GW_OWNER) }
                                .unwrap_or(windows::Win32::Foundation::HWND(std::ptr::null_mut()));
                            if !owner.0.is_null() && owner.0 as isize == w.id {
                                reordered.push(child.clone());
                                placed_ids.insert(child.id);
                            }
                        }
                    }
                }
            }

            // Ajouter les éventuels orphelins restants
            for w in &self.switch_windows {
                if !placed_ids.contains(&w.id) {
                    reordered.push(w.clone());
                }
            }
            self.switch_windows = reordered;
        }
    }

    pub fn start_switch_windows_navigation_with_prefix(&mut self, prefix: Option<&str>) {
        self.switch_step = SwitchAccessStep::Windows;
        crate::keyboard_hook::set_hover_mode_active(true);
        crate::keyboard_hook::set_subwindow_key_input_enabled(false);
        self.populate_switch_windows();
        self.switch_auto_scroll = self.is_single_switch_mode();
        self.switch_active_zone_index = None;
        self.switch_zones.clear();
        self.numbered_targets.clear();
        clear_screen_numbered_badges();
        self.switch_last_tick = Instant::now();

        // Balayage sonore spatial initial pour donner la carte mentale de l'écran
        if crate::audio_player::is_auditory_beacon_map_enabled() {
            trigger_windows_auditory_beacon_sweep(&self.switch_windows);
        }

        let is_coming_from_libertide = self.switch_active_window_id.map_or(false, |wid| {
            self.is_libertide_or_floating_card(wid)
        });

        let start_idx = if is_coming_from_libertide {
            self.find_first_external_window_index().unwrap_or(0)
        } else if let Some(cur_id) = self.switch_active_window_id.or(self.numbered_last_hwnd) {
            self.switch_windows.iter().position(|w| w.id == cur_id).unwrap_or(0)
        } else {
            self.find_first_external_window_index().unwrap_or(0)
        };

        self.focus_switch_window_step_with_prefix(start_idx, prefix);
    }

    /// Focalise et annonce une fenêtre candidate à l'index donné dans le défilement des fenêtres
    pub fn focus_switch_window_step(&mut self, index: usize) {
        self.focus_switch_window_step_with_prefix(index, None);
    }

    pub fn focus_switch_window_step_with_prefix(&mut self, index: usize, prefix: Option<&str>) {
        if self.switch_windows.is_empty() {
            return;
        }
        let num_windows = self.switch_windows.len();
        self.switch_focus_index = index % num_windows;
        let cur_win = self.switch_windows[self.switch_focus_index].clone();
        self.switch_last_tick = Instant::now() + Duration::from_millis(1800);
        self.last_switch_input = Instant::now();
        self.hover_controls_speech_enabled = true;
        self.hover_physical_mouse_moved = false;
        self.switch_auto_scroll = self.is_single_switch_mode();

        self.switch_active_window_id = Some(cur_win.id);
        self.numbered_last_hwnd = Some(cur_win.id);
        self.switch_zones.clear();
        self.switch_active_zone_index = None;

        let is_libertide = self.is_libertide_window_id(cur_win.id);
        let floating_card_match = self.find_floating_card_by_window_id(cur_win.id).cloned();

        if !is_libertide && floating_card_match.is_none() {
            self.refresh_numbered_targets_for_window(cur_win.id);
        }

        #[cfg(windows)]
        let effective_title = {
            if is_libertide {
                "Libertide".to_string()
            } else if let Some(ref card) = floating_card_match {
                format!("Sous-fenêtre : {}", card.title)
            } else {
            let hwnd = windows::Win32::Foundation::HWND(cur_win.id as _);
            let mut class_buf = [0u16; 256];
            let class_len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut class_buf) };
            let class_name = if class_len > 0 {
                String::from_utf16_lossy(&class_buf[..class_len as usize])
            } else {
                String::new()
            };
            let (_pid, exe_name) = get_window_process_info(hwnd);

            // 1. Tenter la récupération spécialisée (navigateurs web, onglets actifs)
            let mut title = fetch_window_display_title(hwnd, &exe_name, &class_name);

            // 2. Repli sur le titre capturé lors de l'énumération initiale
            if title.trim().is_empty() && !cur_win.title.trim().is_empty() {
                title = cur_win.title.clone();
            }

            // 3. Repli direct via l'API Win32 GetWindowTextW
            if title.trim().is_empty() {
                let mut text_buf = [0u16; 512];
                let text_len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut text_buf) };
                if text_len > 0 {
                    title = String::from_utf16_lossy(&text_buf[..text_len as usize]);
                }
            }

            // 4. Résolution d'un nom lisible et convivial si le titre est vide ou technique
            if title.trim().is_empty() || !is_human_friendly_window_title(&title) {
                let resolved = resolve_human_friendly_window_title(&title, &exe_name);
                if !resolved.trim().is_empty() {
                    title = resolved;
                }
            }

            // 5. Repli sur le nom de l'exécutable (ex: "Code", "Discord", "Notepad")
            if title.trim().is_empty() && !exe_name.trim().is_empty() {
                title = exe_name
                    .trim_end_matches(".exe")
                    .trim_end_matches(".EXE")
                    .to_string();
            }

            // 6. Repli de dernier recours
            if title.trim().is_empty() {
                title = "Fenêtre".to_string();
            }

            title
            }
        };
        #[cfg(not(windows))]
        let effective_title = if !cur_win.title.trim().is_empty() {
            cur_win.title.clone()
        } else {
            "Fenêtre".to_string()
        };

        if is_libertide {
            self.setup_libertide_navigation_zones();
        } else if let Some(ref card) = floating_card_match {
            self.setup_floating_card_navigation_zones(&card.id);
        } else if let Some(cached) = self.window_analysis_cache.get(&cur_win.id).cloned() {
            self.switch_zones = cached.zones;
        } else {
            let (_, fallback_zones) = build_fallback_navigation_zones(&effective_title, &[]);
            self.switch_zones = fallback_zones;
        }

        let zone_infos: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
            ZoneOverlayInfo {
                index: i + 1,
                title: z.title.clone(),
                rect: z.rect,
                is_focused: false,
            }
        }).collect();

        if is_libertide || floating_card_match.is_some() {
            self.is_hidden = false;
            clear_screen_numbered_badges();
            #[cfg(windows)]
            {
                let hwnd = windows::Win32::Foundation::HWND(cur_win.id as _);
                if !hwnd.0.is_null() {
                    force_foreground_window(hwnd);
                }
            }
            draw_screen_orange_border(cur_win.rect);
        } else {
            self.is_hidden = true;
            #[cfg(windows)]
            {
                let hwnd = windows::Win32::Foundation::HWND(cur_win.id as _);
                focus_and_isolate_window(hwnd);
                let mut r = windows::Win32::Foundation::RECT::default();
                if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r).is_ok() } {
                    draw_screen_orange_border([r.left, r.top, r.right, r.bottom]);
                } else {
                    draw_screen_orange_border(cur_win.rect);
                }
                set_global_cursor_pos(cur_win.click_x, cur_win.click_y);
                self.hover_last_cursor_pos = Some((cur_win.click_x, cur_win.click_y));
            }
            #[cfg(not(windows))]
            {
                focus_and_isolate_window(&cur_win.title);
                set_global_cursor_pos(cur_win.click_x, cur_win.click_y);
                self.hover_last_cursor_pos = Some((cur_win.click_x, cur_win.click_y));
            }

        }

        self.numbered_targets.clear();
        draw_screen_zones_and_targets(&zone_infos, &[], self.zoom_factor, None);

        // Retour spatialisé discret sur la fenêtre sélectionnée (découplé)
        let (win_cx, win_cy) = (cur_win.click_x, cur_win.click_y);
        std::thread::spawn(move || {
            play_earcon_spatial(Earcon::Navigation, win_cx, win_cy);
        });

        let msg = if let Some(p) = prefix {
            let p_clean = p.trim();
            if !p_clean.is_empty() {
                format!("{p_clean}. Fenêtre {}, {}", self.switch_focus_index + 1, effective_title)
            } else {
                format!("Fenêtre {}, {}", self.switch_focus_index + 1, effective_title)
            }
        } else {
            format!("Fenêtre {}, {}", self.switch_focus_index + 1, effective_title)
        };
        self.status = AgentStatus::Speaking;
        let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&msg)));
        self.hover_last_announced_target = Some(cur_win.id as usize);
    }

    /// Fait défiler vers la fenêtre suivante dans le mode switch/survol et narre son intitulé
    pub fn next_switch_window(&mut self) {
        if self.switch_windows.is_empty() {
            return;
        }
        let next_idx = (self.switch_focus_index + 1) % self.switch_windows.len();
        self.focus_switch_window_step(next_idx);
    }

    /// Fait défiler vers la fenêtre précédente dans le mode switch/survol et narre son intitulé
    pub fn prev_switch_window(&mut self) {
        if self.switch_windows.is_empty() {
            return;
        }
        let prev_idx = if self.switch_focus_index == 0 {
            self.switch_windows.len().saturating_sub(1)
        } else {
            self.switch_focus_index - 1
        };
        self.focus_switch_window_step(prev_idx);
    }

    pub fn switch_to_libertide_window(&mut self) {
        self.is_hidden = false;
        self.hover_had_lost_focus = false;
        clear_screen_numbered_badges();
        self.switch_step = SwitchAccessStep::Zones;
        self.switch_focus_index = 0;
        self.switch_last_tick = Instant::now() + Duration::from_millis(1500);
        self.switch_auto_scroll = self.is_single_switch_mode();
        crate::keyboard_hook::set_subwindow_key_input_enabled(true);

        let overlay_id = self.get_libertide_window_id();
        self.switch_active_window_id = Some(overlay_id);
        self.numbered_last_hwnd = Some(overlay_id);

        if let Some(pos) = self.switch_windows.iter().position(|w| w.id == overlay_id) {
            self.switch_focus_index = pos;
        }

        self.setup_libertide_navigation_zones();

        #[cfg(windows)]
        {
            let hwnd = windows::Win32::Foundation::HWND(overlay_id as _);
            if !hwnd.0.is_null() {
                force_foreground_window(hwnd);
                restore_if_iconic(hwnd);
            }
        }

        // En mode dédié Libertide, masquer les badges d'écran et annoncer l'accès direct
        self.numbered_targets.clear();
        clear_screen_numbered_badges();
        let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&t!("speech.libertide_window_selected"))));
    }

    pub fn find_floating_card_by_window_id(&self, wid: isize) -> Option<&FloatingCard> {
        if let Some(card) = self.floating_cards.iter().find(|c| c.open && floating_card_pseudo_id(&c.id) == wid) {
            return Some(card);
        }
        #[cfg(windows)]
        {
            if wid > 0 {
                let hwnd = windows::Win32::Foundation::HWND(wid as _);
                let (pid, _) = get_window_process_info(hwnd);
                if pid == std::process::id() && wid != self.get_libertide_window_id() {
                    let title = get_window_title(hwnd);
                    if let Some(card) = self.floating_cards.iter().find(|c| c.open && (c.title == title || title.contains(&c.title))) {
                        return Some(card);
                    }
                    return self.floating_cards.iter().find(|c| c.open);
                }
            }
        }
        None
    }

    pub fn is_libertide_or_floating_card(&self, wid: isize) -> bool {
        self.is_libertide_window_id(wid) || self.find_floating_card_by_window_id(wid).is_some()
    }

    pub fn find_first_external_window_index(&self) -> Option<usize> {
        #[cfg(windows)]
        if let Ok(g) = crate::LAST_EXTERNAL_HWND.lock() {
            if let Some(last_hwnd) = *g {
                if let Some(pos) = self.switch_windows.iter().position(|w| w.id == last_hwnd) {
                    return Some(pos);
                }
            }
        }
        self.switch_windows.iter().position(|w| {
            !self.is_libertide_or_floating_card(w.id)
        })
    }

    pub fn build_floating_card_window_target(&self, card: &FloatingCard, offset_idx: usize) -> SwitchWindowTarget {
        let pseudo_id = floating_card_pseudo_id(&card.id);
        let (default_w, default_h) = match &card.content {
            crate::floating_window::FloatingContentType::Subtitles { .. } => (620, 310),
            crate::floating_window::FloatingContentType::Form { .. } => (460, 390),
            crate::floating_window::FloatingContentType::Markdown { .. } => (560, 380),
            crate::floating_window::FloatingContentType::Table { .. } => (580, 340),
            crate::floating_window::FloatingContentType::Instrument => (640, 420),
            crate::floating_window::FloatingContentType::VirtualKeyboard => (660, 324),
            crate::floating_window::FloatingContentType::AacBoard => (680, 440),
            _ => (480, 280),
        };
        let (screen_w, screen_h) = get_desktop_screen_dimensions();
        let base_x = ((screen_w - default_w as f32) / 2.0 + (offset_idx as f32 * 30.0)).clamp(20.0, screen_w - default_w as f32 - 20.0) as i32;
        let base_y = ((screen_h - default_h as f32) / 2.0 + (offset_idx as f32 * 30.0)).clamp(20.0, screen_h - default_h as f32 - 20.0) as i32;
        let rect = [base_x, base_y, base_x + default_w, base_y + default_h];
        SwitchWindowTarget {
            id: pseudo_id,
            title: format!("Sous-fenêtre : {}", card.title),
            click_x: base_x + default_w / 2,
            click_y: base_y + 18,
            rect,
        }
    }

    pub fn setup_floating_card_navigation_zones(&mut self, card_id: &str) {
        let pseudo_id = floating_card_pseudo_id(card_id);
        let Some(card) = self.floating_cards.iter().find(|c| c.id == card_id).cloned() else {
            return;
        };

        let (screen_w, screen_h) = get_desktop_screen_dimensions();
        let (default_w, default_h) = match &card.content {
            crate::floating_window::FloatingContentType::Subtitles { .. } => (620, 310),
            crate::floating_window::FloatingContentType::Form { .. } => (460, 390),
            crate::floating_window::FloatingContentType::Markdown { .. } => (560, 380),
            crate::floating_window::FloatingContentType::Table { .. } => (580, 340),
            crate::floating_window::FloatingContentType::Instrument => (640, 420),
            crate::floating_window::FloatingContentType::VirtualKeyboard => (660, 324),
            crate::floating_window::FloatingContentType::AacBoard => (680, 440),
            _ => (480, 280),
        };
        let win_x = ((screen_w - default_w as f32) / 2.0).max(20.0) as i32;
        let win_y = ((screen_h - default_h as f32) / 2.0).max(20.0) as i32;
        let win_w = default_w;
        let win_h = default_h;

        // Zone 1 : Barre d'en-tête (Fermer, Agrandir, Lire à haute voix, Copier)
        let z1_rect = [win_x + 4, win_y + 4, win_x + win_w - 4, win_y + 36];
        let mut z1_targets = Vec::new();

        z1_targets.push(NumberedElementTarget {
            index: 1,
            click_x: win_x + 60,
            click_y: win_y + 20,
            rect: [win_x + 10, win_y + 8, win_x + 110, win_y + 32],
            name: "Lire tout à voix haute".to_string(),
            role: "bouton".to_string(),
            shortcut: String::new(),
            value: format!("card_read_{}", card.id),
            window_id: Some(pseudo_id),
            prediction_score: 0.0,
        });

        z1_targets.push(NumberedElementTarget {
            index: 2,
            click_x: win_x + win_w - 55,
            click_y: win_y + 20,
            rect: [win_x + win_w - 75, win_y + 8, win_x + win_w - 35, win_y + 32],
            name: "Agrandir / Restaurer".to_string(),
            role: "bouton".to_string(),
            shortcut: String::new(),
            value: format!("card_max_{}", card.id),
            window_id: Some(pseudo_id),
            prediction_score: 0.0,
        });

        z1_targets.push(NumberedElementTarget {
            index: 3,
            click_x: win_x + win_w - 20,
            click_y: win_y + 20,
            rect: [win_x + win_w - 32, win_y + 8, win_x + win_w - 8, win_y + 32],
            name: "Fermer la sous-fenêtre".to_string(),
            role: "bouton".to_string(),
            shortcut: "Échap".to_string(),
            value: format!("card_close_{}", card.id),
            window_id: Some(pseudo_id),
            prediction_score: 0.0,
        });

        let zone_header = NavigationZone {
            title: "En-tête & Contrôles".to_string(),
            description: "Options de lecture, copie et fermeture de la sous-fenêtre".to_string(),
            click_x: win_x + win_w / 2,
            click_y: win_y + 20,
            rect: z1_rect,
            targets: z1_targets,
        };

        // Zone 2 : Contenu principal & éléments interactifs
        let z2_rect = [win_x + 4, win_y + 40, win_x + win_w - 4, win_y + win_h - 4];
        let mut z2_targets = Vec::new();

        match &card.content {
            crate::floating_window::FloatingContentType::Form { fields, submit_label, .. } => {
                let mut cur_y = win_y + 50;
                for (f_idx, field) in fields.iter().enumerate() {
                    z2_targets.push(NumberedElementTarget {
                        index: f_idx + 1,
                        click_x: win_x + 120,
                        click_y: cur_y + 12,
                        rect: [win_x + 12, cur_y, win_x + win_w - 12, cur_y + 28],
                        name: field.label.clone(),
                        role: match &field.field_type {
                            crate::floating_window::FormFieldType::Checkbox { .. } => "case à cocher".to_string(),
                            crate::floating_window::FormFieldType::NumberSlider { .. } => "curseur".to_string(),
                            crate::floating_window::FormFieldType::Select { .. } => "liste déroulante".to_string(),
                            _ => "champ de saisie".to_string(),
                        },
                        shortcut: String::new(),
                        value: field.id.clone(),
                        window_id: Some(pseudo_id),
                        prediction_score: 0.0,
                    });
                    cur_y += 34;
                }
                z2_targets.push(NumberedElementTarget {
                    index: fields.len() + 1,
                    click_x: win_x + 80,
                    click_y: cur_y + 16,
                    rect: [win_x + 16, cur_y, win_x + 160, cur_y + 32],
                    name: submit_label.clone(),
                    role: "bouton".to_string(),
                    shortcut: "Entrée".to_string(),
                    value: format!("card_submit_{}", card.id),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
            }
            crate::floating_window::FloatingContentType::Subtitles { target_window, .. } => {
                z2_targets.push(NumberedElementTarget {
                    index: 1,
                    click_x: win_x + 80,
                    click_y: win_y + 58,
                    rect: [win_x + 16, win_y + 44, win_x + 160, win_y + 72],
                    name: "Arrêter les sous-titres".to_string(),
                    role: "bouton".to_string(),
                    shortcut: String::new(),
                    value: format!("card_close_{}", card.id),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
                z2_targets.push(NumberedElementTarget {
                    index: 2,
                    click_x: win_x + 220,
                    click_y: win_y + 58,
                    rect: [win_x + 170, win_y + 44, win_x + 290, win_y + 72],
                    name: "Copier la transcription".to_string(),
                    role: "bouton".to_string(),
                    shortcut: String::new(),
                    value: format!("card_copy_{}", card.id),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
                z2_targets.push(NumberedElementTarget {
                    index: 3,
                    click_x: win_x + win_w / 2,
                    click_y: win_y + 120,
                    rect: [win_x + 16, win_y + 80, win_x + win_w - 16, win_y + win_h - 16],
                    name: format!("Sous-titres de {}", target_window.as_deref().unwrap_or("Toutes sources")),
                    role: "lecture textuelle".to_string(),
                    shortcut: String::new(),
                    value: format!("card_read_{}", card.id),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
            }
            crate::floating_window::FloatingContentType::AacBoard => {
                let mut cat_x = win_x + 10;
                let categories = crate::virtual_keyboard::get_categories_ordered();
                for (c_idx, cat) in categories.iter().enumerate() {
                    z2_targets.push(NumberedElementTarget {
                        index: c_idx + 1,
                        click_x: cat_x + 40,
                        click_y: win_y + 60,
                        rect: [cat_x, win_y + 44, cat_x + 80, win_y + 76],
                        name: format!("Catégorie {}", cat.display_name()),
                        role: "onglet".to_string(),
                        shortcut: String::new(),
                        value: format!("aac_cat_{c_idx}"),
                        window_id: Some(pseudo_id),
                        prediction_score: 0.0,
                    });
                    cat_x += 86;
                }

                let mut picto_x = win_x + 12;
                let mut picto_y = win_y + 90;
                let pictos = crate::virtual_keyboard::ARASAAC_PICTOGRAMS;
                for (p_idx, p) in pictos.iter().take(15).enumerate() {
                    if p_idx > 0 && p_idx % 5 == 0 {
                        picto_x = win_x + 12;
                        picto_y += 66;
                    }
                    z2_targets.push(NumberedElementTarget {
                        index: categories.len() + p_idx + 1,
                        click_x: picto_x + 50,
                        click_y: picto_y + 28,
                        rect: [picto_x, picto_y, picto_x + 100, picto_y + 58],
                        name: format!("{} {}", p.icon, p.label()),
                        role: "bouton".to_string(),
                        shortcut: String::new(),
                        value: format!("aac_picto_{}", p.key),
                        window_id: Some(pseudo_id),
                        prediction_score: 0.0,
                    });
                    picto_x += 106;
                }

                let action_y = win_y + win_h - 48;
                z2_targets.push(NumberedElementTarget {
                    index: z2_targets.len() + 1,
                    click_x: win_x + 80,
                    click_y: action_y + 16,
                    rect: [win_x + 16, action_y, win_x + 150, action_y + 36],
                    name: "Valider et Parler".to_string(),
                    role: "bouton".to_string(),
                    shortcut: "Entrée".to_string(),
                    value: "aac_speak_validate".to_string(),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
                z2_targets.push(NumberedElementTarget {
                    index: z2_targets.len() + 1,
                    click_x: win_x + 230,
                    click_y: action_y + 16,
                    rect: [win_x + 160, action_y, win_x + 300, action_y + 36],
                    name: "Effacer dernier".to_string(),
                    role: "bouton".to_string(),
                    shortcut: "Retour".to_string(),
                    value: "aac_clear_last".to_string(),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
                z2_targets.push(NumberedElementTarget {
                    index: z2_targets.len() + 1,
                    click_x: win_x + 370,
                    click_y: action_y + 16,
                    rect: [win_x + 310, action_y, win_x + 440, action_y + 36],
                    name: "Tout effacer".to_string(),
                    role: "bouton".to_string(),
                    shortcut: String::new(),
                    value: "aac_clear_all".to_string(),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
            }
            _ => {
                z2_targets.push(NumberedElementTarget {
                    index: 1,
                    click_x: win_x + win_w / 2,
                    click_y: win_y + win_h / 2,
                    rect: [win_x + 16, win_y + 44, win_x + win_w - 16, win_y + win_h - 16],
                    name: format!("Contenu de {}", card.title),
                    role: "lecture textuelle".to_string(),
                    shortcut: String::new(),
                    value: format!("card_read_{}", card.id),
                    window_id: Some(pseudo_id),
                    prediction_score: 0.0,
                });
            }
        }

        let zone_content = NavigationZone {
            title: "Contenu & Actions".to_string(),
            description: format!("Interactions de la sous-fenêtre {}", card.title),
            click_x: win_x + win_w / 2,
            click_y: win_y + win_h / 2,
            rect: z2_rect,
            targets: z2_targets,
        };

        self.switch_zones = vec![zone_header, zone_content];
    }

    pub fn setup_libertide_navigation_zones(&mut self) {
        let overlay_id = self.get_libertide_window_id();
        let (win_x, win_y, win_w, win_h) = {
            let p = self.window_pos.unwrap_or(eframe::egui::pos2(100.0, 100.0));
            (p.x as i32, p.y as i32, self.current_win_w as i32, self.current_win_h as i32)
        };

        let control_h: i32 = if !self.input_suggestions.is_empty() { 186 } else { 160 };
        let control_top = win_y + win_h - control_h;

        // Zone 1 : Commandes & Actions (Dock)
        let z1_rect = [win_x + 4, control_top, win_x + win_w - 4, win_y + win_h - 4];
        let mut z1_targets = Vec::new();

        let btn_y = control_top + 40;
        let mut btn_labels = vec![
            ("Analyser l'écran (🔍)", "bouton"),
        ];
        if self.should_show_mic_button() {
            btn_labels.push(("Microphone (🎙)", "bouton"));
        }
        if self.should_show_subtitles_button() {
            btn_labels.push(("Sous-titres en direct (💬)", "bouton"));
        }
        btn_labels.extend_from_slice(&[
            ("Joindre un fichier (📎)", "bouton"),
            ("Joindre un dossier (📁)", "bouton"),
            ("Mode Survol (🎯)", "bouton"),
            ("Réglages (⚙)", "bouton"),
            ("Effacer le contexte (🗑)", "bouton"),
        ]);

        let start_x = win_x + 16;
        for (i, &(name, role)) in btn_labels.iter().enumerate() {
            let bx = start_x + (i as i32 * 54);
            z1_targets.push(NumberedElementTarget {
                index: i + 1,
                click_x: bx + 24,
                click_y: btn_y + 24,
                rect: [bx, btn_y, bx + 50, btn_y + 50],
                name: name.to_string(),
                role: role.to_string(),
                shortcut: String::new(),
                value: String::new(),
                window_id: Some(overlay_id),
                prediction_score: 0.0,
            });
        }

        let input_y = control_top + 8;
        z1_targets.push(NumberedElementTarget {
            index: z1_targets.len() + 1,
            click_x: win_x + win_w / 2,
            click_y: input_y + 14,
            rect: [win_x + 16, input_y, win_x + win_w - 60, input_y + 28],
            name: "Zone de saisie / Prompt".to_string(),
            role: "champ de saisie".to_string(),
            shortcut: "Entrée".to_string(),
            value: self.input_text.clone(),
            window_id: Some(overlay_id),
            prediction_score: 0.0,
        });

        let zone1 = NavigationZone {
            title: "Commandes & Actions".to_string(),
            description: "Dock de contrôle Libertide (micro, saisie, outils)".to_string(),
            click_x: win_x + win_w / 2,
            click_y: control_top + control_h / 2,
            rect: z1_rect,
            targets: z1_targets,
        };

        // Zone 2 : Discussion & Navigation
        let z2_rect = [win_x + 4, win_y + 4, win_x + win_w - 4, control_top - 4];
        let mut z2_targets = Vec::new();

        z2_targets.push(NumberedElementTarget {
            index: 1,
            click_x: win_x + 45,
            click_y: win_y + 18,
            rect: [win_x + 12, win_y + 6, win_x + 90, win_y + 30],
            name: "Onglet Assistance".to_string(),
            role: "onglet".to_string(),
            shortcut: String::new(),
            value: String::new(),
            window_id: Some(overlay_id),
            prediction_score: 0.0,
        });
        z2_targets.push(NumberedElementTarget {
            index: 2,
            click_x: win_x + 140,
            click_y: win_y + 18,
            rect: [win_x + 95, win_y + 6, win_x + 195, win_y + 30],
            name: "Onglet Chat Twitch".to_string(),
            role: "onglet".to_string(),
            shortcut: String::new(),
            value: String::new(),
            window_id: Some(overlay_id),
            prediction_score: 0.0,
        });

        if let Some(last_msg) = self.chat_history.last() {
            let msg_preview = last_msg.text.chars().take(80).collect::<String>();
            z2_targets.push(NumberedElementTarget {
                index: 3,
                click_x: win_x + win_w / 2,
                click_y: win_y + 60,
                rect: [win_x + 12, win_y + 36, win_x + win_w - 12, (control_top - 10).max(win_y + 70)],
                name: format!("Lecture du message : {msg_preview}"),
                role: "lecture textuelle".to_string(),
                shortcut: String::new(),
                value: last_msg.text.clone(),
                window_id: Some(overlay_id),
                prediction_score: 0.0,
            });
        }

        let zone2 = NavigationZone {
            title: "Discussion & Réponses".to_string(),
            description: "Historique et messages de l'assistant".to_string(),
            click_x: win_x + win_w / 2,
            click_y: win_y + (control_top - win_y) / 2,
            rect: z2_rect,
            targets: z2_targets,
        };

        self.switch_zones = vec![zone1, zone2];
    }

    pub fn handle_libertide_target_action(&mut self, target: &NumberedElementTarget) {
        let lower = target.name.to_lowercase();
        let val = &target.value;

        // Gestion des actions spécifiques aux sous-fenêtres volantes
        if val.starts_with("card_close_") {
            let cid = val.trim_start_matches("card_close_");
            self.close_floating_card_by_id(cid);
            self.start_switch_windows_navigation_with_prefix(Some("Sous-fenêtre fermée. Retour aux fenêtres"));
            return;
        } else if val.starts_with("card_read_") {
            let cid = val.trim_start_matches("card_read_");
            if let Some(card) = self.floating_cards.iter().find(|c| c.id == cid) {
                let speech = card.build_narrator_speech();
                self.status = AgentStatus::Speaking;
                let _ = self.tts_sender.send(TtsCommand::Speak(speech));
            }
            return;
        } else if val.starts_with("card_max_") {
            let cid = val.trim_start_matches("card_max_");
            let vp_id = eframe::egui::ViewportId::from_hash_of(cid);
            self.ctx_viewport_cmd(vp_id, eframe::egui::ViewportCommand::Maximized(true));
            return;
        }

        // Traitement direct des actions de la grille CAA
        if val.starts_with("aac_") {
            if val == "aac_speak_validate" {
                let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut state) = *guard {
                    if !state.selected_symbols.is_empty() {
                        let cur_lang = crate::virtual_keyboard::get_active_app_language();
                        crate::virtual_keyboard::expand_aac_symbols_with_llm(&state.selected_symbols, &cur_lang, true);
                    }
                }
                return;
            } else if val == "aac_clear_last" {
                let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut state) = *guard {
                    state.selected_symbols.pop();
                    state.expanded_sentence = None;
                }
                return;
            } else if val == "aac_clear_all" {
                let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut state) = *guard {
                    state.selected_symbols.clear();
                    state.expanded_sentence = None;
                }
                return;
            } else if let Some(cat_idx_str) = val.strip_prefix("aac_cat_") {
                if let Ok(idx) = cat_idx_str.parse::<usize>() {
                    let categories = crate::virtual_keyboard::get_categories_ordered();
                    if let Some(&cat) = categories.get(idx) {
                        let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(ref mut state) = *guard {
                            state.active_category = Some(cat);
                            state.scan_cat_index = idx;
                        }
                    }
                }
                return;
            }
        }

        if lower.contains("micro") {
            if self.is_recording {
                self.stop_recording();
            } else {
                self.mic_manually_disabled = false;
                self.start_recording(None, true);
            }
        } else if lower.contains("analyser") {
            self.submit_prompt(t!("commands.analyze_screen_prompt").to_string());
        } else if lower.contains("sous-titres") {
            if self.is_subtitles_open() {
                self.stop_live_subtitles();
            } else {
                self.start_live_subtitles(None);
            }
        } else if lower.contains("dossier") {
            if self.file_picker_rx.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.file_picker_rx = Some(rx);
                std::thread::spawn(move || {
                    let res = crate::fs_util::pick_folder_dialog();
                    let _ = tx.send(res);
                });
                play_earcon(Earcon::Navigation);
            }
        } else if lower.contains("fichier") {
            if self.file_picker_rx.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.file_picker_rx = Some(rx);
                std::thread::spawn(move || {
                    let res = crate::fs_util::pick_file_dialog();
                    let _ = tx.send(res);
                });
                play_earcon(Earcon::Navigation);
            }
        } else if lower.contains("survol") {
            self.toggle_switch_access_mode(None);
        } else if lower.contains("réglages") || lower.contains("reglages") {
            self.settings_tab = crate::theme::SettingsTab::LlmProvider;
            self.show_api_key_modal = true;
            self.sync_modal_inputs_for_provider(self.llm_config.provider);
            self.api_key_error = None;
        } else if lower.contains("effacer") {
            let _ = self.command_sender.send(AgentCommand::ClearHistory);
            self.chat_history.clear();
            self.window_analysis_cache.clear();
            self.chat_history.push(ChatEntry {
                role: ChatRole::Agent,
                text: t!("commands.context_cleared").to_string(),
                timestamp: current_time_str(),
                quick_suggestions: Vec::new(),
                screen_size_kb: None,
                attached_file: None
            });
            self.live_transcript.clear();
            self.stop_speaking();
        } else if lower.contains("assistance") {
            self.active_tab = ActiveTab::Assistance;
        } else if lower.contains("twitch") {
            self.active_tab = ActiveTab::Chat;
        } else if lower.contains("saisie") || lower.contains("prompt") {
            self.enter_dictation_mode();
        } else if lower.contains("clavier") {
            self.open_keyboard_card();
        } else if lower.contains("caa") || lower.contains("pictogramme") {
            if self.is_aac_open() {
                if let Some(card) = self.floating_cards.iter_mut().find(|c| c.id == "caa_board") {
                    card.open = false;
                }
                self.floating_cards.retain(|c| c.id != "caa_board");
                crate::floating_window::update_open_floating_cards(&self.floating_cards);
                play_earcon(Earcon::MicClose);
            } else {
                self.open_aac_card();
            }
        } else if lower.contains("lecture") {
            if let Some(last_msg) = self.chat_history.last() {
                let speech = crate::tts::sanitize_for_tts(&last_msg.text);
                if !speech.trim().is_empty() {
                    self.status = AgentStatus::Speaking;
                    let _ = self.tts_sender.send(TtsCommand::Speak(speech));
                }
            }
        } else {
            ui::click_element(target.click_x, target.click_y, None, None);
        }
        play_earcon_spatial(Earcon::Success, target.click_x, target.click_y);
    }

    fn close_floating_card_by_id(&mut self, id: &str) {
        if let Some(card) = self.floating_cards.iter_mut().find(|c| c.id == id) {
            card.open = false;
            if matches!(card.content, crate::floating_window::FloatingContentType::Subtitles { .. }) {
                crate::floating_window::stop_live_subtitles();
                crate::audio::stop_live_subtitles();
            }
        }
        self.floating_cards.retain(|c| c.id != id);
        crate::floating_window::update_open_floating_cards(&self.floating_cards);
        play_earcon(Earcon::MicClose);
    }

    fn ctx_viewport_cmd(&self, vp_id: eframe::egui::ViewportId, cmd: eframe::egui::ViewportCommand) {
        if let Some(ctx) = crate::automation::get_egui_context() {
            ctx.send_viewport_cmd_to(vp_id, cmd);
        }
    }

    /// Transitionne de l'étape fenêtre vers l'étape des Chunks de badges / Zones
    pub fn transition_to_zones_for_window(&mut self, window_id: isize, win_title: &str) {
        if self.is_libertide_window_id(window_id) {
            self.switch_to_libertide_window();
            return;
        }

        self.is_hidden = true;
        self.numbered_targets.clear();
        self.switch_zones.clear();
        self.switch_active_zone_index = None;
        clear_screen_numbered_badges();

        self.switch_active_window_id = Some(window_id);
        self.switch_step = SwitchAccessStep::Zones;
        self.switch_focus_index = 0;
        self.switch_auto_scroll = self.is_single_switch_mode();
        self.switch_last_tick = Instant::now();
        clear_screen_numbered_badges();

        if let Some(card) = self.find_floating_card_by_window_id(window_id).cloned() {
            self.is_hidden = false;
            self.setup_floating_card_navigation_zones(&card.id);
            self.numbered_targets.clear();
            clear_screen_numbered_badges();
            crate::keyboard_hook::set_subwindow_key_input_enabled(true);
            self.last_switch_input = Instant::now() + Duration::from_millis(400);

            let vp_id = eframe::egui::ViewportId::from_hash_of(&card.id);
            self.ctx_viewport_cmd(vp_id, eframe::egui::ViewportCommand::Focus);

            if matches!(card.content, crate::floating_window::FloatingContentType::AacBoard) {
                let mut guard = crate::virtual_keyboard::AAC_BOARD_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut state) = *guard {
                    state.active_category = None;
                    state.expanded_sentence = None;
                    state.scan_cat_index = 0;
                    state.scan_in_items = false;
                    state.scan_item_index = 0;
                    state.last_scan_tick = Instant::now();
                }
                let categories = crate::virtual_keyboard::get_categories_ordered();
                let first_cat_name = categories.first().map(|c| c.display_name()).unwrap_or("Catégories".to_string());
                let msg = format!("Grille CAA. Catégorie 1 sur {}, {}.", categories.len(), first_cat_name);
                self.status = AgentStatus::Speaking;
                let _ = self.tts_sender.send(TtsCommand::Stop);
                let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&msg)));
                self.switch_last_tick = Instant::now() + Duration::from_millis(1500);
                self.switch_auto_scroll = self.is_single_switch_mode();
                return;
            }

            let msg = format!("Sous-fenêtre : {}. Navigation clavier active.", card.title);
            let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&msg)));
            return;
        }

        #[cfg(windows)]
        let target_hwnd = windows::Win32::Foundation::HWND(window_id as _);
        #[cfg(windows)]
        {
            if !target_hwnd.0.is_null() && !is_window_hung(target_hwnd) {
                force_foreground_window(target_hwnd);
                restore_if_iconic(target_hwnd);
            }
        }

        if let Some(cached) = self.window_analysis_cache.get(&window_id).cloned() {
            self.switch_zones = cached.zones;
            self.display_zones_overlay(&cached.summary);
        } else {
            let (summary, fallback_zones) = build_fallback_navigation_zones(win_title, &[]);
            self.switch_zones = fallback_zones;
            self.display_zones_overlay(&summary);

            self.refresh_numbered_targets_for_window(window_id);
        }
    }

    pub fn display_zones_overlay(&mut self, speech_text: &str) {
        let num_zones = self.switch_zones.len();
        let cur_zone_idx = self.switch_focus_index % num_zones.max(1);
        let zone_infos: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
            ZoneOverlayInfo {
                index: i + 1,
                title: z.title.clone(),
                rect: z.rect,
                is_focused: cur_zone_idx == i,
            }
        }).collect();

        // Positionnement physique sur la zone active courante sans afficher ses badges directement
        if let Some(cur_zone) = self.switch_zones.get(cur_zone_idx) {
            set_global_cursor_pos(cur_zone.click_x, cur_zone.click_y);
            self.hover_last_cursor_pos = Some((cur_zone.click_x, cur_zone.click_y));
            self.hover_cursor_still_since = Instant::now();
            self.hover_last_announced_zone = Some(cur_zone.title.clone());
        }
        self.numbered_targets.clear();
        draw_screen_zones_and_targets(&zone_infos, &[], self.zoom_factor, None);

        // Carte sonore binaurale 3D (Spatial Audio Radar)
        if crate::audio_player::is_auditory_beacon_map_enabled() && !self.numbered_targets.is_empty() {
            crate::window_util::trigger_screen_auditory_beacon_sweep(&self.numbered_targets);
        }

        let narration = if let Some(cur_zone) = self.switch_zones.get(cur_zone_idx) {
            format!("Zone 1 : {}", cur_zone.title)
        } else if !speech_text.is_empty() {
            speech_text.to_string()
        } else {
            "Aucune zone interactive disponible".to_string()
        };

        self.chat_history.push(ChatEntry {
            role: ChatRole::Agent,
            text: narration.clone(),
            timestamp: current_time_str(),
            quick_suggestions: Vec::new(),
            screen_size_kb: None,
            attached_file: None,
        });
        let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&narration)));
    }

    /// Active une fenêtre et affiche immédiatement la première zone bleue identifiée ainsi que ses points jaunes
    pub fn activate_window_and_display_first_zone(
        &mut self,
        window_id: isize,
        win_title: &str,
        win_rect: [i32; 4],
        speak_summary: bool,
    ) {
        self.numbered_targets.clear();
        self.switch_zones.clear();
        self.switch_active_zone_index = None;
        clear_screen_numbered_badges();

        self.switch_active_window_id = Some(window_id);

        #[cfg(windows)]
        {
            let target_hwnd = windows::Win32::Foundation::HWND(window_id as _);
            focus_and_isolate_window(target_hwnd);
            let mut r = windows::Win32::Foundation::RECT::default();
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(target_hwnd, &mut r).is_ok() } {
                draw_screen_orange_border([r.left, r.top, r.right, r.bottom]);
            } else {
                draw_screen_orange_border(win_rect);
            }
        }
        #[cfg(not(windows))]
        {
            focus_and_isolate_window(win_title);
        }

        let (summary, zones) = if let Some(cached) = self.window_analysis_cache.get(&window_id).cloned() {
            (cached.summary, cached.zones)
        } else {
            let (sum, fb_zones) = build_fallback_navigation_zones(win_title, &[]);
            self.refresh_numbered_targets_for_window(window_id);
            (sum, fb_zones)
        };

        self.switch_zones = zones;
        self.numbered_targets.clear();

        let zone_infos: Vec<ZoneOverlayInfo> = self.switch_zones.iter().enumerate().map(|(i, z)| {
            ZoneOverlayInfo {
                index: i + 1,
                title: z.title.clone(),
                rect: z.rect,
                is_focused: i == 0,
            }
        }).collect();

        draw_screen_zones_and_targets(&zone_infos, &[], self.zoom_factor, None);

        // Carte sonore binaurale 3D
        if crate::audio_player::is_auditory_beacon_map_enabled() {
            crate::window_util::trigger_screen_auditory_beacon_sweep(&self.numbered_targets);
        }

        if speak_summary {
            let speech = if let Some(first_z) = self.switch_zones.first() {
                format!("Zone 1 : {}", first_z.title)
            } else if !summary.is_empty() {
                summary
            } else {
                win_title.to_string()
            };
            let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&speech)));
        }
    }

    pub fn refresh_numbered_targets_for_window(&mut self, hwnd_id: isize) {
        let is_different_win = self.numbered_last_hwnd != Some(hwnd_id)
            || self.switch_active_window_id != Some(hwnd_id)
            || !self.numbered_targets.iter().all(|t| t.window_id == Some(hwnd_id));

        // Débounce anti-surcharge pour éviter la montée en charge CPU/GPU lors de rafraîchissements rapprochés
        let user_navigating = self.last_switch_input.elapsed() < Duration::from_millis(600);
        let debounce_threshold = Duration::from_millis(350);
        if !is_different_win && (user_navigating || self.is_scan_in_progress) && self.numbered_last_refresh.elapsed() < debounce_threshold {
            return;
        }

        let previous_for_reconcile = if !is_different_win {
            self.numbered_targets.clone()
        } else {
            Vec::new()
        };

        // En cas de changement réel de fenêtre, vider l'ancien affichage.
        // Si on reste sur la même fenêtre, on conserve le buffer courant pour éviter tout clignotement.
        if is_different_win {
            if self.switch_step == SwitchAccessStep::Windows && !self.switch_windows.is_empty() {
                self.numbered_targets = self.switch_windows.iter().enumerate().map(|(i, w)| {
                    NumberedElementTarget {
                        index: i + 1,
                        name: w.title.clone(),
                        role: "fenêtre".to_string(),
                        rect: w.rect,
                        click_x: w.click_x,
                        click_y: w.click_y,
                        shortcut: String::new(),
                        value: String::new(),
                        window_id: Some(w.id),
                        prediction_score: 0.0,
                    }
                }).collect();
            } else {
                self.numbered_targets.clear();
            }
            self.switch_zones.clear();
            self.switch_active_zone_index = None;
        }

        #[cfg(windows)]
        {
            let hwnd = windows::Win32::Foundation::HWND(hwnd_id as _);
            if hwnd.0.is_null() || is_window_hung(hwnd) {
                return;
            }

            let mut r = windows::Win32::Foundation::RECT::default();
            let has_rect = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r).is_ok() };
            let cur_rect = if has_rect { Some([r.left, r.top, r.right, r.bottom]) } else { None };

            if self.switch_access_mode {
                if let Some(rect) = cur_rect {
                    draw_screen_orange_border(rect);
                }
            }

            self.numbered_last_refresh = Instant::now();
            self.numbered_last_hwnd = Some(hwnd_id);
            self.numbered_last_win_rect = cur_rect;
            self.numbered_chunk_offset = 0;
            self.switch_active_window_id = Some(hwnd_id);
            self.numbered_input_buffer.clear();

            self.scan_sequence_counter += 1;
            let req = TargetsScanRequest {
                hwnd: hwnd_id,
                win_rect: cur_rect,
                previous: previous_for_reconcile,
                sequence: self.scan_sequence_counter,
            };
            self.is_scan_in_progress = true;
            let _ = self.targets_request_tx.send(req);
        }
        #[cfg(not(windows))]
        {
            let cur_rect = self.switch_windows
                .iter()
                .find(|w| w.id == hwnd_id)
                .map(|w| w.rect)
                .or_else(get_active_window_rect);

            self.numbered_last_refresh = Instant::now();
            self.numbered_last_hwnd = Some(hwnd_id);
            self.numbered_last_win_rect = cur_rect;
            self.numbered_chunk_offset = 0;
            self.switch_active_window_id = Some(hwnd_id);
            self.numbered_input_buffer.clear();
            self.scan_sequence_counter += 1;
            let req = TargetsScanRequest {
                hwnd: hwnd_id,
                win_rect: cur_rect,
                previous: if !is_different_win { self.numbered_targets.clone() } else { Vec::new() },
                sequence: self.scan_sequence_counter,
            };
            self.is_scan_in_progress = true;
            let _ = self.targets_request_tx.send(req);
        }
    }

    /// Sélectionne un Chunk / Zone et bascule vers ses contrôles et éléments OCR individuels
    pub fn select_switch_zone(&mut self, zone_idx: usize) {
        if zone_idx >= self.switch_zones.len() {
            return;
        }
        self.last_switch_input = Instant::now();
        self.switch_auto_scroll = self.is_single_switch_mode();
        self.hover_physical_mouse_moved = false;
        std::thread::spawn(|| {
            play_earcon(Earcon::Success);
        });

        clear_screen_numbered_badges();
        let cur_zone = self.switch_zones[zone_idx].clone();
        self.numbered_targets = cur_zone.targets.clone();
        self.switch_active_zone_index = Some(zone_idx);
        self.switch_step = SwitchAccessStep::Elements;
        self.switch_focus_index = 0;
        self.hover_controls_speech_enabled = true;

        // Réaffecter des indices séquentiels pour ce chunk
        for (i, t) in self.numbered_targets.iter_mut().enumerate() {
            t.index = i + 1;
        }

        // Réordonnancement prédictif par le LLM/Heuristique
        Self::reorder_targets_predictively(&mut self.numbered_targets, &cur_zone.title, true);

        if let Some(zone) = self.switch_zones.get_mut(zone_idx) {
            zone.targets = self.numbered_targets.clone();
        }

        if let Some(first_target) = self.numbered_targets.first() {
            focus_element_target(first_target);
            self.hover_last_cursor_pos = Some((first_target.click_x, first_target.click_y));
            self.hover_cursor_still_since = Instant::now();
            self.hover_last_announced_target = Some(first_target.index);
        }

        self.switch_last_tick = Instant::now();
        let vocal_msg = format!("Zone {} sélectionnée. {}", cur_zone.title, format_plural_control_type(&self.numbered_targets));
        self.status = AgentStatus::Speaking;
        let _ = self.tts_sender.send(TtsCommand::Speak(sanitize_for_tts(&vocal_msg)));

        // Maintenir l'encadré bleu et son badge de titre autour de la zone active
        let zone_info = vec![ZoneOverlayInfo {
            index: zone_idx + 1,
            title: cur_zone.title.clone(),
            rect: cur_zone.rect,
            is_focused: true,
        }];
        draw_screen_zones_and_targets(&zone_info, &self.numbered_targets, self.zoom_factor, Some(1));
        #[cfg(windows)]
        draw_screen_control_border(cur_zone.rect, true);

        // Carte sonore binaurale 3D
        if crate::audio_player::is_auditory_beacon_map_enabled() {
            crate::window_util::trigger_screen_auditory_beacon_sweep(&self.numbered_targets);
        }
    }
}