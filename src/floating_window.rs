use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use eframe::egui;
use eframe::egui::text::LayoutJob;
use eframe::egui::TextFormat;
use serde::{Deserialize, Serialize};
use crate::clipboard::set_clipboard_text;
use crate::{apply_dwell_to_response, DwellState};
use crate::{play_earcon, Earcon};
use crate::theme::ThemeColors;

static CARD_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Palette de 12 teintes néon haute luminance optimisées pour un contraste maximal sur fond sombre
pub const TIMBER_PALETTE: [egui::Color32; 12] = [
    egui::Color32::from_rgb(0, 229, 255),   // 1. Cyan électrique
    egui::Color32::from_rgb(255, 110, 64),   // 2. Corail éclatant
    egui::Color32::from_rgb(0, 230, 118),   // 3. Vert menthe néon
    egui::Color32::from_rgb(255, 214, 0),   // 4. Ambre doré
    egui::Color32::from_rgb(224, 64, 251),  // 5. Violet néon / Magenta
    egui::Color32::from_rgb(68, 138, 255),  // 6. Bleu azur
    egui::Color32::from_rgb(255, 82, 82),   // 7. Rouge rubis clair
    egui::Color32::from_rgb(118, 255, 3),   // 8. Lime électrique
    egui::Color32::from_rgb(255, 171, 64),  // 9. Mandarine vive
    egui::Color32::from_rgb(24, 255, 255),  // 10. Turquoise brillant
    egui::Color32::from_rgb(255, 64, 129),  // 11. Rose bonbon vibrant
    egui::Color32::from_rgb(178, 255, 89),  // 12. Pistache / Chartreuse
];

/// Obtient la couleur de timbre associée à un identifiant de locuteur (1..=32)
pub fn get_timber_color(speaker_id: usize) -> egui::Color32 {
    let idx = speaker_id.saturating_sub(1) % TIMBER_PALETTE.len();
    TIMBER_PALETTE[idx]
}

/// Interpole linéairement entre deux couleurs RGBA
fn interpolate_color(c1: egui::Color32, c2: egui::Color32, factor: f32) -> egui::Color32 {
    let f = factor.clamp(0.0, 1.0);
    let r = (c1.r() as f32 + (c2.r() as f32 - c1.r() as f32) * f).round() as u8;
    let g = (c1.g() as f32 + (c2.g() as f32 - c1.g() as f32) * f).round() as u8;
    let b = (c1.b() as f32 + (c2.b() as f32 - c1.b() as f32) * f).round() as u8;
    let a = (c1.a() as f32 + (c2.a() as f32 - c1.a() as f32) * f).round() as u8;
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub struct ParsedSubtitleLine<'a> {
    pub speaker: Option<(usize, String)>,
    pub text: &'a str,
    pub is_translation: bool,
}

/// Analyse une ligne de sous-titre pour en extraire le badge locuteur (rétrocompatible #timber-X et X)
pub fn parse_subtitle_line(line: &str) -> ParsedSubtitleLine<'_> {
    let trimmed = line.trim();
    let is_translation = trimmed.contains('🌐');

    if trimmed.starts_with('[') {
        if let Some(bracket_end) = trimmed.find(']') {
            let inside = trimmed[1..bracket_end].trim();
            let inside_lower = inside.to_lowercase();
            let parsed_id = if let Some(rest) = inside_lower.strip_prefix("locuteur #") {
                rest.trim().parse::<usize>().ok()
            } else if let Some(rest) = inside_lower.strip_prefix("locuteur #") {
                rest.trim().parse::<usize>().ok()
            } else if let Some(rest) = inside_lower.strip_prefix("locuteur ") {
                rest.trim().parse::<usize>().ok()
            } else {
                None
            };

            if let Some(id) = parsed_id {
                let badge_label = format!("👤 Locuteur {id}");
                let content = trimmed[bracket_end + 1..].trim();
                return ParsedSubtitleLine {
                    speaker: Some((id, badge_label)),
                    text: content,
                    is_translation,
                };
            }
        }
    }

    ParsedSubtitleLine {
        speaker: None,
        text: trimmed,
        is_translation,
    }
}

/// Nettoie les balises techniques de sous-titres pour une lecture fluide par le synthétiseur vocal
pub fn sanitize_subtitles_for_tts(line: &str) -> String {
    let parsed = parse_subtitle_line(line);
    if let Some((id, _)) = parsed.speaker {
        format!("Locuteur {id} : {}", parsed.text)
    } else {
        parsed.text.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenCardSummary {
    pub id: String,
    pub title: String,
    pub card_type: String,
    pub content_preview: String,
}

#[derive(Debug, Clone, Default)]
pub struct LiveSubtitlesState {
    pub current_text: String,
    pub spectrum: [f32; 16],
    pub history: Vec<String>,
}

/// Registre de l'état en direct des sous-titres (texte courant, égaliseur spectral et historique)
pub static LIVE_SUBTITLES_STATE: Mutex<Option<LiveSubtitlesState>> = Mutex::new(None);

pub fn get_live_subtitles_state() -> Option<LiveSubtitlesState> {
    LIVE_SUBTITLES_STATE.lock().ok().and_then(|g| g.clone())
}

pub fn update_live_subtitles(text: String, spectrum: [f32; 16], is_final: bool) {
    if let Ok(mut g) = LIVE_SUBTITLES_STATE.lock() {
        if let Some(state) = g.as_mut() {
            let trimmed = text.trim();
            if is_final {
                let to_commit = if !trimmed.is_empty() {
                    trimmed
                } else {
                    state.current_text.trim()
                };
                if !to_commit.is_empty() && !state.history.last().map_or(false, |last| last == to_commit) {
                    state.history.push(to_commit.to_string());
                    if state.history.len() > 30 {
                        state.history.remove(0);
                    }
                }
                state.current_text.clear();
            } else if !trimmed.is_empty() {
                state.current_text = trimmed.to_string();
            }
            state.spectrum = spectrum;
        } else {
            let mut hist = Vec::new();
            let mut cur = String::new();
            let trimmed = text.trim();
            if is_final && !trimmed.is_empty() {
                hist.push(trimmed.to_string());
            } else if !trimmed.is_empty() {
                cur = trimmed.to_string();
            }
            *g = Some(LiveSubtitlesState {
                current_text: cur,
                spectrum,
                history: hist,
            });
        }
    }
}

pub fn stop_live_subtitles() {
    if let Ok(mut g) = LIVE_SUBTITLES_STATE.lock() {
        *g = None;
    }
}

/// Cache du changelog téléchargé
pub static CHANGELOG_CACHE: Mutex<Option<String>> = Mutex::new(None);
static IS_FETCHING_CHANGELOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Télécharge le CHANGELOG.md en ligne en tâche de fond et met à jour le cache
pub fn fetch_changelog_async(ctx: egui::Context) {
    if IS_FETCHING_CHANGELOG.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let url = "https://raw.githubusercontent.com/anonympins/libertide/main/CHANGELOG.md";
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let content = match rt {
            Ok(runtime) => runtime.block_on(async {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(10))
                    .build()
                    .map_err(|e| e.to_string())?;
                let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
                if resp.status().is_success() {
                    resp.text().await.map_err(|e| e.to_string())
                } else {
                    Err(format!("HTTP {}", resp.status()))
                }
            }),
            Err(e) => Err(e.to_string()),
        };

        let final_text = match content {
            Ok(text) if !text.trim().is_empty() => text,
            _ => std::fs::read_to_string("CHANGELOG.md").unwrap_or_else(|_| "# Changelog\n\nImpossible de charger le changelog en ligne. Vérifiez votre connexion Internet.".to_string()),
        };

        if let Ok(mut lock) = CHANGELOG_CACHE.lock() {
            *lock = Some(final_text);
        }
        IS_FETCHING_CHANGELOG.store(false, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

/// Registre global en temps réel des fenêtres volantes ouvertes
pub static OPEN_FLOATING_CARDS: Mutex<Vec<OpenCardSummary>> = Mutex::new(Vec::new());

/// Met à jour le registre global des fenêtres volantes ouvertes
pub fn update_open_floating_cards(cards: &[FloatingCard]) {
    if let Ok(mut lock) = OPEN_FLOATING_CARDS.lock() {
        *lock = cards
            .iter()
            .filter(|c| c.open)
            .map(|c| {
                let (ctype, preview) = match &c.content {
                    FloatingContentType::Table { headers, rows } => {
                        let row_sample = rows.iter().take(10).map(|r| r.join(" | ")).collect::<Vec<_>>().join("\n");
                        ("table", format!("Headers: {}\nRows:\n{}", headers.join(" | "), row_sample))
                    }
                    FloatingContentType::Stats { items } => {
                        let it = items.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ");
                        ("stats", it)
                    }
                    FloatingContentType::Markdown { text } => {
                        ("markdown", text.clone())
                    }
                    FloatingContentType::Subtitles { text, target_window, .. } => {
                        let win = target_window.as_deref().unwrap_or("Audio loopback");
                        ("subtitles", format!("Window: {win} | Text: {text}"))
                    }
                    FloatingContentType::Instrument => {
                        ("instrument", t!("instrument.card_summary").to_string())
                    }
                    FloatingContentType::VirtualKeyboard => {
                        ("virtual_keyboard", t!("keyboard.card_summary").to_string())
                    }
                    FloatingContentType::AacBoard => {
                        ("aac_board", t!("aac.card_summary").to_string())
                    }
                    FloatingContentType::Form { fields, .. } => {
                        let f_summary = fields.iter().map(|f| f.label.clone()).collect::<Vec<_>>().join(", ");
                        ("form", format!("Fields: {}", f_summary))
                    }
                };
                OpenCardSummary {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    card_type: ctype.to_string(),
                    content_preview: preview,
                }
            })
            .collect();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FormFieldType {
    #[serde(alias = "input")]
    Text {
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        value: String,
    },
    #[serde(alias = "slider", alias = "gauge", alias = "number")]
    NumberSlider {
        #[serde(default)]
        min: f64,
        #[serde(default = "default_max_slider")]
        max: f64,
        #[serde(default)]
        step: Option<f64>,
        #[serde(default)]
        value: f64,
        #[serde(default)]
        unit: String,
    },
    #[serde(alias = "dropdown", alias = "combobox")]
    Select {
        options: Vec<String>,
        #[serde(default)]
        selected: String,
    },
    #[serde(alias = "bool", alias = "check")]
    Checkbox {
        #[serde(default)]
        checked: bool,
    },
    #[serde(alias = "choice")]
    Radio {
        options: Vec<String>,
        #[serde(default)]
        selected: String,
    },
}

fn default_max_slider() -> f64 {
    100.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormField {
    #[serde(default)]
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub field_type: FormFieldType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FloatingContentType {
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Stats {
        items: Vec<(String, String)>,
    },
    Markdown {
        text: String,
    },
    Form {
        fields: Vec<FormField>,
        #[serde(default = "default_submit_label")]
        submit_label: String,
        #[serde(default)]
        prompt_prefix: Option<String>,
    },
    Subtitles {
        #[serde(default)]
        text: String,
        #[serde(default)]
        target_window: Option<String>,
        #[serde(default)]
        history: Vec<String>,
    },
    Instrument,
    VirtualKeyboard,
    AacBoard,
}

/// Garantit que chaque champ d'un formulaire dispose d'un ID valide et unique
fn sanitize_form_fields(fields: &mut [FormField]) {
    let mut seen_ids = HashSet::new();
    for (idx, field) in fields.iter_mut().enumerate() {
        if field.id.trim().is_empty() || seen_ids.contains(&field.id) {
            let suffix = if field.id.trim().is_empty() { "field".to_string() } else { field.id.clone() };
            field.id = format!("{}_{idx}", suffix);
        }
        seen_ids.insert(field.id.clone());
    }
}

fn default_submit_label() -> String {
    "🔍 Lancer la recherche".to_string()
}

#[derive(Debug, Clone)]
pub enum FloatingCardOutput {
    Prompt(String),
    Speak(String),
}

/// Gère le défilement par clic-glissé (drag-to-scroll) natif via les événements de pointeur
fn handle_drag_to_scroll(ui: &egui::Ui, allow_x: bool, allow_y: bool) {
    let (is_dragging, delta, started_in_ui) = ui.input(|i| {
        let is_down = i.pointer.primary_down() || i.pointer.middle_down();
        let dragging = i.pointer.is_decidedly_dragging() && is_down;
        let in_ui = i.pointer
            .press_origin()
            .or_else(|| i.pointer.interact_pos())
            .map_or(false, |pos| ui.clip_rect().contains(pos));
        (dragging, i.pointer.delta(), in_ui)
    });

    if is_dragging && started_in_ui && !ui.ctx().egui_is_using_pointer() {
        let mut scroll_delta = egui::Vec2::ZERO;
        if allow_x {
            scroll_delta.x = delta.x;
        }
        if allow_y {
            scroll_delta.y = delta.y;
        }
        if scroll_delta != egui::Vec2::ZERO {
            ui.scroll_with_delta(scroll_delta);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FloatingCard {
    pub id: String,
    pub title: String,
    pub content: FloatingContentType,
    pub open: bool,
    #[serde(skip)]
    pub closing: bool,
    #[serde(skip)]
    pub close_anim: f32,
}

impl FloatingCard {
    pub fn new(id: impl Into<String>, title: impl Into<String>, content: FloatingContentType) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            content,
            open: true,
            closing: false,
            close_anim: 0.0,
        }
    }

    /// Déclenche l'animation de fermeture fluide de la fenêtre volante
    pub fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            self.close_anim = 0.0;
        }
    }

    pub fn from_action_data(
        id: Option<String>,
        title: String,
        card_type: &str,
        data: &serde_json::Value,
    ) -> Self {
        let clean_id = id.unwrap_or_else(|| {
            let count = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
            let micros = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros();
            format!("card_{micros}_{count}")
        });

        let content = match card_type.to_lowercase().as_str() {
            "table" => {
                let mut headers = Vec::new();
                let mut rows = Vec::new();

                if let Some(h_arr) = data.get("headers").and_then(|v| v.as_array()) {
                    headers = h_arr.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                }
                if let Some(r_arr) = data.get("rows").and_then(|v| v.as_array()) {
                    for row_val in r_arr {
                        if let Some(cols) = row_val.as_array() {
                            rows.push(cols.iter().map(|c| c.as_str().unwrap_or(&c.to_string()).to_string()).collect());
                        }
                    }
                }
                // Si data est une liste d'objets [{"colA": "valA", "colB": "valB"}]
                if headers.is_empty() && data.is_array() {
                    if let Some(first_obj) = data.as_array().and_then(|arr| arr.first()).and_then(|v| v.as_object()) {
                        headers = first_obj.keys().cloned().collect();
                        for item in data.as_array().unwrap() {
                            if let Some(obj) = item.as_object() {
                                let row = headers.iter().map(|k| {
                                    obj.get(k).map(|v| v.as_str().unwrap_or(&v.to_string()).to_string()).unwrap_or_default()
                                }).collect();
                                rows.push(row);
                            }
                        }
                    }
                }
                FloatingContentType::Table { headers, rows }
            }
            "stats" | "key_values" => {
                let mut items = Vec::new();
                if let Some(obj) = data.as_object() {
                    for (k, v) in obj {
                        let val_str = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
                        items.push((k.clone(), val_str));
                    }
                } else if let Some(arr) = data.get("items").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(pair) = item.as_array() {
                            if pair.len() >= 2 {
                                items.push((
                                    pair[0].as_str().unwrap_or("").to_string(),
                                    pair[1].as_str().unwrap_or("").to_string(),
                                ));
                            }
                        }
                    }
                }
                FloatingContentType::Stats { items }
            }
            "form" | "search_form" | "filter" | "filters" | "search" => {
                if let Ok(mut form_data) = serde_json::from_value::<FloatingContentType>(data.clone()) {
                    if let FloatingContentType::Form { ref mut fields, .. } = form_data {
                        sanitize_form_fields(fields);
                    }
                    form_data
                } else {
                    let mut fields = Vec::new();
                    let submit_label = data.get("submit_label")
                        .and_then(|v| v.as_str())
                        .unwrap_or("🔍 Lancer la recherche")
                        .to_string();
                    let prompt_prefix = data.get("prompt_prefix")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());

                    let raw_fields = data.get("fields")
                        .and_then(|v| v.as_array())
                        .or_else(|| data.as_array());

                    if let Some(arr) = raw_fields {
                        for (idx, item) in arr.iter().enumerate() {
                            if let Ok(field) = serde_json::from_value::<FormField>(item.clone()) {
                                fields.push(field);
                            } else if let Some(obj) = item.as_object() {
                                let id = obj.get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&format!("field_{idx}"))
                                    .to_string();
                                let label = obj.get("label")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&id)
                                    .to_string();
                                let ftype = obj.get("type")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("text")
                                    .to_lowercase();

                                let field_type = match ftype.as_str() {
                                    "slider" | "number" | "gauge" | "number_slider" => {
                                        let min = obj.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0);
                                        let max = obj.get("max").and_then(|v| v.as_f64()).unwrap_or(100.0);
                                        let step = obj.get("step").and_then(|v| v.as_f64());
                                        let val = obj.get("value").and_then(|v| v.as_f64()).unwrap_or(min);
                                        let unit = obj.get("unit")
                                            .or_else(|| obj.get("suffix"))
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string();
                                        FormFieldType::NumberSlider { min, max, step, value: val, unit }
                                    }
                                    "select" | "dropdown" | "combobox" => {
                                        let options: Vec<String> = obj.get("options")
                                            .and_then(|v| v.as_array())
                                            .map(|arr| arr.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                                            .unwrap_or_default();
                                        let selected = obj.get("selected")
                                            .or_else(|| obj.get("value"))
                                            .and_then(|v| v.as_str())
                                            .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""))
                                            .to_string();
                                        FormFieldType::Select { options, selected }
                                    }
                                    "checkbox" | "check" | "bool" => {
                                        let checked = obj.get("checked")
                                            .or_else(|| obj.get("value"))
                                            .and_then(|v| v.as_bool())
                                            .unwrap_or(false);
                                        FormFieldType::Checkbox { checked }
                                    }
                                    "radio" | "choice" => {
                                        let options: Vec<String> = obj.get("options")
                                            .and_then(|v| v.as_array())
                                            .map(|arr| arr.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                                            .unwrap_or_default();
                                        let selected = obj.get("selected")
                                            .or_else(|| obj.get("value"))
                                            .and_then(|v| v.as_str())
                                            .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""))
                                            .to_string();
                                        FormFieldType::Radio { options, selected }
                                    }
                                    _ => {
                                        let placeholder = obj.get("placeholder").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                        let value = obj.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                        FormFieldType::Text { placeholder, value }
                                    }
                                };
                                fields.push(FormField { id, label, field_type });
                            }
                        }
                    }
                    sanitize_form_fields(&mut fields);
                    FloatingContentType::Form { fields, submit_label, prompt_prefix }
                }
            }
            "subtitles" | "live_subtitles" | "transcription" => {
                let text = data.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let target_window = data.get("target_window").and_then(|v| v.as_str()).map(String::from);
                FloatingContentType::Subtitles {
                    text,
                    target_window,
                    history: Vec::new(),
                }
            }
            "instrument" | "rhythm" | "drum_machine" | "boite_a_rythme" | "musique" => {
                FloatingContentType::Instrument
            }
            "virtual_keyboard" | "keyboard" | "clavier" => {
                FloatingContentType::VirtualKeyboard
            }
            "aac" | "caa" | "arasaac" | "pictograms" | "pictogrammes" => {
                FloatingContentType::AacBoard
            }
            _ => {
                let text = if let Some(s) = data.as_str() {
                    s.to_string()
                } else if let Some(t) = data.get("text").and_then(|v| v.as_str()) {
                    t.to_string()
                } else {
                    data.to_string()
                };
                FloatingContentType::Markdown { text }
            }
        };

        Self::new(clean_id, title, content)
    }

    /// Construit une retranscription détaillée et fluide pour le narrateur vocal
    /// incluant le contenu textuel et l'inventaire des interactions possibles.
    pub fn build_narrator_speech(&self) -> String {
        let mut speech = String::new();
        match &self.content {
            FloatingContentType::Markdown { text } => {
                speech.push_str(&format!("Fenêtre : {}.\n\n", self.title));
                let clean_text = crate::tts::sanitize_for_tts(text);
                speech.push_str(&clean_text);

                let mut interactions = Vec::new();
                for line in text.lines() {
                    let spans = parse_inline_markdown(line);
                    for span in spans {
                        if span.style == InlineStyle::Link {
                            let label = span.text.trim();
                            if !label.is_empty() {
                                let clean_lbl = label.trim_start_matches(['▶', '🎬', '🎵', '🎙', '📻', '📄', '🖼', '⚡', '🔗', ' ']).trim();
                                if let Some(target) = span.target {
                                    if target.starts_with("action:") || target.starts_with("prompt:") {
                                        interactions.push(format!("Action : {clean_lbl}"));
                                    } else if target.starts_with("http") {
                                        interactions.push(format!("Lien web : {clean_lbl}"));
                                    } else {
                                        interactions.push(clean_lbl.to_string());
                                    }
                                } else {
                                    interactions.push(clean_lbl.to_string());
                                }
                            }
                        }
                    }
                    let trimmed = line.trim();
                    if trimmed.starts_with("▶ ") || trimmed.starts_with("🎬 ") {
                        let v = trimmed.trim_start_matches(['▶', '🎬', ' ']).trim();
                        if !interactions.iter().any(|s| s.contains(v)) {
                            interactions.push(format!("Vidéo : {v}"));
                        }
                    } else if trimmed.starts_with("🎵 ") || trimmed.starts_with("🎙") {
                        let a = trimmed.trim_start_matches(['🎵', '🎙', ' ']).trim();
                        if !interactions.iter().any(|s| s.contains(a)) {
                            interactions.push(format!("Audio : {a}"));
                        }
                    }
                }
                interactions.dedup();
                if !interactions.is_empty() {
                    speech.push_str(". Interactions possibles : vous pouvez cliquer sur : ");
                    speech.push_str(&interactions.join(", "));
                    speech.push('.');
                }
            }
            FloatingContentType::Table { headers, rows } => {
                speech.push_str(&format!("Tableau : {}.\n", self.title));
                if !headers.is_empty() {
                    speech.push_str(&format!("Il comporte {} colonnes : {}. ", headers.len(), headers.join(", ")));
                }
                speech.push_str(&format!("Il y a {} lignes de données. ", rows.len()));
                let sample_count = rows.len().min(5);
                for (r_idx, row) in rows.iter().take(sample_count).enumerate() {
                    speech.push_str(&format!("Ligne {} : ", r_idx + 1));
                    let mut parts = Vec::new();
                    for (c_idx, cell) in row.iter().enumerate() {
                        let col_name = headers.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                        let clean_cell = crate::tts::sanitize_for_tts(cell);
                        if !col_name.is_empty() {
                            parts.push(format!("{col_name} : {clean_cell}"));
                        } else {
                            parts.push(clean_cell);
                        }
                    }
                    speech.push_str(&parts.join(", "));
                    speech.push_str(". ");
                }
                if rows.len() > sample_count {
                    speech.push_str(&format!("Et {} autres lignes disponibles. ", rows.len() - sample_count));
                }
                speech.push_str("Interactions possibles : vous pouvez cliquer sur les cellules du tableau ou copier les données.");
            }
            FloatingContentType::Stats { items } => {
                speech.push_str(&format!("Fiche d'informations : {}.\n", self.title));
                for (k, v) in items {
                    speech.push_str(&format!("{} : {}. ", k, v));
                }
                speech.push_str("Interactions possibles : vous pouvez copier ces données ou fermer la fiche.");
            }
            FloatingContentType::Form { fields, submit_label, .. } => {
                speech.push_str(&format!("Formulaire interactif : {}.\n", self.title));
                speech.push_str(&format!("Ce formulaire contient {} options. ", fields.len()));
                speech.push_str(&format!("Interactions possibles : vous pouvez modifier ces critères puis cliquer sur le bouton {} pour lancer la requête.", submit_label));
            }
            FloatingContentType::Subtitles { text, target_window, history } => {
                let all_sources = t!("commands.subtitles_source_all").to_string();
                let target = if crate::audio::is_all_sources_target(target_window.as_deref()) {
                    &all_sources
                } else {
                    target_window.as_deref().unwrap_or(&all_sources)
                };
                speech.push_str(&format!("Sous-titres en direct de {target}. "));
                if !history.is_empty() {
                    let recent: Vec<String> = history.iter().rev().take(3).map(|s| sanitize_subtitles_for_tts(s)).collect();
                    speech.push_str(&recent.into_iter().rev().collect::<Vec<_>>().join(" "));
                    speech.push(' ');
                }
                if !text.is_empty() {
                    speech.push_str(&sanitize_subtitles_for_tts(text));
                }
            }
            FloatingContentType::Instrument => {
                speech.push_str(&t!("instrument.speech_description"));
            }
            FloatingContentType::VirtualKeyboard => {
                speech.push_str(&t!("keyboard.speech_description"));
            }
            FloatingContentType::AacBoard => {
                speech.push_str(&t!("aac.speech_description"));
            }
        }
        speech
    }

    pub fn show(&mut self, ctx: &egui::Context, dwell_state: &mut DwellState, theme: &ThemeColors) -> Option<FloatingCardOutput> {
        let viewport_id = egui::ViewportId::from_hash_of(&self.id);
        if !self.open {
            ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
            return None;
        }
        let icon_prefix = match &self.content {
            FloatingContentType::Form { .. } => "📝",
            FloatingContentType::Table { .. } => "📊",
            FloatingContentType::Stats { .. } => "📈",
            FloatingContentType::Markdown { .. } => "📄",
            FloatingContentType::Subtitles { .. } => "🎙️",
            FloatingContentType::Instrument => "🎵",
            FloatingContentType::VirtualKeyboard => "⌨️",
            FloatingContentType::AacBoard => "💬",
        };
        let viewport_title = format!("{icon_prefix} {}", self.title);

        let default_size = match &self.content {
            FloatingContentType::Subtitles { .. } => [620.0, 310.0],
            FloatingContentType::Form { .. } => [460.0, 390.0],
            FloatingContentType::Markdown { .. } => [560.0, 380.0],
            FloatingContentType::Table { .. } => [580.0, 340.0],
            FloatingContentType::Instrument => [640.0, 420.0],
            FloatingContentType::VirtualKeyboard => [660.0, 324.0],
            FloatingContentType::AacBoard => [680.0, 440.0],
            _ => [480.0, 280.0],
        };

        let min_inner_size = match &self.content {
            FloatingContentType::VirtualKeyboard => [520.0, 316.0],
            _ => [320.0, 180.0],
        };

        let builder = egui::ViewportBuilder::default()
            .with_title(&viewport_title)
            .with_transparent(true)
            .with_decorations(false)
            .with_always_on_top()
            .with_inner_size(default_size)
            .with_min_inner_size(min_inner_size)
            .with_resizable(true);

        let mut requested_output = None;

        ctx.show_viewport_immediate(viewport_id, builder, |vp_ctx, _class| {
            vp_ctx.request_repaint();
            vp_ctx.set_zoom_factor(ctx.zoom_factor());
            let is_subtitles = matches!(self.content, FloatingContentType::Subtitles { .. });

            let dt = vp_ctx.input(|i| i.stable_dt).min(0.05);
            if self.closing {
                self.close_anim = (self.close_anim + dt / 0.18).min(1.0);
                vp_ctx.request_repaint();
                if self.close_anim >= 1.0 {
                    self.open = false;
                    vp_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    if is_subtitles {
                        stop_live_subtitles();
                        crate::audio::stop_live_subtitles();
                    }
                    return;
                }
            }

            let has_focus = vp_ctx.input(|i| i.viewport().focused.unwrap_or(false));
            let esc_pressed = vp_ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let close_requested = vp_ctx.input(|i| i.viewport().close_requested());
            if (has_focus && esc_pressed) || close_requested {
                if !self.closing {
                    self.closing = true;
                    self.close_anim = 0.0;
                }
            }

            let is_maximized = vp_ctx.input(|i| i.viewport().maximized.unwrap_or(false));

            let is_keyboard = matches!(self.content, FloatingContentType::VirtualKeyboard | FloatingContentType::AacBoard);
            let is_subtitles = matches!(self.content, FloatingContentType::Subtitles { .. });
            let alpha = (1.0 - self.close_anim).clamp(0.0, 1.0);
            let slide_up = self.close_anim * 55.0;

            let base_bg = if is_subtitles {
                egui::Color32::from_rgb(8, 8, 12)
            } else {
                theme.modal_bg
            };
            let bg_fill = egui::Color32::from_rgba_unmultiplied(
                base_bg.r(),
                base_bg.g(),
                base_bg.b(),
                ((base_bg.a() as f32) * alpha).round() as u8,
            );
            let border_col = egui::Color32::from_rgba_unmultiplied(
                theme.border.r(),
                theme.border.g(),
                theme.border.b(),
                ((theme.border.a() as f32) * alpha).round() as u8,
            );

            let frame_margin = if is_keyboard { egui::Margin::symmetric(10, 6) } else { egui::Margin::symmetric(12, 10) };
            let panel_frame = egui::Frame::new()
                .fill(bg_fill)
                .stroke(egui::Stroke::new(1.2, border_col))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(frame_margin);

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(vp_ctx, |ui| {
                    ui.multiply_opacity(alpha);
                    let screen_rect = ui.max_rect();
                    let anim_rect = egui::Rect::from_min_max(
                        egui::pos2(screen_rect.min.x, screen_rect.min.y - slide_up),
                        egui::pos2(screen_rect.max.x, screen_rect.max.y - slide_up),
                    );

                    ui.scope_builder(egui::UiBuilder::new().max_rect(anim_rect), |ui| {
                        panel_frame.show(ui, |ui| {
                            // Barre d'en-tête volante : déplaçable par clic-glissé avec bouton fermer
                            let header_resp = ui.horizontal(|ui| {
                                let title_resp = ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&viewport_title)
                                            .strong()
                                            .size(13.0)
                                            .color(theme.accent),
                                    )
                                        .sense(egui::Sense::drag()),
                                );

                                if title_resp.dragged() {
                                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                                }

                                // Bouton d'accessibilité pour la lecture vocale complète
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add_space(8.0);
                                    let read_label = t!("ui.card_read_button").to_string();
                                    let read_tooltip = t!("ui.card_read_tooltip").to_string();
                                    let read_btn = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(read_label)
                                                .size(10.5)
                                                .color(theme.text_user)
                                                .strong(),
                                        )
                                            .fill(theme.tab_inactive_bg)
                                            .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                            .small()
                                            .corner_radius(egui::CornerRadius::same(4)),
                                    ).on_hover_text(read_tooltip);
                                    let read_btn_id = ui.make_persistent_id(format!("dwell_read_card_{}", self.id));
                                    if apply_dwell_to_response(ui, dwell_state, read_btn_id, &read_btn) {
                                        dwell_state.lock_id(read_btn_id, std::time::Duration::from_secs(6));
                                        requested_output = Some(FloatingCardOutput::Speak(self.build_narrator_speech()));
                                    }

                                    // Raccourcis et boutons de copie pour le contenu Markdown
                                    if let FloatingContentType::Markdown { ref text } = self.content {
                                        let copy_all = ui.input(|i| {
                                            (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::C)
                                        });
                                        let select_all = ui.input(|i| {
                                            (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A)
                                        });

                                        if select_all || copy_all {
                                            set_clipboard_text(text);
                                            ui.ctx().copy_text(text.clone());
                                            play_earcon(Earcon::Success);
                                        }

                                        let copy_label = t!("ui.card_copy_all_btn").to_string();
                                        let copy_btn = ui.add(
                                            egui::Button::new(
                                                egui::RichText::new(copy_label)
                                                    .size(10.5)
                                                    .color(theme.accent_text),
                                            )
                                                .fill(theme.tab_inactive_bg)
                                                .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                                                .small()
                                                .corner_radius(egui::CornerRadius::same(4)),
                                        );
                                        let copy_btn_id = ui.make_persistent_id(format!("dwell_copy_all_{}", self.id));
                                        if apply_dwell_to_response(ui, dwell_state, copy_btn_id, &copy_btn) {
                                            set_clipboard_text(text);
                                            ui.ctx().copy_text(text.clone());
                                            play_earcon(Earcon::Success);
                                        }
                                    }
                                });

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let close_btn = ui.button(
                                        egui::RichText::new("✕")
                                            .size(12.5)
                                            .color(egui::Color32::from_rgb(255, 130, 130)),
                                    ).on_hover_text(t!("ui.btn_close"));
                                    let close_id = ui.make_persistent_id(format!("dwell_close_card_{}", self.id));
                                    if apply_dwell_to_response(ui, dwell_state, close_id, &close_btn) {
                                        self.closing = true;
                                        self.close_anim = 0.0;
                                    }

                                    let max_icon = if is_maximized { "⧉" } else { "□" };
                                    let max_btn = ui.button(
                                        egui::RichText::new(max_icon)
                                            .size(11.0)
                                            .color(theme.text_secondary),
                                    ).on_hover_text(if is_maximized { t!("ui.btn_restore") } else { t!("ui.btn_maximize") });
                                    let max_id = ui.make_persistent_id(format!("dwell_max_card_{}", self.id));
                                    if apply_dwell_to_response(ui, dwell_state, max_id, &max_btn) {
                                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                                    }
                                });
                            });

                            if header_resp.response.dragged() {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }

                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(4.0);

                            let card_id = self.id.clone();
                            let card_title = self.title.clone();
                            let mut close_window = false;

                            let shrink_y = matches!(self.content, FloatingContentType::VirtualKeyboard | FloatingContentType::AacBoard);
                            egui::ScrollArea::vertical()
                                .id_salt(format!("card_scroll_vert_{card_id}"))
                                .auto_shrink([false, shrink_y])
                                .show(ui, |ui| {
                                    handle_drag_to_scroll(ui, false, true);
                                    match &mut self.content {
                                        FloatingContentType::Table { headers, rows } => {
                                            if headers.is_empty() && rows.is_empty() {
                                                ui.label(egui::RichText::new("Tableau vide").italics().color(theme.text_secondary));
                                                return;
                                            }

                                            let mut full_table_md = String::new();
                                            if !headers.is_empty() {
                                                full_table_md.push_str(&format!("| {} |\n", headers.join(" | ")));
                                                let sep: Vec<String> = headers.iter().map(|h| "-".repeat(h.len().max(3))).collect();
                                                full_table_md.push_str(&format!("| {} |\n", sep.join(" | ")));
                                            }
                                            for r in rows.iter() {
                                                full_table_md.push_str(&format!("| {} |\n", r.join(" | ")));
                                            }

                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new("📊 Données").size(11.0).color(theme.accent).strong());
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    let copy_tbl = ui.add(
                                                        egui::Button::new(
                                                            egui::RichText::new("📋 Copier le tableau")
                                                                .size(10.5)
                                                                .color(theme.accent_text),
                                                        )
                                                            .small()
                                                            .corner_radius(egui::CornerRadius::same(4)),
                                                    );
                                                    let copy_tbl_id = ui.make_persistent_id(format!("dwell_copy_table_{}", self.id));
                                                    if apply_dwell_to_response(ui, dwell_state, copy_tbl_id, &copy_tbl) {
                                                        set_clipboard_text(&full_table_md);
                                                        ui.ctx().copy_text(full_table_md.clone());
                                                        play_earcon(Earcon::Success);
                                                    }
                                                });
                                            });
                                            ui.add_space(2.0);

                                            let num_cols = headers.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(1));
                                            let col_lens = calculate_col_lengths(headers, rows, num_cols);
                                            let avail_w = ui.available_width();
                                            let col_widths = calculate_proportional_col_widths(&col_lens, avail_w, 14.0);

                                            egui::ScrollArea::horizontal()
                                                .id_salt(format!("card_tbl_scroll_horiz_{card_id}"))
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    handle_drag_to_scroll(ui, true, false);
                                                    egui::Grid::new(format!("grid_{card_id}"))
                                                        .striped(true)
                                                        .spacing([14.0, 6.0])
                                                        .min_col_width(0.0)
                                                        .show(ui, |ui| {
                                                            for (c_idx, h) in headers.iter().enumerate() {
                                                                let w = col_widths.get(c_idx).copied().unwrap_or(85.0);
                                                                render_table_cell(ui, h, theme.accent, headers, &full_table_md, true, w, dwell_state, &format!("th_{card_id}_{c_idx}"), theme);
                                                            }
                                                            ui.end_row();

                                                            for (r_idx, row) in rows.iter().enumerate() {
                                                                for (c_idx, cell) in row.iter().enumerate() {
                                                                    let text_color = if c_idx == 0 {
                                                                        theme.text_primary
                                                                    } else {
                                                                        theme.text_secondary
                                                                    };
                                                                    let w = col_widths.get(c_idx).copied().unwrap_or(85.0);
                                                                    if let Some(act) = render_table_cell(ui, cell, text_color, row, &full_table_md, false, w, dwell_state, &format!("td_{card_id}_{r_idx}_{c_idx}"), theme) {
                                                                        requested_output = Some(FloatingCardOutput::Prompt(act));
                                                                    }
                                                                }
                                                                ui.end_row();
                                                            }
                                                        });
                                                });
                                        }
                                        FloatingContentType::Stats { items } => {
                                            ui.vertical(|ui| {
                                                for (k, v) in items.iter() {
                                                    ui.horizontal(|ui| {
                                                        ui.label(egui::RichText::new(format!("{k} :")).color(theme.text_secondary));
                                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                            ui.label(
                                                                egui::RichText::new(v)
                                                                    .strong()
                                                                    .color(theme.text_user),
                                                            );
                                                        });
                                                    });
                                                    ui.separator();
                                                }
                                            });
                                        }
                                        FloatingContentType::Markdown { text } => {
                                            if self.id == "card_changelog" {
                                                if let Ok(guard) = CHANGELOG_CACHE.lock() {
                                                    if let Some(ref downloaded) = *guard {
                                                        if text != downloaded {
                                                            *text = downloaded.clone();
                                                        }
                                                    }
                                                }
                                            }

                                            // Permet le clic droit pour copier l'ensemble du Markdown
                                            let full_rect = ui.available_rect_before_wrap();
                                            let bg_resp = ui.interact(full_rect, ui.scope_id().with("md_bg_context"), egui::Sense::click());
                                            bg_resp.context_menu(|ui| {
                                                if ui.button("📋 Tout copier (Ctrl+C / Ctrl+A)").clicked() {
                                                    set_clipboard_text(text);
                                                    ui.ctx().copy_text(text.clone());
                                                    play_earcon(Earcon::Success);
                                                    ui.close();
                                                }
                                            });

                                            let select_or_copy = ui.input(|i| {
                                                (i.modifiers.ctrl || i.modifiers.command) && (i.key_pressed(egui::Key::C) || i.key_pressed(egui::Key::A))
                                            });
                                            if select_or_copy && (bg_resp.hovered() || ui.rect_contains_pointer(full_rect)) {
                                                set_clipboard_text(text);
                                                ui.ctx().copy_text(text.clone());
                                                play_earcon(Earcon::Success);
                                            }

                                            if let Some(prompt) = render_markdown(ui, text, &card_id, dwell_state, theme) {
                                                requested_output = Some(FloatingCardOutput::Prompt(prompt));
                                            }
                                        }
                                        FloatingContentType::Form { fields, submit_label, prompt_prefix } => {
                                            let mut form_submitted = false;

                                            ui.vertical(|ui| {
                                                for (f_idx, field) in fields.iter_mut().enumerate() {
                                                    ui.push_id((f_idx, &field.id), |ui| {
                                                        ui.add_space(3.0);
                                                        match &mut field.field_type {
                                                            FormFieldType::Checkbox { checked } => {
                                                                let resp = ui.checkbox(
                                                                    checked,
                                                                    egui::RichText::new(&field.label)
                                                                        .size(12.5)
                                                                        .color(theme.text_primary),
                                                                );
                                                                resp.on_hover_text(format!("Activer/Désactiver : {}", field.label));
                                                            }
                                                            FormFieldType::Text { placeholder, value } => {
                                                                ui.label(
                                                                    egui::RichText::new(&field.label)
                                                                        .size(11.5)
                                                                        .color(theme.accent)
                                                                        .strong(),
                                                                );
                                                                ui.add_space(1.0);
                                                                let field_input_id = ui.make_persistent_id(format!("input_{card_id}_{f_idx}_{}", field.id));
                                                                crate::overlay::render_accessible_input(
                                                                    ui,
                                                                    field_input_id,
                                                                    value,
                                                                    placeholder.as_str(),
                                                                    false,
                                                                    Some(ui.available_width()),
                                                                    None,
                                                                    false,
                                                                    theme,
                                                                );
                                                            }
                                                            FormFieldType::NumberSlider { min, max, step, value, unit } => {
                                                                ui.horizontal(|ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(&field.label)
                                                                            .size(11.5)
                                                                            .color(theme.accent)
                                                                            .strong(),
                                                                    );
                                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                        let display_val = if unit.is_empty() {
                                                                            format!("{:.0}", *value)
                                                                        } else {
                                                                            format!("{:.0} {}", *value, unit)
                                                                        };
                                                                        ui.label(
                                                                            egui::RichText::new(display_val)
                                                                                .size(12.0)
                                                                                .color(theme.text_user)
                                                                                .strong(),
                                                                        );
                                                                    });
                                                                });
                                                                ui.add_space(1.0);
                                                                let mut slider = egui::Slider::new(value, *min..=*max)
                                                                    .show_value(false);
                                                                if let Some(s) = step {
                                                                    slider = slider.step_by(*s);
                                                                }
                                                                ui.add_sized([ui.available_width(), 20.0], slider);
                                                            }
                                                            FormFieldType::Select { options, selected } => {
                                                                ui.label(
                                                                    egui::RichText::new(&field.label)
                                                                        .size(11.5)
                                                                        .color(theme.accent)
                                                                        .strong(),
                                                                );
                                                                ui.add_space(1.0);
                                                                let combo_id = format!("combo_{card_id}_{f_idx}_{}", field.id);
                                                                egui::ComboBox::from_id_salt(combo_id)
                                                                    .selected_text(selected.as_str())
                                                                    .width(ui.available_width().max(120.0))
                                                                    .show_ui(ui, |ui| {
                                                                        for (opt_idx, opt) in options.iter().enumerate() {
                                                                            ui.push_id(opt_idx, |ui| {
                                                                                ui.selectable_value(selected, opt.clone(), opt.as_str());
                                                                            });
                                                                        }
                                                                    });
                                                            }
                                                            FormFieldType::Radio { options, selected } => {
                                                                ui.label(
                                                                    egui::RichText::new(&field.label)
                                                                        .size(11.5)
                                                                        .color(theme.accent)
                                                                        .strong(),
                                                                );
                                                                ui.add_space(2.0);
                                                                ui.horizontal_wrapped(|ui| {
                                                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                                                                    for (opt_idx, opt) in options.iter().enumerate() {
                                                                        ui.push_id(opt_idx, |ui| {
                                                                            ui.radio_value(selected, opt.clone(), opt.as_str());
                                                                        });
                                                                    }
                                                                });
                                                            }
                                                        }
                                                        ui.add_space(4.0);
                                                    });
                                                }

                                                ui.add_space(6.0);
                                                ui.separator();
                                                ui.add_space(6.0);

                                                ui.horizontal(|ui| {
                                                    let submit_btn = egui::Button::new(
                                                        egui::RichText::new(submit_label.as_str())
                                                            .strong()
                                                            .size(12.5)
                                                            .color(theme.control_bg),
                                                    )
                                                        .fill(theme.accent)
                                                        .corner_radius(egui::CornerRadius::same(6))
                                                        .min_size(egui::vec2(130.0, 26.0));

                                                    let submit_resp = ui.add(submit_btn).on_hover_text("Valider les critères et lancer la requête");
                                                    let submit_id = ui.make_persistent_id(format!("dwell_form_submit_{}", self.id));
                                                    if apply_dwell_to_response(ui, dwell_state, submit_id, &submit_resp) {
                                                        form_submitted = true;
                                                    }

                                                    let cancel_resp = ui.button(t!("ui.btn_cancel"));
                                                    let cancel_id = ui.make_persistent_id(format!("dwell_form_cancel_{}", self.id));
                                                    if apply_dwell_to_response(ui, dwell_state, cancel_id, &cancel_resp) {
                                                        close_window = true;
                                                    }
                                                });
                                            });

                                            if form_submitted {
                                                let mut prompt_lines = Vec::new();
                                                if let Some(prefix) = prompt_prefix {
                                                    if !prefix.trim().is_empty() {
                                                        prompt_lines.push(prefix.trim().to_string());
                                                    }
                                                } else {
                                                    prompt_lines.push(format!("Consigne de recherche ({card_title}) :"));
                                                }

                                                for field in fields.iter() {
                                                    match &field.field_type {
                                                        FormFieldType::Text { value, .. } => {
                                                            if !value.trim().is_empty() {
                                                                prompt_lines.push(format!("- {} : {}", field.label, value.trim()));
                                                            }
                                                        }
                                                        FormFieldType::NumberSlider { value, unit, .. } => {
                                                            if unit.is_empty() {
                                                                prompt_lines.push(format!("- {} : {:.0}", field.label, value));
                                                            } else {
                                                                prompt_lines.push(format!("- {} : {:.0} {}", field.label, value, unit));
                                                            }
                                                        }
                                                        FormFieldType::Select { selected, .. } => {
                                                            if !selected.trim().is_empty() {
                                                                prompt_lines.push(format!("- {} : {}", field.label, selected.trim()));
                                                            }
                                                        }
                                                        FormFieldType::Checkbox { checked } => {
                                                            prompt_lines.push(format!("- {} : {}", field.label, if *checked { "Oui" } else { "Non" }));
                                                        }
                                                        FormFieldType::Radio { selected, .. } => {
                                                            if !selected.trim().is_empty() {
                                                                prompt_lines.push(format!("- {} : {}", field.label, selected.trim()));
                                                            }
                                                        }
                                                    }
                                                }
                                                close_window = true;
                                                requested_output = Some(FloatingCardOutput::Prompt(prompt_lines.join("\n")));
                                            }
                                        }
                                        FloatingContentType::Subtitles { text: card_text, target_window, history } => {
                                            let live_state = get_live_subtitles_state();
                                            let spectrum = live_state.as_ref().map(|s| s.spectrum).unwrap_or([0.0; 16]);
                                            let active_text = live_state.as_ref().map(|s| s.current_text.clone()).unwrap_or_else(|| card_text.clone());
                                            let all_history = live_state.as_ref().map(|s| s.history.clone()).unwrap_or_else(|| history.clone());

                                            ui.vertical(|ui| {
                                                // 1. Barre d'état live avec indicateur clignotant
                                                ui.horizontal(|ui| {
                                                    let pulse = (ui.input(|i| i.time) * 4.5).sin().abs() as f32;
                                                    let dot_color = egui::Color32::from_rgb(255, (40.0 + 40.0 * pulse) as u8, 40);
                                                    let live_badge_str = t!("commands.subtitles_live_badge").to_string();
                                                    ui.label(egui::RichText::new("●").size(14.0).color(dot_color));
                                                    ui.label(egui::RichText::new(live_badge_str).size(11.0).color(dot_color).strong());
                                                    ui.label(
                                                        egui::RichText::new("⚡ <150 ms")
                                                            .size(10.0)
                                                            .color(egui::Color32::from_rgb(0, 229, 255))
                                                            .strong(),
                                                    );

                                                    let is_trans = crate::audio::is_live_subtitles_translate();

                                                    ui.add_space(6.0);

                                                    let trans_toggle_str = t!("commands.subtitles_translation_toggle").to_string();
                                                    let trans_btn = ui.selectable_label(
                                                        is_trans,
                                                        egui::RichText::new(trans_toggle_str).size(10.5),
                                                    ).on_hover_text("Traduire instantanément la parole étrangère");
                                                    if trans_btn.clicked() {
                                                        crate::audio::set_live_subtitles_translate(!is_trans);
                                                    }

                                                    // Sélecteur de source de sous-titres (Tous / Fenêtres applicatives / Micro)
                                                    let all_sources_label = t!("commands.subtitles_source_all").to_string();
                                                    let mic_label = t!("commands.subtitles_source_mic").to_string();
                                                    let source_prefix = t!("commands.subtitles_source_label").to_string();
                                                    let is_all = crate::audio::is_all_sources_target(target_window.as_deref());
                                                    let is_mic = target_window.as_deref().map_or(false, |s| {
                                                        let low = s.to_lowercase();
                                                        low.contains("micro") || low == "mic"
                                                    });

                                                    let current_display = if is_all {
                                                        all_sources_label.clone()
                                                    } else if is_mic {
                                                        mic_label.clone()
                                                    } else {
                                                        target_window.as_deref().unwrap_or(&all_sources_label).to_string()
                                                    };

                                                    ui.add_space(4.0);
                                                    ui.label(egui::RichText::new(&source_prefix).size(10.5).color(theme.text_secondary));

                                                    let user_wins = crate::window_util::list_user_windows();
                                                    let mut open_windows: Vec<String> = user_wins
                                                        .into_iter()
                                                        .map(|(_, title)| title.trim().to_string())
                                                        .filter(|t| !t.is_empty() && !t.to_lowercase().contains("libertide") && t != "Program Manager")
                                                        .collect();
                                                    open_windows.dedup();

                                                    let mut selected_source = current_display.clone();
                                                    let mut source_changed = false;

                                                    let display_truncated = if current_display.chars().count() > 22 {
                                                        let mut s: String = current_display.chars().take(20).collect();
                                                        s.push('…');
                                                        s
                                                    } else {
                                                        current_display.clone()
                                                    };

                                                    let combo_id = format!("subtitles_source_combo_{}", self.id);
                                                    egui::ComboBox::from_id_salt(combo_id)
                                                        .selected_text(egui::RichText::new(display_truncated).size(10.5).color(theme.accent).strong())
                                                        .width(140.0)
                                                        .show_ui(ui, |ui| {
                                                            if ui.selectable_value(&mut selected_source, all_sources_label.clone(), format!("🌐 {all_sources_label}")).clicked() {
                                                                source_changed = true;
                                                            }
                                                            ui.separator();
                                                            for win in &open_windows {
                                                                let item_label = if win.chars().count() > 34 {
                                                                    let mut s: String = win.chars().take(31).collect();
                                                                    s.push('…');
                                                                    s
                                                                } else {
                                                                    win.clone()
                                                                };
                                                                if ui.selectable_value(&mut selected_source, win.clone(), format!("🪟 {item_label}")).clicked() {
                                                                    source_changed = true;
                                                                }
                                                            }
                                                            ui.separator();
                                                            if ui.selectable_value(&mut selected_source, mic_label.clone(), format!("🎙️ {mic_label}")).clicked() {
                                                                source_changed = true;
                                                            }
                                                        });

                                                    if source_changed {
                                                        if selected_source == all_sources_label {
                                                            *target_window = None;
                                                            crate::audio::set_live_subtitles_target(None);
                                                            self.title = t!("commands.subtitles_title").to_string();
                                                        } else if selected_source == mic_label {
                                                            *target_window = Some("Microphone".to_string());
                                                            crate::audio::set_live_subtitles_target(Some("Microphone".to_string()));
                                                            self.title = format!("{} ({})", t!("commands.subtitles_title"), mic_label);
                                                        } else {
                                                            *target_window = Some(selected_source.clone());
                                                            crate::audio::set_live_subtitles_target(Some(selected_source.clone()));
                                                            self.title = selected_source.clone();
                                                        }
                                                        play_earcon(Earcon::Success);
                                                    }

                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let stop_btn = ui.add(
                                                            egui::Button::new(
                                                                egui::RichText::new("⏹ Arrêter")
                                                                    .size(10.5)
                                                                    .color(egui::Color32::from_rgb(255, 120, 120)),
                                                            )
                                                                .small()
                                                                .corner_radius(egui::CornerRadius::same(4)),
                                                        );
                                                        if stop_btn.clicked() {
                                                            stop_live_subtitles();
                                                            crate::audio::stop_live_subtitles();
                                                            close_window = true;
                                                        }

                                                        let copy_txt_btn = ui.add(
                                                            egui::Button::new(
                                                                egui::RichText::new("📋 Copier")
                                                                    .size(10.5)
                                                                    .color(theme.accent_text),
                                                            )
                                                                .small()
                                                                .corner_radius(egui::CornerRadius::same(4)),
                                                        );
                                                        if copy_txt_btn.clicked() {
                                                            let mut full_sub = all_history.join("\n");
                                                            if !active_text.is_empty() {
                                                                full_sub.push('\n');
                                                                full_sub.push_str(&active_text);
                                                            }
                                                            set_clipboard_text(&full_sub);
                                                            play_earcon(Earcon::Success);
                                                        }
                                                    });
                                                });

                                                ui.add_space(6.0);

                                                // 2. Égaliseur de flux spectral (16 barres néon animées)
                                                let (spec_rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
                                                let painter = ui.painter();
                                                let num_bars = 16;
                                                let spacing = 3.0;
                                                let bar_w = ((spec_rect.width() - (num_bars as f32 - 1.0) * spacing) / num_bars as f32).max(2.0);

                                                // Ligne de sol
                                                painter.hline(spec_rect.x_range(), spec_rect.bottom(), egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 30)));

                                                for b in 0..num_bars {
                                                    let mag = spectrum[b].clamp(0.0, 1.0);
                                                    let bar_h = (spec_rect.height() * mag).max(2.5);
                                                    let bx = spec_rect.min.x + b as f32 * (bar_w + spacing);
                                                    let by = spec_rect.bottom() - bar_h;
                                                    let bar_r = egui::Rect::from_min_max(egui::pos2(bx, by), egui::pos2(bx + bar_w, spec_rect.bottom()));

                                                    // Emplacement fantôme en arrière-plan (silhouette des barres)
                                                    let ghost_r = egui::Rect::from_min_max(egui::pos2(bx, spec_rect.top()), egui::pos2(bx + bar_w, spec_rect.bottom()));
                                                    painter.rect_filled(ghost_r, egui::CornerRadius::same(2), egui::Color32::from_rgba_unmultiplied(255, 255, 255, 8));

                                                    // 1. Dégradé horizontal continu selon la fréquence (Basses -> Aigus)
                                                    let freq_t = (b as f32 / (num_bars as f32 - 1.0).max(1.0)).clamp(0.0, 1.0);
                                                    let base_color = if freq_t < 0.35 {
                                                        let f = freq_t / 0.35;
                                                        interpolate_color(egui::Color32::from_rgb(0, 210, 255), egui::Color32::from_rgb(0, 235, 135), f)
                                                    } else if freq_t < 0.70 {
                                                        let f = (freq_t - 0.35) / 0.35;
                                                        interpolate_color(egui::Color32::from_rgb(0, 235, 135), egui::Color32::from_rgb(255, 215, 30), f)
                                                    } else {
                                                        let f = (freq_t - 0.70) / 0.30;
                                                        interpolate_color(egui::Color32::from_rgb(255, 215, 30), egui::Color32::from_rgb(255, 60, 130), f)
                                                    };

                                                    // 2. Dégradé vertical d'intensité (du bas de l'écran vers le pic sonore)
                                                    if bar_h <= 4.0 {
                                                        let low_color = egui::Color32::from_rgba_unmultiplied(
                                                            (base_color.r() as f32 * 0.7) as u8,
                                                            (base_color.g() as f32 * 0.7) as u8,
                                                            (base_color.b() as f32 * 0.7) as u8,
                                                            180,
                                                        );
                                                        painter.rect_filled(bar_r, egui::CornerRadius::same(2), low_color);
                                                    } else {
                                                        let num_slices = ((bar_h / 3.0).ceil() as usize).clamp(2, 10);
                                                        let slice_h = bar_h / num_slices as f32;
                                                        for s in 0..num_slices {
                                                            let sy0 = (spec_rect.bottom() - (s + 1) as f32 * slice_h).max(by);
                                                            let sy1 = spec_rect.bottom() - (s as f32 * slice_h);
                                                            let slice_r = egui::Rect::from_min_max(egui::pos2(bx, sy0), egui::pos2(bx + bar_w, sy1));

                                                            let height_t = (s as f32 / (num_slices - 1) as f32).clamp(0.0, 1.0);
                                                            let lum = 0.55 + 0.55 * height_t;
                                                            let r = ((base_color.r() as f32 * lum).min(255.0) + 20.0 * height_t).min(255.0) as u8;
                                                            let g = ((base_color.g() as f32 * lum).min(255.0) + 20.0 * height_t).min(255.0) as u8;
                                                            let b_col = ((base_color.b() as f32 * lum).min(255.0) + 20.0 * height_t).min(255.0) as u8;
                                                            let alpha = (175.0 + 80.0 * height_t).min(255.0) as u8;
                                                            let slice_color = egui::Color32::from_rgba_unmultiplied(r, g, b_col, alpha);

                                                            let corner_radius = if s == num_slices - 1 {
                                                                egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }
                                                            } else if s == 0 {
                                                                egui::CornerRadius { nw: 0, ne: 0, sw: 1, se: 1 }
                                                            } else {
                                                                egui::CornerRadius::same(0)
                                                            };
                                                            painter.rect_filled(slice_r, corner_radius, slice_color);
                                                        }
                                                    }

                                                    // 3. Indicateur de crête lumineux au sommet
                                                    if bar_h > 5.0 {
                                                        let cap_r = egui::Rect::from_min_max(
                                                            egui::pos2(bx, (by - 1.5).max(spec_rect.top())),
                                                            egui::pos2(bx + bar_w, by + 0.5),
                                                        );
                                                        let cap_color = egui::Color32::from_rgba_unmultiplied(
                                                            base_color.r().saturating_add(45),
                                                            base_color.g().saturating_add(45),
                                                            base_color.b().saturating_add(45),
                                                            240,
                                                        );
                                                        painter.rect_filled(cap_r, egui::CornerRadius::same(1), cap_color);
                                                    }
                                                }

                                                ui.add_space(8.0);
                                                ui.separator();
                                                ui.add_space(6.0);

                                                // 3. Zone de texte des sous-titres (Fond noir, typographie grand format)
                                                egui::Frame::new()
                                                    .fill(egui::Color32::from_rgb(4, 4, 6))
                                                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20)))
                                                    .corner_radius(egui::CornerRadius::same(8))
                                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                                    .show(ui, |ui| {
                                                        egui::ScrollArea::vertical()
                                                            .id_salt("subtitles_text_scroll")
                                                            .stick_to_bottom(true)
                                                            .auto_shrink([false, false])
                                                            .show(ui, |ui| {
                                                                // Lignes passées
                                                                for past in all_history.iter().rev().take(6).rev() {
                                                                    render_subtitle_line(ui, past, 13.5, false);
                                                                    ui.add_space(2.0);
                                                                }

                                                                // Ligne active courante
                                                                if !active_text.is_empty() {
                                                                    render_subtitle_line(ui, &active_text, 18.5, true);
                                                                } else if all_history.is_empty() {
                                                                    ui.label(
                                                                        egui::RichText::new(t!("commands.subtitles_waiting_voice"))
                                                                            .size(14.0)
                                                                            .italics()
                                                                            .color(egui::Color32::from_rgb(100, 115, 135)),
                                                                    );
                                                                }
                                                            });
                                                    });
                                            });
                                        }
                                        FloatingContentType::Instrument => {
                                            crate::instrument::render_instrument_view(ui, dwell_state, theme);
                                        }
                                        FloatingContentType::VirtualKeyboard => {
                                            if let Some(out) = crate::virtual_keyboard::render_keyboard_view(ui, dwell_state, theme) {
                                                requested_output = Some(out);
                                            }
                                        }
                                        FloatingContentType::AacBoard => {
                                            if let Some(out) = crate::virtual_keyboard::render_aac_board_view(ui, dwell_state, theme) {
                                                requested_output = Some(out);
                                            }
                                        }
                                    }
                                });

                            // Zones de redimensionnement interactif sur le pourtour et poignée visuelle aux coins
                            if !is_maximized && !self.closing {
                                let screen_rect = ui.ctx().input(|i| i.content_rect());
                                let total_w = screen_rect.width();
                                let total_h = screen_rect.height();
                                let min = screen_rect.min;
                                let border_thickness = 6.0;

                                let resize_zones = [
                                    // Bord haut et coins hauts
                                    (egui::Rect::from_min_size(min, egui::vec2(border_thickness, border_thickness)), egui::viewport::ResizeDirection::NorthWest, egui::CursorIcon::ResizeNorthWest),
                                    (egui::Rect::from_min_size(egui::pos2(min.x + total_w - border_thickness, min.y), egui::vec2(border_thickness, border_thickness)), egui::viewport::ResizeDirection::NorthEast, egui::CursorIcon::ResizeNorthEast),
                                    (egui::Rect::from_min_size(egui::pos2(min.x + border_thickness, min.y), egui::vec2((total_w - 2.0 * border_thickness).max(0.0), border_thickness)), egui::viewport::ResizeDirection::North, egui::CursorIcon::ResizeNorth),

                                    // Côtés gauche et droite
                                    (egui::Rect::from_min_size(egui::pos2(min.x, min.y + border_thickness), egui::vec2(border_thickness, (total_h - 2.0 * border_thickness).max(0.0))), egui::viewport::ResizeDirection::West, egui::CursorIcon::ResizeWest),
                                    (egui::Rect::from_min_size(egui::pos2(min.x + total_w - border_thickness, min.y + border_thickness), egui::vec2(border_thickness, (total_h - 2.0 * border_thickness).max(0.0))), egui::viewport::ResizeDirection::East, egui::CursorIcon::ResizeEast),

                                    // Bord bas et coins bas
                                    (egui::Rect::from_min_size(egui::pos2(min.x, min.y + total_h - border_thickness), egui::vec2(border_thickness, border_thickness)), egui::viewport::ResizeDirection::SouthWest, egui::CursorIcon::ResizeSouthWest),
                                    (egui::Rect::from_min_size(egui::pos2(min.x + total_w - border_thickness, min.y + total_h - border_thickness), egui::vec2(border_thickness, border_thickness)), egui::viewport::ResizeDirection::SouthEast, egui::CursorIcon::ResizeSouthEast),
                                    (egui::Rect::from_min_size(egui::pos2(min.x + border_thickness, min.y + total_h - border_thickness), egui::vec2((total_w - 2.0 * border_thickness).max(0.0), border_thickness)), egui::viewport::ResizeDirection::South, egui::CursorIcon::ResizeSouth),
                                ];

                                for (rect, direction, cursor_icon) in resize_zones {
                                    let resp = ui.interact(rect, ui.scope_id().with(format!("card_resize_{:?}_{card_id}", direction)), egui::Sense::drag());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(cursor_icon);
                                    }
                                    if resp.drag_started() {
                                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
                                    }
                                }

                                let painter = ui.painter();
                                let grip_se = egui::Rect::from_min_size(egui::pos2(min.x + total_w - 12.0, min.y + total_h - 12.0), egui::vec2(10.0, 10.0));
                                painter.line_segment(
                                    [egui::pos2(grip_se.min.x, grip_se.max.y), egui::pos2(grip_se.max.x, grip_se.min.y)],
                                    egui::Stroke::new(1.0, theme.border),
                                );
                                painter.line_segment(
                                    [egui::pos2(grip_se.min.x + 3.0, grip_se.max.y), egui::pos2(grip_se.max.x, grip_se.min.y + 3.0)],
                                    egui::Stroke::new(1.0, theme.border_subtle),
                                );
                            }

                            if close_window && !self.closing {
                                self.closing = true;
                                self.close_anim = 0.0;
                            }
                        });
                    });
                });
        });
        if self.open {
            ctx.request_repaint_of(viewport_id);
        } else {
            ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
        }

        requested_output
    }
}

/// Affiche une ligne de sous-titres avec pilule de locuteur stylisée et séparation nette du contenu
fn render_subtitle_line(
    ui: &mut egui::Ui,
    line: &str,
    font_size: f32,
    is_active: bool,
) {
    let parsed = parse_subtitle_line(line);
    let alpha = if is_active { 255 } else { 150 };

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 3.0);

        if let Some((spk_id, badge_label)) = &parsed.speaker {
            let color = get_timber_color(*spk_id);
            let pill_color = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
            let bg_alpha = if is_active { 38 } else { 22 };
            let pill_bg = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), bg_alpha);
            let border_alpha = if is_active { 130 } else { 65 };
            let pill_border = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), border_alpha);

            let badge_font_size = (font_size - 3.5).clamp(10.0, 13.0);

            egui::Frame::new()
                .fill(pill_bg)
                .stroke(egui::Stroke::new(1.0, pill_border))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(badge_label)
                            .size(badge_font_size)
                            .color(pill_color)
                            .strong(),
                    );
                });
        }

        let text_color = if is_active {
            if parsed.is_translation {
                egui::Color32::from_rgb(180, 220, 255)
            } else if let Some((spk_id, _)) = parsed.speaker {
                let color = get_timber_color(spk_id);
                // Éclaircit légèrement la teinte du locuteur pour une lisibilité textuelle maximale sur fond sombre
                egui::Color32::from_rgb(
                    ((color.r() as u16 + 255 * 2) / 3) as u8,
                    ((color.g() as u16 + 255 * 2) / 3) as u8,
                    ((color.b() as u16 + 255 * 2) / 3) as u8,
                )
            } else {
                egui::Color32::from_rgb(255, 240, 140)
            }
        } else {
            if parsed.is_translation {
                egui::Color32::from_rgba_unmultiplied(180, 220, 255, 150)
            } else if let Some((spk_id, _)) = parsed.speaker {
                let color = get_timber_color(spk_id);
                egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 170)
            } else {
                egui::Color32::from_rgba_unmultiplied(160, 175, 195, 160)
            }
        };

        if !parsed.text.is_empty() {
            if is_active {
                let words: Vec<&str> = parsed.text.split_whitespace().collect();
                let total_words = words.len();
                for (w_idx, &word) in words.iter().enumerate() {
                    let is_latest = total_words > 0 && w_idx >= total_words.saturating_sub(2);
                    let w_color = if is_latest {
                        egui::Color32::from_rgb(255, 255, 255)
                    } else {
                        text_color
                    };
                    let mut rt = egui::RichText::new(word)
                        .size(font_size)
                        .color(w_color)
                        .strong();
                    if is_latest {
                        rt = rt.underline();
                    }
                    ui.add(egui::Label::new(rt));
                }
                let blink = (ui.input(|i| i.time) * 4.0).sin().abs() > 0.3;
                if blink {
                    ui.label(
                        egui::RichText::new("▎")
                            .size(font_size)
                            .color(egui::Color32::from_rgb(0, 229, 255)),
                    );
                }
            } else {
                let rt = egui::RichText::new(parsed.text)
                    .size(font_size)
                    .color(text_color);
                ui.add(egui::Label::new(rt).wrap());
            }
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineStyle {
    Normal,
    Bold,
    Italic,
    BoldItalic,
    Code,
    Strike,
    Link,
}

struct InlineSpan<'a> {
    text: &'a str,
    style: InlineStyle,
    target: Option<&'a str>,
}

fn parse_inline_markdown(line: &str) -> Vec<InlineSpan<'_>> {
    let mut spans = Vec::new();
    let mut i = 0;
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut plain_start = 0;

    while i < len {
        if bytes[i] == b'`' {
            if let Some(end) = line[i + 1..].find('`') {
                if i > plain_start {
                    spans.push(InlineSpan {
                        text: &line[plain_start..i],
                        style: InlineStyle::Normal,
                        target: None,
                    });
                }
                spans.push(InlineSpan {
                    text: &line[i + 1..i + 1 + end],
                    style: InlineStyle::Code,
                    target: None,
                });
                i += 1 + end + 1;
                plain_start = i;
                continue;
            }
        } else if line[i..].starts_with("***") {
            if let Some(end) = line[i + 3..].find("***") {
                if i > plain_start {
                    spans.push(InlineSpan {
                        text: &line[plain_start..i],
                        style: InlineStyle::Normal,
                        target: None,
                    });
                }
                spans.push(InlineSpan {
                    text: &line[i + 3..i + 3 + end],
                    style: InlineStyle::BoldItalic,
                    target: None,
                });
                i += 3 + end + 3;
                plain_start = i;
                continue;
            }
        } else if line[i..].starts_with("**") {
            if let Some(end) = line[i + 2..].find("**") {
                if i > plain_start {
                    spans.push(InlineSpan {
                        text: &line[plain_start..i],
                        style: InlineStyle::Normal,
                        target: None,
                    });
                }
                spans.push(InlineSpan {
                    text: &line[i + 2..i + 2 + end],
                    style: InlineStyle::Bold,
                    target: None,
                });
                i += 2 + end + 2;
                plain_start = i;
                continue;
            }
        } else if line[i..].starts_with("~~") {
            if let Some(end) = line[i + 2..].find("~~") {
                if i > plain_start {
                    spans.push(InlineSpan {
                        text: &line[plain_start..i],
                        style: InlineStyle::Normal,
                        target: None,
                    });
                }
                spans.push(InlineSpan {
                    text: &line[i + 2..i + 2 + end],
                    style: InlineStyle::Strike,
                    target: None,
                });
                i += 2 + end + 2;
                plain_start = i;
                continue;
            }
        } else if bytes[i] == b'*' && !line[i..].starts_with("**") {
            if let Some(end) = line[i + 1..].find('*') {
                if !line[i + 1 + end..].starts_with("**") {
                    if i > plain_start {
                        spans.push(InlineSpan {
                            text: &line[plain_start..i],
                            style: InlineStyle::Normal,
                            target: None,
                        });
                    }
                    spans.push(InlineSpan {
                        text: &line[i + 1..i + 1 + end],
                        style: InlineStyle::Italic,
                        target: None,
                    });
                    i += 1 + end + 1;
                    plain_start = i;
                    continue;
                }
            }
        } else if line[i..].starts_with("http://") || line[i..].starts_with("https://") {
            // Détection automatique des URLs brutes
            let end = line[i..]
                .find(|c: char| c.is_whitespace() || c == ')' || c == ']' || c == '>')
                .map(|p| i + p)
                .unwrap_or(len);
            if i > plain_start {
                spans.push(InlineSpan {
                    text: &line[plain_start..i],
                    style: InlineStyle::Normal,
                    target: None,
                });
            }
            let url_slice = &line[i..end];
            spans.push(InlineSpan {
                text: url_slice,
                style: InlineStyle::Link,
                target: Some(url_slice),
            });
            i = end;
            plain_start = i;
            continue;
        } else if bytes[i] == b'[' {
            // Détection et parsing de la macro [link="url"]label[/link] ou auto-fermante [link="..." /]
            let remaining = &line[i..];
            let rem_lower = remaining.to_ascii_lowercase();
            if rem_lower.starts_with("[link=") || rem_lower.starts_with("[link ") {
                if let Some(open_tag_end) = remaining.find(']') {
                    let open_tag_content = &remaining[..open_tag_end];
                    let is_self_closing = open_tag_content.trim_end().ends_with('/');
                    let target_val = if let Some(eq_pos) = open_tag_content.find('=') {
                        let after_eq = open_tag_content[eq_pos + 1..].trim();
                        if let Some(quote) = after_eq.chars().next().filter(|&c| c == '"' || c == '\'') {
                            let rest = &after_eq[quote.len_utf8()..];
                            if let Some(end_q) = rest.find(quote) {
                                Some(&rest[..end_q])
                            } else {
                                Some(rest.trim())
                            }
                        } else {
                            let end_val = after_eq
                                .find(|c: char| c.is_whitespace() || c == ']' || c == '/')
                                .unwrap_or(after_eq.len());
                            Some(&after_eq[..end_val])
                        }
                    } else {
                        None
                    };

                    if is_self_closing {
                        let label_val = crate::html_util::extract_attribute(open_tag_content, "label")
                            .or_else(|| crate::html_util::extract_attribute(open_tag_content, "text"))
                            .or_else(|| crate::html_util::extract_attribute(open_tag_content, "title"))
                            .or(target_val)
                            .unwrap_or("Lien");

                        if i > plain_start {
                            spans.push(InlineSpan {
                                text: &line[plain_start..i],
                                style: InlineStyle::Normal,
                                target: None,
                            });
                        }
                        spans.push(InlineSpan {
                            text: label_val,
                            style: InlineStyle::Link,
                            target: target_val,
                        });
                        i += open_tag_end + 1;
                        plain_start = i;
                        continue;
                    }

                    let after_open = i + open_tag_end + 1;
                    if let Some(close_pos) = line[after_open..].to_ascii_lowercase().find("[/link]") {
                        if i > plain_start {
                            spans.push(InlineSpan {
                                text: &line[plain_start..i],
                                style: InlineStyle::Normal,
                                target: None,
                            });
                        }
                        let link_text = &line[after_open..after_open + close_pos];
                        spans.push(InlineSpan {
                            text: link_text,
                            style: InlineStyle::Link,
                            target: target_val,
                        });
                        i = after_open + close_pos + "[/link]".len();
                        plain_start = i;
                        continue;
                    }
                }
            }

            if let Some(bracket_end) = line[i + 1..].find(']') {
                let mut after_bracket = i + 1 + bracket_end + 1;
                while after_bracket < len && (bytes[after_bracket] == b' ' || bytes[after_bracket] == b'\t') {
                    after_bracket += 1;
                }
                if after_bracket < len && bytes[after_bracket] == b'(' {
                    if let Some(paren_end) = line[after_bracket + 1..].find(')') {
                        if i > plain_start {
                            spans.push(InlineSpan {
                                text: &line[plain_start..i],
                                style: InlineStyle::Normal,
                                target: None,
                            });
                        }
                        let link_text = &line[i + 1..i + 1 + bracket_end];
                        let link_target = &line[after_bracket + 1..after_bracket + 1 + paren_end];
                        spans.push(InlineSpan {
                            text: link_text,
                            style: InlineStyle::Link,
                            target: Some(link_target),
                        });
                        i = after_bracket + 1 + paren_end + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        if let Some(ch) = line[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    if plain_start < len {
        spans.push(InlineSpan {
            text: &line[plain_start..len],
            style: InlineStyle::Normal,
            target: None,
        });
    }

    spans
}

pub fn render_markdown_line_to_html(line: &str) -> String {
    let spans = parse_inline_markdown(line);
    let mut out = String::with_capacity(line.len() * 2);
    for span in spans {
        let escaped = span.text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");

        if span.style == InlineStyle::Link {
            if let Some(target) = span.target {
                let target_esc = target
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;");
                out.push_str(&format!("<a href=\"{target_esc}\">{escaped}</a>"));
            } else {
                out.push_str(&escaped);
            }
        } else {
            match span.style {
                InlineStyle::Bold => out.push_str(&format!("<b>{escaped}</b>")),
                InlineStyle::Italic => out.push_str(&format!("<i>{escaped}</i>")),
                InlineStyle::BoldItalic => out.push_str(&format!("<b><i>{escaped}</i></b>")),
                InlineStyle::Code => out.push_str(&format!("<code>{escaped}</code>")),
                InlineStyle::Strike => out.push_str(&format!("<s>{escaped}</s>")),
                _ => out.push_str(&escaped),
            }
        }
    }
    out
}

fn create_layout_job(
    line: &str,
    base_size: f32,
    max_width: f32,
    force_italic: bool,
    base_color: egui::Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width;

    let spans = parse_inline_markdown(line);
    for span in spans {
        let mut fmt = TextFormat::default();
        match span.style {
            InlineStyle::Normal => {
                fmt.font_id = egui::FontId::proportional(base_size);
                fmt.color = base_color;
                fmt.italics = force_italic;
            }
            InlineStyle::Bold => {
                fmt.font_id = egui::FontId::proportional(base_size + 0.2);
                fmt.color = egui::Color32::WHITE;
                fmt.italics = force_italic;
            }
            InlineStyle::Italic => {
                fmt.font_id = egui::FontId::proportional(base_size);
                fmt.color = egui::Color32::from_rgb(205, 225, 250);
                fmt.italics = true;
            }
            InlineStyle::BoldItalic => {
                fmt.font_id = egui::FontId::proportional(base_size + 0.2);
                fmt.color = egui::Color32::WHITE;
                fmt.italics = true;
            }
            InlineStyle::Code => {
                fmt.font_id = egui::FontId::monospace((base_size - 1.0).max(10.5));
                fmt.color = egui::Color32::from_rgb(255, 215, 130);
                fmt.background = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22);
            }
            InlineStyle::Strike => {
                fmt.font_id = egui::FontId::proportional(base_size);
                fmt.color = egui::Color32::from_rgb(140, 155, 175);
                fmt.strikethrough = egui::Stroke::new(1.0, egui::Color32::from_rgb(140, 155, 175));
            }
            InlineStyle::Link => {
                fmt.font_id = egui::FontId::proportional(base_size);
                fmt.color = base_color;
                fmt.underline = egui::Stroke::new(1.0, base_color);
            }
        }
        job.append(span.text, 0.0, fmt);
    }

    job
}

fn parse_numbered_list(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut num_end = 0;
    while num_end < bytes.len() && bytes[num_end].is_ascii_digit() {
        num_end += 1;
    }
    if num_end > 0 && num_end + 1 < bytes.len() && bytes[num_end] == b'.' && bytes[num_end + 1] == b' ' {
        let num_str = &s[..num_end + 1];
        let content = s[num_end + 2..].trim();
        return Some((num_str, content));
    }
    None
}

fn extract_action_prompt(target: &str) -> Option<String> {
    let t = target.trim();
    if t.is_empty() {
        return None;
    }
    let clean = t.trim_start_matches('<').trim_end_matches('>').trim_matches('"').trim_matches('\'').trim();
    let lower = clean.to_lowercase();
    if lower.starts_with("mailto:") {
        return None;
    }
    
    // Si c'est un libellé préfixé par un symbole vidéo
    if clean.starts_with('▶') || clean.starts_with("🎬") || lower.starts_with("voir :") || lower.starts_with("voir:") {
        let clean_video_title = clean.trim_start_matches(['▶', '🎬', ' ']).trim();
        return Some(format!("Lancer la vidéo ou chercher : {clean_video_title}"));
    }

    if clean.starts_with('🎵') || clean.starts_with("🎙") || clean.starts_with("📻") || lower.starts_with("audio:") || lower.starts_with("ecouter:") || lower.starts_with("écouter:") {
        let clean_audio_title = clean.trim_start_matches(['🎵', '🎙', '📻', ' ']).trim();
        return Some(format!("Lancer l'audio ou écouter : {clean_audio_title}"));
    }

    if clean.starts_with('📄') || lower.starts_with("doc:") || lower.starts_with("file:") || lower.starts_with("pdf:") {
        let clean_file_path = clean.trim_start_matches(['📄', ' ']).trim();
        return Some(format!("Ouvrir le fichier {clean_file_path}"));
    }

    if clean.starts_with('🖼') || lower.starts_with("image:") || lower.starts_with("img:") {
        let clean_img_path = clean.trim_start_matches(['🖼', ' ']).trim();
        return Some(format!("Ouvrir l'image {clean_img_path}"));
    }

    if lower.starts_with("file://") {
        let path = clean.trim_start_matches("file://").trim_start_matches('/');
        return Some(format!("Ouvrir le fichier {path}"));
    }

    if lower.starts_with("http://") || lower.starts_with("https://") {
        let url_clean = clean.split_whitespace().next().unwrap_or(clean);
        return Some(format!("Navigue vers {url_clean}"));
    }

    let prompt_raw = if let Some(rest) = t.strip_prefix("action:") {
        rest.trim()
    } else if let Some(rest) = t.strip_prefix("prompt:") {
        rest.trim()
    } else if let Some(rest) = t.strip_prefix("send:") {
        rest.trim()
    } else if let Some(rest) = t.strip_prefix("cmd:") {
        rest.trim()
    } else {
        t
    };

    let unquoted = prompt_raw
        .strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        .or_else(|| prompt_raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(prompt_raw)
        .trim();

    if !unquoted.is_empty() {
        Some(unquoted.to_string())
    } else {
        None
    }
}

fn handle_link_click(ctx: &egui::Context, target: &str, fallback_text: &str) -> Option<String> {
    let t = target.trim();
    if let Some(prompt) = extract_action_prompt(t) {
        return Some(prompt);
    }
    let clean = t.trim_start_matches('<').trim_end_matches('>').trim_matches('"').trim_matches('\'').trim();
    if clean.starts_with("http://") || clean.starts_with("https://") {
        let url_clean = clean.split_whitespace().next().unwrap_or(clean);
        return Some(format!("Navigue vers {url_clean}"));
    }
    if clean.starts_with("mailto:") {
        let _ = ctx.open_url(egui::OpenUrl::new_tab(clean));
        return Some(format!("Écris un email à {}", clean.trim_start_matches("mailto:")));
    }
    let fallback_clean = fallback_text.trim();
    if !fallback_clean.is_empty() {
        Some(fallback_clean.to_string())
    } else {
        None
    }
}

fn render_line_spans(
    ui: &mut egui::Ui,
    line: &str,
    base_size: f32,
    force_italic: bool,
    base_color: egui::Color32,
    dwell_state: &mut DwellState,
    span_prefix_id: &str,
    theme: &ThemeColors,
) -> Option<String> {
    let spans = parse_inline_markdown(line);
    let has_links = spans.iter().any(|s| s.style == InlineStyle::Link && s.target.is_some());

    if !has_links {
        let avail = ui.available_width().max(40.0);
        let job = create_layout_job(line, base_size, avail, force_italic, base_color);
        let resp = ui.add(egui::Label::new(job).wrap().sense(egui::Sense::click()));
        resp.context_menu(|ui| {
            if ui.button("📋 Copier le texte").clicked() {
                set_clipboard_text(line);
                ui.ctx().copy_text(line.to_string());
                play_earcon(Earcon::Success);
                ui.close();
            }
        });
        return None;
    }

    let mut action_to_run: Option<String> = None;

    let row_resp = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.5, 3.5);

        for (span_idx, span) in spans.into_iter().enumerate() {
            if span.style == InlineStyle::Link && span.target.is_some() {
                let raw_text = span.text.trim();
                let clean_text = raw_text
                    .trim_start_matches("**")
                    .trim_end_matches("**")
                    .trim_start_matches('*')
                    .trim_end_matches('*')
                    .trim();
                let target = span.target.unwrap_or(clean_text);

                let is_action = extract_action_prompt(target).is_some();
                let has_icon = clean_text.starts_with(|c: char| !c.is_alphanumeric() && c != '[' && c != '(');
                let display_label = if has_icon {
                    clean_text.to_string()
                } else {
                    let icon = if is_action { "⚡ " } else { "🔗 " };
                    format!("{icon}{clean_text}")
                };

                let (bg_color, stroke_color, text_color) = if is_action {
                    (
                        theme.tab_active_bg,
                        theme.border,
                        theme.accent,
                    )
                } else {
                    (
                        theme.tab_inactive_bg,
                        theme.border_subtle,
                        theme.accent_text,
                    )
                };

                let btn = egui::Button::new(
                    egui::RichText::new(display_label)
                        .size(base_size)
                        .color(text_color)
                        .strong(),
                )
                .fill(bg_color)
                .stroke(egui::Stroke::new(1.0, stroke_color))
                .corner_radius(egui::CornerRadius::same(5))
                .small();

                let hover_desc = if let Some(prompt) = extract_action_prompt(target) {
                    format!("⚡ Demander à l'IA : « {prompt} »\nCliquer pour exécuter immédiatement")
                } else {
                    format!("Ouvrir le lien web : {target}")
                };

                let btn_resp = ui.add(btn).on_hover_text(hover_desc);
                let span_dwell_id = ui.make_persistent_id(format!("{span_prefix_id}_span_{span_idx}"));
                if apply_dwell_to_response(ui, dwell_state, span_dwell_id, &btn_resp) {
                    action_to_run = handle_link_click(ui.ctx(), target, clean_text);
                }
            } else {
                let words: Vec<&str> = span.text.split_whitespace().collect();
                if words.is_empty() {
                    continue;
                }
                for word in words {
                    ui.add(egui::Label::new(egui::RichText::new(word).size(base_size).color(base_color)).wrap());
                }
            }
        }
    });

    row_resp.response.context_menu(|ui| {
        if ui.button("📋 Copier le texte").clicked() {
            set_clipboard_text(line);
            ui.ctx().copy_text(line.to_string());
            play_earcon(Earcon::Success);
            ui.close();
        }
    });

    action_to_run
}

/// Découpe une ligne de tableau Markdown en respectant les barres obliques échappées (\|), les crochets et les guillemets
fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let content = if trimmed.starts_with('|') {
        let without_start = &trimmed[1..];
        if without_start.ends_with('|') {
            &without_start[..without_start.len() - 1]
        } else {
            without_start
        }
    } else if trimmed.ends_with('|') {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };

    let mut cells = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = content.chars().collect();
    let mut in_bracket = false;
    let mut in_quotes = false;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            if chars[i + 1] == '|' {
                cur.push('|');
                i += 2;
                continue;
            }
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }

        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == '[' {
            in_bracket = true;
        } else if c == ']' {
            in_bracket = false;
        }

        if c == '|' && !in_bracket && !in_quotes {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
        i += 1;
    }
    cells.push(cur.trim().to_string());
    cells
}

fn estimate_visible_length(text: &str) -> usize {
    let spans = parse_inline_markdown(text);
    let mut len = 0;
    for span in &spans {
        len += span.text.chars().count();
    }
    len.max(text.chars().count().min(8))
}

fn calculate_col_lengths(headers: &[String], rows: &[Vec<String>], num_cols: usize) -> Vec<usize> {
    let mut lens = vec![8usize; num_cols];
    for (c, l) in lens.iter_mut().enumerate() {
        if let Some(h) = headers.get(c) {
            *l = (*l).max(estimate_visible_length(h).clamp(6, 120));
        }
        for row in rows {
            if let Some(cell) = row.get(c) {
                *l = (*l).max(estimate_visible_length(cell).clamp(6, 120));
            }
        }
    }
    lens
}

fn calculate_proportional_col_widths(col_lens: &[usize], avail_w: f32, spacing: f32) -> Vec<f32> {
    let n = col_lens.len();
    if n == 0 {
        return Vec::new();
    }
    let total_spacing = (n.saturating_sub(1) as f32) * spacing;
    let min_col_w = 70.0f32;
    let usable_w = (avail_w - total_spacing).max(n as f32 * min_col_w);

    let total_len: usize = col_lens.iter().sum::<usize>().max(1);
    let mut widths: Vec<f32> = col_lens
        .iter()
        .map(|&l| (l as f32 / total_len as f32) * usable_w)
        .collect();

    let mut underflow = 0.0f32;
    let mut flexible_indices = Vec::new();
    let mut flexible_total_weight = 0.0f32;

    for (i, w) in widths.iter_mut().enumerate() {
        if *w < min_col_w {
            underflow += min_col_w - *w;
            *w = min_col_w;
        } else {
            flexible_indices.push(i);
            flexible_total_weight += col_lens[i] as f32;
        }
    }

    if underflow > 0.0 && flexible_total_weight > 0.0 {
        for &idx in &flexible_indices {
            let share = (col_lens[idx] as f32 / flexible_total_weight) * underflow;
            widths[idx] = (widths[idx] - share).max(min_col_w);
        }
    }

    widths
}

fn render_table_cell(
    ui: &mut egui::Ui,
    cell: &str,
    text_color: egui::Color32,
    row: &[String],
    table_markdown: &str,
    is_header: bool,
    col_width: f32,
    dwell_state: &mut DwellState,
    cell_id: &str,
    theme: &ThemeColors,
) -> Option<String> {
    let mut clicked_action = None;
    let resp = ui.scope(|ui| {
        ui.set_min_width(col_width);
        ui.set_max_width(col_width);

        if is_header {
            let job = create_layout_job(cell, 12.0, col_width, false, text_color);
            let l_resp = ui.add(egui::Label::new(job).wrap().sense(egui::Sense::click()));
            l_resp.context_menu(|ui| {
                if ui.button("📋 Copier l'en-tête").clicked() {
                    set_clipboard_text(cell);
                    ui.ctx().copy_text(cell.to_string());
                    play_earcon(Earcon::Success);
                    ui.close();
                }
                if ui.button("📋 Copier tout le tableau").clicked() {
                    set_clipboard_text(table_markdown);
                    ui.ctx().copy_text(table_markdown.to_string());
                    play_earcon(Earcon::Success);
                    ui.close();
                }
            });
        } else {
            clicked_action = render_line_spans(ui, cell, 11.5, false, text_color, dwell_state, cell_id, theme);
        }
    });

    resp.response.context_menu(|ui| {
        if ui.button("📋 Copier la cellule").clicked() {
            set_clipboard_text(cell);
            ui.ctx().copy_text(cell.to_string());
            play_earcon(Earcon::Success);
            ui.close();
        }
        if !is_header && !row.is_empty() {
            if ui.button("📋 Copier la ligne").clicked() {
                let row_str = row.join(" | ");
                set_clipboard_text(&row_str);
                ui.ctx().copy_text(row_str);
                play_earcon(Earcon::Success);
                ui.close();
            }
        }
        if ui.button("📋 Copier tout le tableau").clicked() {
            set_clipboard_text(table_markdown);
            ui.ctx().copy_text(table_markdown.to_string());
            play_earcon(Earcon::Success);
            ui.close();
        }
    });

    clicked_action
}

pub fn render_markdown(ui: &mut egui::Ui, text: &str, card_id: &str, dwell_state: &mut DwellState, theme: &ThemeColors) -> Option<String> {
    let mut lines = text.lines().peekable();
    let mut block_idx = 0usize;
    let mut clicked_action: Option<String> = None;

    while let Some(line) = lines.next() {
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            block_idx += 1;
            let code_scroll_id = format!("md_code_scroll_{card_id}_{block_idx}");
            let lang = trimmed.trim_start_matches('`').trim();
            let mut code_lines = Vec::new();
            while let Some(&next_line) = lines.peek() {
                if next_line.trim().starts_with("```") {
                    lines.next();
                    break;
                }
                code_lines.push(next_line);
                lines.next();
            }
            ui.add_space(3.0);
            let full_code = code_lines.join("\n");
            egui::Frame::new()
                .fill(theme.control_bg)
                .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let badge = if lang.is_empty() { "code" } else { lang };
                        ui.label(
                            egui::RichText::new(badge)
                                .size(10.5)
                                .color(theme.accent)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let copy_code_btn = ui.small_button("📋 Copier").on_hover_text("Copier ce code");
                            let copy_code_id = ui.make_persistent_id(format!("dwell_copy_code_{code_scroll_id}"));
                            if apply_dwell_to_response(ui, dwell_state, copy_code_id, &copy_code_btn) {
                                ui.ctx().copy_text(full_code.clone());
                                play_earcon(Earcon::Success);
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);

                    egui::ScrollArea::horizontal()
                        .id_salt(code_scroll_id)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            handle_drag_to_scroll(ui, true, false);
                            let mut code_job = LayoutJob::default();
                            code_job.wrap.max_width = f32::INFINITY;
                            let mut fmt = TextFormat::default();
                            fmt.font_id = egui::FontId::monospace(11.5);
                            fmt.color = theme.text_primary;
                            code_job.append(&full_code, 0.0, fmt);
                            ui.label(code_job);
                        });
                });
            ui.add_space(3.0);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            continue;
        }

        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            if hashes > 0 && trimmed.chars().nth(hashes) == Some(' ') {
                let content = trimmed[hashes + 1..].trim();
                let (font_size, color, extra_space) = match hashes {
                    1 => (16.0, theme.accent, 6.0),
                    2 => (14.0, theme.accent_text, 4.0),
                    3 => (13.0, theme.accent_text, 3.0),
                    _ => (12.0, theme.text_primary, 2.0),
                };

                ui.add_space(extra_space);
                if let Some(act) = render_line_spans(ui, content, font_size, false, color, dwell_state, &format!("hd_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }

                if hashes == 1 {
                    ui.add_space(2.0);
                    ui.painter().hline(
                        ui.available_rect_before_wrap().x_range(),
                        ui.cursor().top(),
                        egui::Stroke::new(1.0, theme.border_subtle),
                    );
                    ui.add_space(3.0);
                } else {
                    ui.add_space(2.0);
                }
                continue;
            }
        }

        if trimmed.starts_with('>') {
            let mut quote_lines = vec![trimmed.strip_prefix('>').unwrap_or("").trim()];
            while let Some(&next_line) = lines.peek() {
                let next_trimmed = next_line.trim();
                if next_trimmed.starts_with('>') {
                    quote_lines.push(next_trimmed.strip_prefix('>').unwrap_or("").trim());
                    lines.next();
                } else {
                    break;
                }
            }
            ui.add_space(2.0);
            let quote_text = quote_lines.join(" ");
            egui::Frame::new()
                .fill(theme.tab_active_bg)
                .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("▍").size(13.0).color(theme.accent));
                        if let Some(act) = render_line_spans(ui, &quote_text, 12.0, true, theme.text_secondary, dwell_state, &format!("quote_{card_id}_{block_idx}"), theme) {
                            clicked_action = Some(act);
                        }
                    });
                });
            ui.add_space(2.0);
            continue;
        }

        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.matches('|').count() >= 2 {
            let mut table_lines = vec![trimmed.to_string()];
            while let Some(&next_line) = lines.peek() {
                let next_trimmed = next_line.trim();
                if next_trimmed.starts_with('|') && next_trimmed.ends_with('|') {
                    table_lines.push(next_trimmed.to_string());
                    lines.next();
                } else {
                    break;
                }
            }
            block_idx += 1;
            let table_id = format!("md_tbl_{card_id}_{block_idx}");
            let table_scroll_id = format!("md_tbl_scroll_{card_id}_{block_idx}");

            let mut headers = Vec::new();
            let mut rows = Vec::new();
            for (idx, t_line) in table_lines.iter().enumerate() {
                let cells = split_table_row(t_line);
                if idx == 0 {
                    headers = cells;
                } else if cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')) {
                    continue;
                } else {
                    rows.push(cells);
                }
            }

            if !headers.is_empty() || !rows.is_empty() {
                let raw_table_md = table_lines.join("\n");
                ui.add_space(3.0);
                egui::Frame::new()
                    .fill(theme.control_bg)
                    .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("📊 Tableau").size(10.5).color(theme.accent).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let copy_tbl_btn = ui.add(
                                    egui::Button::new(
                                        egui::RichText::new("📋 Copier le tableau")
                                            .size(10.0)
                                            .color(theme.accent_text),
                                    )
                                    .small()
                                    .corner_radius(egui::CornerRadius::same(4)),
                                );
                                let copy_tbl_id = ui.make_persistent_id(format!("dwell_copy_tbl_{table_id}"));
                                if apply_dwell_to_response(ui, dwell_state, copy_tbl_id, &copy_tbl_btn) {
                                    set_clipboard_text(&raw_table_md);
                                    ui.ctx().copy_text(raw_table_md.clone());
                                    play_earcon(Earcon::Success);
                                }
                            });
                        });
                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);

                        let num_cols = headers.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(1));
                        let col_lens = calculate_col_lengths(&headers, &rows, num_cols);
                        let avail_w = ui.available_width();
                        let col_widths = calculate_proportional_col_widths(&col_lens, avail_w, 12.0);

                        egui::ScrollArea::horizontal()
                            .id_salt(table_scroll_id)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                handle_drag_to_scroll(ui, true, false);
                                egui::Grid::new(&table_id)
                                    .striped(true)
                                    .spacing([12.0, 5.0])
                                    .min_col_width(0.0)
                                    .show(ui, |ui| {
                                        for (c_idx, h) in headers.iter().enumerate() {
                                            let w = col_widths.get(c_idx).copied().unwrap_or(70.0);
                                            render_table_cell(ui, h, theme.accent, &headers, &raw_table_md, true, w, dwell_state, &format!("md_th_{table_id}_{c_idx}"), theme);
                                        }
                                        ui.end_row();

                                        for (r_idx, row) in rows.iter().enumerate() {
                                            for (c_idx, cell) in row.iter().enumerate() {
                                                let text_color = if c_idx == 0 {
                                                    theme.text_primary
                                                } else {
                                                    theme.text_secondary
                                                };
                                                let w = col_widths.get(c_idx).copied().unwrap_or(70.0);
                                                if let Some(act) = render_table_cell(ui, cell, text_color, row, &raw_table_md, false, w, dwell_state, &format!("md_td_{table_id}_{r_idx}_{c_idx}"), theme) {
                                                    clicked_action = Some(act);
                                                }
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
                ui.add_space(3.0);
            }
            continue;
        }

        if trimmed.is_empty() {
            ui.add_space(4.0);
            continue;
        }

        block_idx += 1;
        let indent_spaces = line.chars().take_while(|c| c.is_whitespace()).count();
        let indent_level = (indent_spaces / 2).min(4);

        // Auto-génération de liens pour les vidéos et éléments multimédias commençant par ▶ ou 🎬
        if (trimmed.starts_with("▶ ") || trimmed.starts_with("🎬 ")) && !trimmed.contains("](") && !trimmed.contains("[/link]") {
            let video_title = trimmed.trim_start_matches(['▶', '🎬', ' ']).trim();
            let prompt_target = format!("action:Lancer la vidéo : {video_title}");
            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                let synthetic_link = format!("[▶ {video_title}]({prompt_target})");
                if let Some(act) = render_line_spans(ui, &synthetic_link, 12.5, false, theme.accent, dwell_state, &format!("media_vid_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(2.0);
            continue;
        }

        // Auto-génération de liens pour les fichiers audio, documents et images avec emojis
        if (trimmed.starts_with("🎵 ") || trimmed.starts_with("🎙️ ") || trimmed.starts_with("📻 ")) && !trimmed.contains("](") && !trimmed.contains("[/link]") {
            let audio_title = trimmed.trim_start_matches(['🎵', '🎙', '📻', ' ']).trim();
            let prompt_target = format!("action:Lancer l'audio : {audio_title}");
            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                let synthetic_link = format!("[🎵 {audio_title}]({prompt_target})");
                if let Some(act) = render_line_spans(ui, &synthetic_link, 12.5, false, theme.accent, dwell_state, &format!("media_aud_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(2.0);
            continue;
        }

        if trimmed.starts_with("📄 ") && !trimmed.contains("](") && !trimmed.contains("[/link]") {
            let doc_title = trimmed.trim_start_matches(['📄', ' ']).trim();
            let prompt_target = format!("action:Ouvrir le fichier : {doc_title}");
            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                let synthetic_link = format!("[📄 {doc_title}]({prompt_target})");
                if let Some(act) = render_line_spans(ui, &synthetic_link, 12.5, false, theme.accent, dwell_state, &format!("media_doc_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(2.0);
            continue;
        }

        if trimmed.starts_with("🖼️ ") && !trimmed.contains("](") && !trimmed.contains("[/link]") {
            let img_title = trimmed.trim_start_matches(['🖼', ' ']).trim();
            let prompt_target = format!("action:Ouvrir l'image : {img_title}");
            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                let synthetic_link = format!("[🖼️ {img_title}]({prompt_target})");
                if let Some(act) = render_line_spans(ui, &synthetic_link, 12.5, false, theme.accent, dwell_state, &format!("media_img_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(2.0);
            continue;
        }

        let bullet_item = trimmed.strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| trimmed.strip_prefix("• "));

        if let Some(raw_item_content) = bullet_item {
            let item_content = raw_item_content.trim();
            let (bullet, bullet_color) = match indent_level {
                0 => ("•", theme.accent),
                1 => ("◦", theme.accent_text),
                _ => ("▪", theme.text_secondary),
            };

            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                ui.label(egui::RichText::new(bullet).size(12.0).color(bullet_color).strong());
                if let Some(act) = render_line_spans(ui, item_content, 12.5, false, theme.text_primary, dwell_state, &format!("li_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(1.5);
            continue;
        }

        if let Some((num_str, item_content)) = parse_numbered_list(trimmed) {
            ui.horizontal(|ui| {
                if indent_level > 0 {
                    ui.add_space(indent_level as f32 * 12.0);
                }
                ui.label(egui::RichText::new(num_str).size(12.0).color(theme.text_user).strong());
                if let Some(act) = render_line_spans(ui, item_content, 12.5, false, theme.text_primary, dwell_state, &format!("num_{card_id}_{block_idx}"), theme) {
                    clicked_action = Some(act);
                }
            });
            ui.add_space(1.5);
            continue;
        }

        if let Some(act) = render_line_spans(ui, trimmed, 12.5, false, theme.text_primary, dwell_state, &format!("p_{card_id}_{block_idx}"), theme) {
            clicked_action = Some(act);
        }
        ui.add_space(2.0);
    }

    clicked_action
}