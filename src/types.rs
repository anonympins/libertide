use serde::{Deserialize, Serialize};
pub use crate::floating_window::FloatingCard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchAccessStep {
    Windows,
    Zones,
    Elements,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DisabilityPreset {
    Visual,
    MotorSwitch,
    Tremor,
    Cognitive,
    Mute,
    Deaf,
}

impl DisabilityPreset {
    pub const ALL: &'static [Self] = &[
        Self::Visual,
        Self::MotorSwitch,
        Self::Tremor,
        Self::Cognitive,
        Self::Mute,
        Self::Deaf,
    ];

    pub fn display_name(&self) -> String {
        match self {
            Self::Visual => t!("a11y.preset_visual").to_string(),
            Self::MotorSwitch => t!("a11y.preset_motor_switch").to_string(),
            Self::Tremor => t!("a11y.preset_tremor").to_string(),
            Self::Cognitive => t!("a11y.preset_cognitive").to_string(),
            Self::Mute => {
                let trans = t!("a11y.preset_mute").to_string();
                if trans == "a11y.preset_mute" || trans.is_empty() {
                    let loc = rust_i18n::locale();
                    if loc.starts_with("en") {
                        "Speech / Non-verbal (AAC)".to_string()
                    } else if loc.starts_with("es") {
                        "Habla / No verbal (CAA)".to_string()
                    } else {
                        "Troubles de la parole / Non-verbal (CAA)".to_string()
                    }
                } else {
                    trans
                }
            }
            Self::Deaf => {
                let trans = t!("a11y.preset_deaf").to_string();
                if trans == "a11y.preset_deaf" || trans.is_empty() {
                    let loc = rust_i18n::locale();
                    if loc.starts_with("en") {
                        "Deaf / Hard of hearing".to_string()
                    } else if loc.starts_with("es") {
                        "Sordo / Dificultad auditiva".to_string()
                    } else if loc.starts_with("de") {
                        "Gehörlos / Schwerhörig".to_string()
                    } else {
                        "Sourd / Malentendant".to_string()
                    }
                } else {
                    trans
                }
            }
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Self::Visual => "visual",
            Self::MotorSwitch => "switch",
            Self::Tremor => "tremor",
            Self::Cognitive => "cognitive",
            Self::Mute => "mute",
            Self::Deaf => "deaf",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "visual" | "visuel" => Some(Self::Visual),
            "motorswitch" | "switch" | "moteur" => Some(Self::MotorSwitch),
            "tremor" | "tremblement" | "parkinson" => Some(Self::Tremor),
            "cognitive" | "cognitif" => Some(Self::Cognitive),
            "mute" | "muet" | "parole" | "speech" | "nonverbal" | "non-verbal" | "caa" => Some(Self::Mute),
            "deaf" | "sourd" | "malentendant" | "hearing" | "audition" => Some(Self::Deaf),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NumberedElementTarget {
    pub index: usize,
    pub click_x: i32,
    pub click_y: i32,
    pub rect: [i32; 4],
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub shortcut: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub window_id: Option<isize>,
    #[serde(default)]
    pub prediction_score: f32,
}

impl NumberedElementTarget {
    pub fn is_text_reading(&self) -> bool {
        self.role == "lecture textuelle"
    }

    pub fn is_editable(&self) -> bool {
        self.role == "champ de saisie" || self.role == "zone de texte"
    }

    pub fn is_label(&self) -> bool {
        self.role == "étiquette" || self.role == "label" || self.role == "texte"
    }

    pub fn is_ocr(&self) -> bool {
        self.role == "visuel (ocr)" || self.role == "ocr" || self.role.contains("vlm") || self.role.contains("qwen")
    }

    /// Vérifie si deux cibles partagent la même signature logique (nom et rôle)
    pub fn has_same_signature(&self, other: &Self) -> bool {
        self.role == other.role && self.name.eq_ignore_ascii_case(&other.name)
    }

    /// Proximité physique entre deux cibles (tolérance en pixels)
    pub fn is_near(&self, other: &Self, tolerance: i32) -> bool {
        (self.click_x - other.click_x).abs() <= tolerance && (self.click_y - other.click_y).abs() <= tolerance
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavigationZone {
    pub title: String,
    pub description: String,
    pub click_x: i32,
    pub click_y: i32,
    pub rect: [i32; 4],
    pub targets: Vec<NumberedElementTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchKeyEvent {
    Select,
    Next,
    Prev,
    Back,
    Escape,
    GazeClick,
    ToggleSwitch,
    ToggleDictation,
    ToggleVoice,
    Clear,
    Scroll,
    ScrollUp,
    ScrollDown,
    StopSpeech,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LlmProvider {
    DeepSeek,
    OpenAI,
    Anthropic,
    Mistral,
    Glm,
    Groq,
    Local,
    QwenVL,
}

impl LlmProvider {
    pub const ALL: &'static [Self] = &[
        Self::DeepSeek,
        Self::OpenAI,
        Self::Anthropic,
        Self::Mistral,
        Self::Glm,
        Self::Groq,
        Self::Local,
        Self::QwenVL,
    ];

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DeepSeek",
            Self::OpenAI => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Mistral => "Mistral AI",
            Self::Glm => "Zhipu GLM",
            Self::Groq => "Groq",
            Self::Local => "Local (GGUF / Llama)",
            Self::QwenVL => "Qwen2-VL (Vision & Grounding)",
        }
    }

    pub fn env_prefix(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DEEPSEEK",
            Self::OpenAI => "OPENAI",
            Self::Anthropic => "ANTHROPIC",
            Self::Mistral => "MISTRAL",
            Self::Glm => "GLM",
            Self::Groq => "GROQ",
            Self::Local => "LOCAL",
            Self::QwenVL => "QWENVL",
        }
    }

    pub fn env_key_name(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DEEPSEEK_API_KEY",
            Self::OpenAI => "OPENAI_API_KEY",
            Self::Anthropic => "ANTHROPIC_API_KEY",
            Self::Mistral => "MISTRAL_API_KEY",
            Self::Glm => "GLM_API_KEY",
            Self::Groq => "GROQ_API_KEY",
            Self::Local => "LOCAL_LLAMA_MODEL",
            Self::QwenVL => "QWENVL_API_KEY",
        }
    }

    pub fn env_model_name(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DEEPSEEK_MODEL",
            Self::OpenAI => "OPENAI_MODEL",
            Self::Anthropic => "ANTHROPIC_MODEL",
            Self::Mistral => "MISTRAL_MODEL",
            Self::Glm => "GLM_MODEL",
            Self::Groq => "GROQ_MODEL",
            Self::Local => "LOCAL_MODEL",
            Self::QwenVL => "QWENVL_MODEL",
        }
    }

    pub fn env_endpoint_name(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DEEPSEEK_ENDPOINT",
            Self::OpenAI => "OPENAI_ENDPOINT",
            Self::Anthropic => "ANTHROPIC_ENDPOINT",
            Self::Mistral => "MISTRAL_ENDPOINT",
            Self::Glm => "GLM_ENDPOINT",
            Self::Groq => "GROQ_ENDPOINT",
            Self::Local => "LOCAL_ENDPOINT",
            Self::QwenVL => "QWENVL_ENDPOINT",
        }
    }

    pub fn env_enabled_name(&self) -> &'static str {
        match self {
            Self::DeepSeek => "DEEPSEEK_ENABLED",
            Self::OpenAI => "OPENAI_ENABLED",
            Self::Anthropic => "ANTHROPIC_ENABLED",
            Self::Mistral => "MISTRAL_ENABLED",
            Self::Glm => "GLM_ENABLED",
            Self::Groq => "GROQ_ENABLED",
            Self::Local => "LOCAL_ENABLED",
            Self::QwenVL => "QWENVL_ENABLED",
        }
    }

    pub fn is_enabled(&self) -> bool {
        let var_name = self.env_enabled_name();
        if let Ok(val) = std::env::var(var_name).or_else(|_| crate::fs_util::read_env_var_from_file(".env", var_name).ok_or(())) {
            let s = val.trim().to_lowercase();
            if s == "false" || s == "0" || s == "no" || s == "off" || s == "disabled" {
                return false;
            }
        }
        true
    }

    pub fn set_enabled(&self, enabled: bool) -> std::io::Result<()> {
        let var_name = self.env_enabled_name();
        let val_str = if enabled { "true" } else { "false" };
        std::env::set_var(var_name, val_str);
        crate::fs_util::write_env_var_to_file(".env", var_name, val_str)
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek-chat",
            Self::OpenAI => "gpt-4o",
            Self::Anthropic => "claude-3-5-sonnet-20241022",
            Self::Mistral => "mistral-small-latest",
            Self::Glm => "glm-4-flash",
            Self::Groq => "llama-3.3-70b-versatile",
            Self::Local => "qwen2.5-1.5b-instruct-q4_k_m.gguf",
            Self::QwenVL => "Qwen/Qwen2.5-VL-3B-Instruct",
        }
    }

    pub fn default_endpoint(&self) -> &'static str {
        match self {
            Self::DeepSeek => "https://api.deepseek.com/chat/completions",
            Self::OpenAI => "https://api.openai.com/v1/chat/completions",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
            Self::Mistral => "https://api.mistral.ai/v1/chat/completions",
            Self::Glm => "https://open.bigmodel.cn/api/paas/v4/chat/completions",
            Self::Groq => "https://api.groq.com/openai/v1/chat/completions",
            Self::Local => "local",
            Self::QwenVL => "http://127.0.0.1:8000/v1/chat/completions",
        }
    }

    pub fn is_local_or_custom_endpoint(&self, endpoint: &str) -> bool {
        if *self == Self::Local {
            return true;
        }
        let ep = endpoint.trim().to_lowercase();
        ep.contains("localhost")
            || ep.contains("127.0.0.1")
            || ep.contains("0.0.0.0")
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let clean = s.trim().to_lowercase();
        if clean.contains("deepseek") { Some(Self::DeepSeek) }
        else if clean.contains("openai") || clean.contains("gpt") { Some(Self::OpenAI) }
        else if clean.contains("anthropic") || clean.contains("claude") { Some(Self::Anthropic) }
        else if clean.contains("mistral") { Some(Self::Mistral) }
        else if clean.contains("glm") || clean.contains("zhipu") { Some(Self::Glm) }
        else if clean.contains("groq") { Some(Self::Groq) }
        else if clean.contains("qwenvl") || clean.contains("qwen-vl") || clean.contains("qwen2-vl") || clean.contains("qwen2.5-vl") { Some(Self::QwenVL) }
        else if clean.contains("local") || clean.contains("qwen") || clean.contains("llama") { Some(Self::Local) }
        else { None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub provider: LlmProvider,
    pub api_key: String,
    pub model: String,
    pub endpoint: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn estimate_token_count(text: &str) -> usize {
    text.len().div_ceil(3)
}

impl LlmConfig {
    pub fn max_context_tokens(&self) -> usize {
        match self.provider {
            LlmProvider::Local => std::env::var("LLAMA_CTX_SIZE")
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(16384),
            LlmProvider::Groq => 8192,
            LlmProvider::Mistral => 32768,
            LlmProvider::QwenVL => 32768,
            LlmProvider::Glm => 32768,
            LlmProvider::DeepSeek => 65536,
            LlmProvider::OpenAI | LlmProvider::Anthropic => 128000,
        }
    }
}

fn default_true() -> bool {
    true
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProvider::DeepSeek,
            api_key: String::new(),
            model: LlmProvider::DeepSeek.default_model().to_string(),
            endpoint: LlmProvider::DeepSeek.default_endpoint().to_string(),
            enabled: true,
        }
    }
}

#[derive(Serialize, Debug)]
pub struct AnthropicMessagesRequest {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
    pub temperature: f32,
    #[serde(default)]
    pub stream: bool,
}

#[derive(Deserialize, Debug)]
pub struct AnthropicContentBlock {
    #[serde(rename = "type")]
    pub block_type: String,
    pub text: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct AnthropicMessagesResponse {
    pub content: Vec<AnthropicContentBlock>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Idle,
    Thinking,
    Speaking,
    Listening,
    EmergencyStopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceProfile {
    Denise,
    Henri,
    Hortense,
    Paul,
    Sylvie,
    Jean,
    Chinese,
    Russian,
    Japanese,
    Clone,
}

pub type VoiceGender = VoiceProfile;

impl VoiceProfile {
    pub const FEMALE: Self = Self::Denise;
    pub const MALE: Self = Self::Henri;

    pub const ALL: &'static [Self] = &[
        Self::Denise,
        Self::Henri,
        Self::Hortense,
        Self::Paul,
        Self::Sylvie,
        Self::Jean,
        Self::Chinese,
        Self::Russian,
        Self::Japanese,
        Self::Clone,
    ];

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Denise => "Denise (Féminine naturelle)",
            Self::Henri => "Henri (Masculin naturel)",
            Self::Hortense => "Hortense (Féminine studio)",
            Self::Paul => "Paul (Masculin posé)",
            Self::Sylvie => "Sylvie (Féminine canadienne)",
            Self::Jean => "Jean (Masculin dynamique)",
            Self::Chinese => "中文 / Chinese (Huihui / Xiaoxiao)",
            Self::Russian => "Русский / Russian (Irina / Pavel)",
            Self::Japanese => "日本語 / Japanese (Haruka / Ayumi)",
            Self::Clone => "Voix clonée (XTTS / Local HTTP)",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::Denise => Self::Henri,
            Self::Henri => Self::Hortense,
            Self::Hortense => Self::Paul,
            Self::Paul => Self::Sylvie,
            Self::Sylvie => Self::Jean,
            Self::Jean => Self::Denise,
            Self::Chinese => Self::Russian,
            Self::Russian => Self::Japanese,
            Self::Japanese => Self::Denise,
            Self::Clone => Self::Denise,
        }
    }

    pub fn to_key_str(&self) -> &'static str {
        match self {
            Self::Denise => "denise",
            Self::Henri => "henri",
            Self::Hortense => "hortense",
            Self::Paul => "paul",
            Self::Sylvie => "sylvie",
            Self::Jean => "jean",
            Self::Chinese => "zh",
            Self::Russian => "ru",
            Self::Japanese => "ja",
            Self::Clone => "clone",
        }
    }

    pub fn from_id_or_name(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "denise" => Some(Self::Denise),
            "henri" => Some(Self::Henri),
            "hortense" => Some(Self::Hortense),
            "paul" => Some(Self::Paul),
            "sylvie" => Some(Self::Sylvie),
            "jean" => Some(Self::Jean),
            "zh" | "chinese" | "chinois" => Some(Self::Chinese),
            "ru" | "russian" | "russe" => Some(Self::Russian),
            "ja" | "japanese" | "japonais" => Some(Self::Japanese),
            "clone" | "cloned" | "xtts" | "f5" | "custom" => Some(Self::Clone),
            _ => None,
        }
    }

    pub fn edge_voice_id(&self) -> &'static str {
        match self {
            Self::Denise => "fr-FR-DeniseNeural",
            Self::Henri => "fr-FR-HenriNeural",
            Self::Hortense => "fr-FR-EloiseNeural",
            Self::Paul => "fr-FR-AlainNeural",
            Self::Sylvie => "fr-CA-SylvieNeural",
            Self::Jean => "fr-FR-JeanNeural",
            Self::Chinese => "zh-CN-XiaoxiaoNeural",
            Self::Russian => "ru-RU-SvetlanaNeural",
            Self::Japanese => "ja-JP-NanamiNeural",
            Self::Clone => "fr-FR-DeniseNeural",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Assistance,
    Chat,
}

#[derive(Debug, Clone)]
pub struct TwitchMessage {
    pub author: String,
    pub text: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwitchChannelItem {
    pub login: String,
    pub display_name: String,
    pub profile_image_url: Option<String>,
    #[serde(default)]
    pub is_live: bool,
    #[serde(default)]
    pub viewers_count: Option<u32>,
    #[serde(default)]
    pub stream_title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TwitchFilter {
    #[default]
    All,
    LiveOnly,
}

impl TwitchFilter {
    #[inline]
    pub fn matches(&self, item: &TwitchChannelItem) -> bool {
        match self {
            Self::All => true,
            Self::LiveOnly => item.is_live,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Agent,
}

#[derive(Debug, Clone)]
pub struct ChatEntry {
    pub role: ChatRole,
    pub text: String,
    pub timestamp: String,
    pub quick_suggestions: Vec<QuickSuggestionItem>,
    pub screen_size_kb: Option<f32>,
    pub attached_file: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedWindowAnalysis {
    pub summary: String,
    pub zones: Vec<NavigationZone>,
}

#[derive(Debug, Clone)]
pub struct ActiveDownloadState {
    pub label: String,
    pub percent: f32,
    pub downloaded_mb: f32,
    pub total_mb: f32,
    pub speed_mb_s: f32,
}

#[derive(Debug, Clone)]
pub enum AgentEvent {
    StatusChanged(AgentStatus),
    NarrationStart,
    NarrationChunk(String),
    ReplaceNarration {
        text: String,
        quick_suggestions: Vec<QuickSuggestionItem>,
    },
    SilentNarration(String),
    TranscriptionPartial(String),
    VoicePromptReady(String),
    TtsSentence(String),
    WhisperReady,
    TtsFinished,
    BargeInTriggered,
    ScreenPayloadSize(f32),
    TwitchChatReceived(TwitchMessage),
    TwitchSearchResults(Vec<TwitchChannelItem>),
    RequestIgnored,
    RequestApiKey,
    ShowFloatingCard(FloatingCard),
    CloseFloatingCard(String),
    ToggleNumberedTargets(Option<bool>),
    ClickNumberedTarget(usize),
    DownloadProgress {
        label: String,
        percent: f32,
        downloaded_mb: f32,
        total_mb: f32,
        speed_mb_s: f32,
    },
    NextNumberedChunk,
    PreviousNumberedChunk,
    LiveSubtitleUpdate {
        text: String,
        spectrum: [f32; 16],
        is_final: bool,
    },
    OpenTwitchChannel {
        channel: String,
        open_stream: bool
    },
    SwitchTab(ActiveTab),
    LiveSubtitlesClosed,
    NavigationZonesReady {
        window_id: isize,
        window_title: String,
        summary: String,
        zones: Vec<NavigationZone>,
    },
    ReminderTriggered {
        label: String,
        prompt: String,
    },
    AttachImageToLastAgentMessage(std::path::PathBuf),
}

#[derive(Debug, Clone)]
pub enum AudioCommand {
    Start,
    Stop,
}

#[derive(Debug, Clone)]
pub enum TtsCommand {
    Speak(String),
    Enqueue(String),
    Stop,
    SetGender(VoiceGender),
}

#[derive(Debug, Clone)]
pub enum AgentCommand {
    Prompt(String),
    ClearHistory,
    SearchTwitch(String),
    UndoLastAction,
    AnalyzeNavigationZones {
        window_id: isize,
        window_title: String,
        targets: Vec<NumberedElementTarget>,
        context_meta: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ScheduledTaskItem {
    #[serde(default, alias = "delay", alias = "seconds", alias = "wait_seconds", alias = "delay_sec")]
    pub delay_seconds: u64,
    #[serde(default, alias = "instruction", alias = "command", alias = "text")]
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchHttpRequestEntry {
    pub url: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub headers: Option<std::collections::HashMap<String, String>>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AgentAction {
    OpenApp {
        name: String,
    },
    #[serde(alias = "search_windows", alias = "windows_search", alias = "system_search")]
    OpenSearch,
    #[serde(alias = "search_browser", alias = "browser_search", alias = "search_web")]
    OpenSearchBrowser,
    #[serde(alias = "browser_back", alias = "history_back", alias = "back", alias = "retour", alias = "retour_arriere")]
    NavigateBack,
    #[serde(alias = "browser_forward", alias = "history_forward", alias = "forward", alias = "avance")]
    NavigateForward,
    #[serde(alias = "undo_action", alias = "revert_action")]
    Undo,
    #[serde(alias = "redo_action")]
    Redo,
    #[serde(alias = "undo_since", alias = "rollback_time", alias = "annuler_depuis")]
    UndoTimeWindow {
        #[serde(default)]
        minutes: Option<u32>,
        #[serde(default)]
        count: Option<usize>,
    },
    #[serde(alias = "restore_text", alias = "restaurer_brouillon", alias = "remettre_texte")]
    RestoreDraft {
        #[serde(default)]
        target: Option<String>,
    },
    CloseApp {
        name: String,
    },
    ClickElement {
        #[serde(default)]
        window: Option<String>,
        #[serde(alias = "name", alias = "element_name", alias = "link_name", alias = "target")]
        target_name: String,
    },
    ClickButton {
        window: Option<String>,
        button_name: String,
    },
    Scroll {
        #[serde(default)]
        direction: String,
        #[serde(default)]
        amount: Option<i32>,
        #[serde(default)]
        window: Option<String>,
    },
    OpenBrowser {
        url: Option<String>,
    },
    #[serde(alias = "address_bar", alias = "select_address_bar", alias = "barre_adresse")]
    FocusAddressBar {
        #[serde(default)]
        window: Option<String>,
    },
    NavigateToUrl {
        url: String,
        #[serde(default)]
        target: Option<String>,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        new_window: Option<bool>,
    },
    WriteText {
        text: String,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
        #[serde(default)]
        window: Option<String>,
        #[serde(default)]
        press_enter: Option<bool>,
    },
    ReplaceFieldText {
        text: String,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
        #[serde(default)]
        window: Option<String>,
    },
    ClearText {
        window: Option<String>,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
    },
    FocusElement {
        window: Option<String>,
        target_name: String,
    },
    RunCommand {
        command: String,
    },
    ArrangeWindow {
        title: String,
        position: String,
    },
    FocusWindow {
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        pid: Option<u32>,
    },
    KillProcess {
        #[serde(default)]
        pid: Option<u32>,
        #[serde(default)]
        name: Option<String>,
    },
    TileWindows {
        layout: Option<String>,
        windows: Vec<String>,
    },
    MoveWindow {
        title: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    AccessibilityShortcut {
        shortcut: String,
    },
    SummarizeScreen {
        #[serde(default)]
        window: Option<String>,
    },
    ReadEditorContent {
        #[serde(default)]
        window: Option<String>,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
    },
    ActivateImmersion {
        #[serde(default)]
        apps: Vec<String>,
        #[serde(default)]
        urls: Vec<String>,
        #[serde(default)]
        layout: Option<String>,
    },
    #[serde(alias = "dicter", alias = "dictation", alias = "voice_typing")]
    Dictate {
        text: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
        #[serde(default)]
        press_enter: Option<bool>,
    },
    ActivateDictation {
        #[serde(default)]
        window: Option<String>,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
    },
    ToggleDictation {
        #[serde(default)]
        window: Option<String>,
    },
    #[serde(alias = "move_cursor", alias = "cursor_action", alias = "curseur", alias = "deplacer_curseur")]
    CursorMove {
        #[serde(alias = "direction", alias = "type", alias = "movement")]
        command: String,
    },
    DeactivateImmersion,
    DeactivateDictation,
    SelectTextBetween {
        from: String,
        to: String,
        #[serde(default)]
        window: Option<String>,
        #[serde(default, alias = "target_name")]
        target: Option<String>,
    },
    #[serde(alias = "activate_autostart", alias = "enable_startup", alias = "register_autostart")]
    EnableAutostart,
    #[serde(alias = "deactivate_autostart", alias = "disable_startup", alias = "unregister_autostart")]
    DisableAutostart,
    #[serde(alias = "query_autostart", alias = "get_autostart_status")]
    CheckAutostart,
    #[serde(alias = "set_startup")]
    SetAutostart {
        #[serde(default)]
        enabled: bool,
    },
    #[serde(alias = "proactive_companion", alias = "compagnon_proactif", alias = "pensees_regulieres")]
    SetProactiveCompanion {
        #[serde(default)]
        enabled: bool,
        #[serde(default)]
        interval_minutes: Option<u64>,
    },
    SetReasoningPasses {
        passes: usize,
        #[serde(default)]
        reason: Option<String>,
    },
    #[serde(alias = "schedule", alias = "delay_prompt", alias = "schedule_task")]
    SchedulePrompt {
        #[serde(default, alias = "delay", alias = "seconds", alias = "wait_seconds", alias = "delay_sec")]
        delay_seconds: u64,
        #[serde(default, alias = "instruction", alias = "command", alias = "text")]
        prompt: String,
        #[serde(default, alias = "name", alias = "title")]
        label: Option<String>,
    },
    #[serde(alias = "schedule_tasks", alias = "delayed_prompts")]
    SchedulePrompts {
        #[serde(default, alias = "prompts", alias = "scheduled_tasks", alias = "items")]
        tasks: Vec<ScheduledTaskItem>,
    },
    #[serde(alias = "schedule_cron", alias = "cron", alias = "cronjob")]
    ScheduleCron {
        #[serde(default, alias = "expression", alias = "spec", alias = "schedule")]
        cron: String,
        #[serde(default, alias = "instruction", alias = "command", alias = "text")]
        prompt: String,
        #[serde(default, alias = "name", alias = "title")]
        label: Option<String>,
    },
    #[serde(alias = "cancel_task", alias = "cancel_reminder", alias = "supprimer_rappel")]
    CancelScheduledTask {
        id: u64,
    },
    #[serde(alias = "cancel_scheduled_prompts", alias = "clear_scheduled_tasks", alias = "cancel_timers", alias = "annuler_differe")]
    CancelScheduledTasks,
    #[serde(alias = "mute_sound", alias = "sound_mute", alias = "couper_son")]
    MuteAudio,
    #[serde(alias = "volume", alias = "adjust_volume", alias = "sound")]
    SetVolume {
        #[serde(default, alias = "level", alias = "value", alias = "type", alias = "mode")]
        command: String,
    },
    #[serde(alias = "cursor_size", alias = "taille_curseur", alias = "pointer_size", alias = "adjust_cursor_size")]
    SetCursorSize {
        #[serde(default, alias = "size", alias = "level", alias = "value", alias = "direction")]
        command: String,
    },
    #[serde(alias = "open_document", alias = "launch_file", alias = "open_media")]
    OpenFile {
        path: String,
    },
    #[serde(alias = "live_subtitles", alias = "subtitles", alias = "transcription_live")]
    LiveSubtitles {
        #[serde(default)]
        target_window: Option<String>,
        #[serde(default)]
        enabled: bool,
    },
    #[serde(alias = "show_floating_window", alias = "floating_card", alias = "display_card")]
    ShowFloatingCard {
        id: Option<String>,
        title: String,
        #[serde(default)]
        card_type: String,
        #[serde(default)]
        data: serde_json::Value,
    },
    CloseFloatingCard {
        id: String,
    },
    #[serde(alias = "toggle_numbers", alias = "show_numbers", alias = "show_numbered_badges", alias = "numbers", alias = "display_numbered_badges")]
    ToggleNumberedTargets {
        #[serde(default)]
        enabled: Option<bool>,
    },
    #[serde(alias = "click_badge", alias = "select_number", alias = "click_number")]
    ClickNumberedTarget {
        index: usize,
    },
    #[serde(alias = "next_badges", alias = "prochains_badges", alias = "badges_suivants")]
    NextNumberedChunk,
    #[serde(alias = "prev_badges", alias = "badges_precedents")]
    PreviousNumberedChunk,
    #[serde(alias = "open_twitch", alias = "twitch_chat", alias = "twitch")]
    OpenTwitchChat {
        channel: String,
        #[serde(default)]
        open_stream: Option<bool>,
    },
    #[serde(alias = "change_tab", alias = "select_tab")]
    SwitchTab {
        tab: String,
    },
    #[serde(alias = "home_assistant", alias = "domotique", alias = "ha_control", alias = "smart_home")]
    HomeControl {
        domain: String,
        service: String,
        #[serde(default)]
        entity_id: Option<String>,
        #[serde(default)]
        protocol: Option<String>,
        #[serde(default)]
        address: Option<String>,
        #[serde(default)]
        data: Option<serde_json::Value>,
    },
    #[serde(alias = "scene", alias = "medical_scene", alias = "scenario_domotique", alias = "home_scene")]
    HomeScene {
        scene: String,
    },
    #[serde(alias = "clear_clipboard", alias = "empty_clipboard", alias = "purge_clipboard", alias = "vider_presse_papier")]
    ClearClipboard,
    #[serde(alias = "lock_session", alias = "lock_screen", alias = "lock_workstation", alias = "verrouiller_session", alias = "verrouiller_ecran")]
    LockSession,
    #[serde(alias = "retoucher_image", alias = "ajuster_image", alias = "image_adjustment")]
    AdjustImage {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        brightness: Option<f32>,
        #[serde(default)]
        contrast: Option<f32>,
        #[serde(default)]
        sharpness: Option<f32>,
        #[serde(default)]
        refinement: Option<f32>,
        #[serde(default)]
        grayscale: Option<bool>,
        #[serde(default)]
        rotate_deg: Option<i32>,
        #[serde(default)]
        flip_horizontal: Option<bool>,
        #[serde(default)]
        flip_vertical: Option<bool>,
    },
    #[serde(alias = "pivoter_image", alias = "rotation_image")]
    RotateImage {
        #[serde(default)]
        path: Option<String>,
        angle_deg: i32,
    },
    #[serde(alias = "retourner_image", alias = "miroir_image")]
    FlipImage {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        horizontal: bool,
        #[serde(default)]
        vertical: bool,
    },
    #[serde(alias = "save_workspace", alias = "sauvegarder_espace", alias = "save_session", alias = "on_verra_plus_tard")]
    SaveWorkspaceLayout {
        #[serde(default)]
        name: Option<String>,
    },
    #[serde(alias = "restore_workspace", alias = "restaurer_espace", alias = "charger_espace", alias = "load_workspace")]
    RestoreWorkspaceLayout {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        id: Option<String>,
    },
    RunBatchCommands {
        commands: Vec<String>,
        #[serde(default)]
        stop_on_error: Option<bool>,
        #[serde(default)]
        delay_ms: Option<u64>,
    },
    BatchHttpRequest {
        requests: Vec<BatchHttpRequestEntry>,
        #[serde(default)]
        stop_on_error: Option<bool>,
        #[serde(default, alias = "delay", alias = "interval", alias = "interval_ms")]
        delay_ms: Option<u64>,
        #[serde(default, alias = "show_card", alias = "floating_card", alias = "floating_window")]
        show_floating_card: Option<bool>,
        #[serde(default, alias = "title")]
        card_title: Option<String>,
    },
}

pub fn is_protocol_or_url(s: &str) -> bool {
    let lower = s.to_lowercase();
    lower.starts_with("ms-photos:")
        || lower.starts_with("msphotos:")
        || lower.starts_with("file://")
        || lower.starts_with("file:")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || (lower.contains(':') && !lower.contains(' ') && (lower.starts_with("calculator:") || lower.starts_with("mailto:") || lower.starts_with("tel:")))
}

pub fn friendly_label_for_url(url: &str) -> String {
    let lower = url.to_lowercase();
    if lower.contains("ms-photos:") || lower.contains("msphotos:") {
        "Ouvrir dans Photos".to_string()
    } else if lower.starts_with("file:") {
        let p = url.trim_start_matches("file://").trim_start_matches("file:");
        if let Some(fname) = std::path::Path::new(p).file_name().and_then(|n| n.to_str()) {
            format!("Ouvrir {fname}")
        } else {
            "Ouvrir le fichier".to_string()
        }
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        "Ouvrir le lien".to_string()
    } else {
        "Ouvrir".to_string()
    }
}

pub fn extract_label_and_url_from_text(s: &str) -> (String, Option<String>) {
    let trimmed = s.trim();

    if let Some(start_link) = trimmed.find("[link=\"") {
        if let Some(end_quote) = trimmed[start_link + 7..].find("\"]") {
            let url = &trimmed[start_link + 7..start_link + 7 + end_quote];
            let after = &trimmed[start_link + 7 + end_quote + 2..];
            let label = if let Some(end_tag) = after.find("[/link]") {
                after[..end_tag].trim()
            } else {
                after.trim()
            };
            let final_label = if label.is_empty() { friendly_label_for_url(url) } else { label.to_string() };
            return (final_label, Some(url.to_string()));
        }
    }

    if let Some(open_paren) = trimmed.rfind('(') {
        if let Some(close_paren) = trimmed.rfind(')') {
            if close_paren > open_paren {
                let inside = trimmed[open_paren + 1..close_paren].trim();
                if is_protocol_or_url(inside) {
                    let mut label = trimmed[..open_paren].trim().to_string();
                    if label.is_empty() {
                        label = friendly_label_for_url(inside);
                    }
                    return (label, Some(inside.to_string()));
                }
            }
        }
    }

    if is_protocol_or_url(trimmed) {
        return (friendly_label_for_url(trimmed), Some(trimmed.to_string()));
    }

    (trimmed.to_string(), None)
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum QuickSuggestionItem {
    Link {
        #[serde(alias = "title", alias = "name", alias = "text")]
        label: String,
        #[serde(alias = "uri", alias = "path", alias = "protocol", alias = "target")]
        url: String,
    },
    Text(String),
    Action(AgentAction),
    Value(serde_json::Value),
}

impl QuickSuggestionItem {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            QuickSuggestionItem::Link { label, .. } => Some(label.as_str()),
            QuickSuggestionItem::Text(s) => Some(s.as_str()),
            QuickSuggestionItem::Value(v) => {
                if let Some(s) = v.as_str() {
                    Some(s)
                } else if let Some(o) = v.as_object() {
                    o.get("label")
                        .or_else(|| o.get("title"))
                        .or_else(|| o.get("name"))
                        .or_else(|| o.get("text"))
                        .and_then(|val| val.as_str())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn to_display_string(&self) -> Option<String> {
        match self {
            QuickSuggestionItem::Link { label, .. } => {
                let clean = label.trim();
                if clean.is_empty() {
                    Some("Ouvrir".to_string())
                } else {
                    Some(clean.to_string())
                }
            }
            QuickSuggestionItem::Text(s) => {
                let (label, _) = extract_label_and_url_from_text(s);
                if label.is_empty() {
                    None
                } else {
                    Some(label)
                }
            }
            QuickSuggestionItem::Value(v) => {
                if let Some(s) = v.as_str() {
                    let (label, _) = extract_label_and_url_from_text(s);
                    Some(label)
                } else if let Some(o) = v.as_object() {
                    if let Some(lbl) = o.get("label")
                        .or_else(|| o.get("title"))
                        .or_else(|| o.get("name"))
                        .or_else(|| o.get("text"))
                        .and_then(|l| l.as_str())
                    {
                        Some(lbl.to_string())
                    } else if let Some(u) = o.get("url")
                        .or_else(|| o.get("uri"))
                        .or_else(|| o.get("path"))
                        .and_then(|u| u.as_str())
                    {
                        Some(friendly_label_for_url(u))
                    } else {
                        Some(v.to_string())
                    }
                } else {
                    Some(v.to_string())
                }
            }
            QuickSuggestionItem::Action(act) => match act {
                AgentAction::OpenFile { path } => {
                    let (label, _) = extract_label_and_url_from_text(path);
                    if label != path.as_str() {
                        Some(label)
                    } else {
                        Some(friendly_label_for_url(path))
                    }
                }
                AgentAction::OpenApp { name } => Some(format!("Ouvrir {name}")),
                AgentAction::NavigateToUrl { url, .. } => Some(format!("Naviguer vers {url}")),
                AgentAction::OpenSearch => Some("Recherche Windows (OS)".to_string()),
                AgentAction::OpenSearchBrowser => Some("Recherche Web (Navigateur)".to_string()),
                AgentAction::NavigateBack => Some("Page précédente (Retour)".to_string()),
                AgentAction::NavigateForward => Some("Page suivante (Avance)".to_string()),
                AgentAction::UndoTimeWindow { minutes, count } => {
                    if let Some(m) = minutes {
                        Some(format!("Annuler les actions des {m} dernières minutes"))
                    } else if let Some(c) = count {
                        Some(format!("Annuler les {c} dernières actions"))
                    } else {
                        Some("Annuler les dernières actions".to_string())
                    }
                }
                AgentAction::RestoreDraft { target } => {
                    Some(format!("Restaurer le texte d'origine ({})", target.as_deref().unwrap_or("champ actif")))
                }
                AgentAction::FocusAddressBar { .. } => Some("Sélectionner la barre d'adresse".to_string()),
                AgentAction::ClickElement { target_name, .. } => Some(format!("Cliquer {target_name}")),
                AgentAction::ClickButton { button_name, .. } => Some(format!("Cliquer {button_name}")),
                AgentAction::CloseApp { name } => Some(format!("Fermer {name}")),
                AgentAction::FocusWindow { title, .. } => {
                    let t = title.as_deref().unwrap_or("la fenêtre");
                    Some(format!("Activer la fenêtre {t}"))
                }
                AgentAction::Scroll { direction, .. } => Some(format!("Faire défiler ({direction})")),
                AgentAction::ReadEditorContent { window, .. } => Some(format!("Lire le fichier ({})", window.as_deref().unwrap_or("éditeur"))),
                AgentAction::Dictate { text, .. } => {
                    let preview: String = text.chars().take(22).collect();
                    Some(format!("Dicter : \"{preview}\""))
                }
                AgentAction::CursorMove { command } => {
                    Some(format!("Curseur : {command}"))
                }
                AgentAction::ActivateDictation { .. } => Some("Activer le mode dictée".to_string()),
                AgentAction::DeactivateDictation => Some("Arrêter la dictée".to_string()),
                AgentAction::ToggleDictation { .. } => Some("Basculer la dictée".to_string()),
                AgentAction::SelectTextBetween { from, to, .. } => {
                    Some(format!("Sélectionner de \"{from}\" à \"{to}\""))
                }
                AgentAction::EnableAutostart => Some("Activer le démarrage automatique".to_string()),
                AgentAction::DisableAutostart => Some("Désactiver le démarrage automatique".to_string()),
                AgentAction::CheckAutostart => Some("Statut du démarrage automatique".to_string()),
                AgentAction::SetAutostart { enabled } => {
                    if *enabled {
                        Some("Activer le démarrage automatique".to_string())
                    } else {
                        Some("Désactiver le démarrage automatique".to_string())
                    }
                }
            AgentAction::SetProactiveCompanion { enabled, .. } => {
                if *enabled {
                    Some("Activer les pensées du compagnon".to_string())
                } else {
                    Some("Désactiver les pensées du compagnon".to_string())
                }
            }
                AgentAction::SetReasoningPasses { passes, .. } => {
                    Some(format!("Ajuster à {passes} passes"))
                }
                AgentAction::SchedulePrompt { delay_seconds, prompt, label } => {
                    let title = label.as_deref().unwrap_or(prompt);
                    Some(format!("Différer ({delay_seconds}s) : {title}"))
                }
                AgentAction::ScheduleCron { cron, prompt, label } => {
                    let title = label.as_deref().unwrap_or(prompt);
                    Some(format!("Cron ({cron}) : {title}"))
                }
                AgentAction::CancelScheduledTask { id } => {
                    Some(format!("Annuler le rappel #{id}"))
                }
                AgentAction::SchedulePrompts { tasks } => {
                    Some(format!("Planifier {} tâche(s) différée(s)", tasks.len()))
                }
                AgentAction::CancelScheduledTasks => Some("Annuler les commandes différées".to_string()),
                AgentAction::MuteAudio => Some("Couper les flux audio parasites".to_string()),
                AgentAction::SetVolume { command } => Some(format!("Volume : {command}")),
                AgentAction::SetCursorSize { command } => Some(format!("Taille du curseur : {command}")),
                AgentAction::ShowFloatingCard { title, .. } => Some(format!("Afficher : {title}")),
                AgentAction::CloseFloatingCard { id } => Some(format!("Fermer {id}")),
                AgentAction::ToggleNumberedTargets { enabled } => match enabled {
                    Some(true) => Some("Afficher les numéros".to_string()),
                    Some(false) => Some("Masquer les numéros".to_string()),
                    None => Some("Basculer les numéros".to_string()),
                },
                AgentAction::ClickNumberedTarget { index } => Some(format!("Cliquer sur le numéro {index}")),
                AgentAction::NextNumberedChunk => Some("50 badges suivants".to_string()),
                AgentAction::PreviousNumberedChunk => Some("50 badges précédents".to_string()),
                AgentAction::LiveSubtitles { enabled, .. } => {
                    if *enabled {
                        Some("Activer les sous-titres".to_string())
                    } else {
                        Some("Désactiver les sous-titres".to_string())
                    }
                }
                AgentAction::OpenTwitchChat { channel, .. } => Some(format!("Ouvrir le chat #{channel}")),
                AgentAction::SwitchTab { tab } => Some(format!("Basculer vers l'onglet {tab}")),
                AgentAction::HomeControl { domain, service, entity_id, address, .. } => {
                    let ent = entity_id.as_deref().or(address.as_deref()).unwrap_or(domain.as_str());
                    Some(format!("Domotique : {service} ({ent})"))
                }
                AgentAction::HomeScene { scene } => {
                    let sc = scene.to_lowercase();
                    if sc.contains("sleep") || sc.contains("sommeil") || sc.contains("nuit") {
                        Some("🌙 Mode Sommeil (Lit à plat, volets, lumières, verrouillage)".to_string())
                    } else if sc.contains("repas") || sc.contains("travail") || sc.contains("meal") || sc.contains("work") {
                        Some("🥣 Mode Repas / Travail (Tête relevée, lumière, fenêtre centrée)".to_string())
                    } else if sc.contains("relax") || sc.contains("detente") || sc.contains("détente") {
                        Some("🛋️ Mode Détente (Relaxation, lumière tamisée)".to_string())
                    } else {
                        Some(format!("Scénario domotique : {scene}"))
                    }
                }
                AgentAction::ClearClipboard => Some("Vider le presse-papier".to_string()),
                AgentAction::LockSession => Some("Verrouiller la session".to_string()),
                AgentAction::AdjustImage { .. } => Some("Ajuster l'image".to_string()),
                AgentAction::RotateImage { angle_deg, .. } => Some(format!("Pivoter l'image ({angle_deg}°)")),
                AgentAction::FlipImage { horizontal, vertical, .. } => {
                    if *horizontal && *vertical {
                        Some("Retourner l'image (horizontal et vertical)".to_string())
                    } else if *vertical {
                        Some("Miroir vertical de l'image".to_string())
                    } else {
                        Some("Miroir horizontal de l'image".to_string())
                    }
                }
                AgentAction::SaveWorkspaceLayout { name } => {
                    let n = name.as_deref().unwrap_or("actuel");
                    Some(format!("Sauvegarder l'espace ({n})"))
                }
                AgentAction::RestoreWorkspaceLayout { name, .. } => {
                    let n = name.as_deref().unwrap_or("précédent");
                    Some(format!("Restaurer l'espace ({n})"))
                }
                AgentAction::RunBatchCommands { commands, .. } => {
                    Some(format!("Exécuter {} commande(s)", commands.len()))
                }
                AgentAction::BatchHttpRequest { requests, .. } => {
                    Some(format!("Lancer {} requête(s)", requests.len()))
                }
                _ => None,
            },
        }
    }

    pub fn target_url(&self) -> Option<String> {
        match self {
            QuickSuggestionItem::Link { url, .. } => {
                let t = url.trim();
                if !t.is_empty() {
                    Some(t.to_string())
                } else {
                    None
                }
            }
            QuickSuggestionItem::Text(s) => {
                let (_, url_opt) = extract_label_and_url_from_text(s);
                url_opt
            }
            QuickSuggestionItem::Value(v) => {
                if let Some(s) = v.as_str() {
                    let (_, url_opt) = extract_label_and_url_from_text(s);
                    url_opt
                } else if let Some(o) = v.as_object() {
                    o.get("url")
                        .or_else(|| o.get("uri"))
                        .or_else(|| o.get("path"))
                        .or_else(|| o.get("protocol"))
                        .or_else(|| o.get("target"))
                        .and_then(|u| u.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            }
            QuickSuggestionItem::Action(act) => match act {
                AgentAction::OpenFile { path } => Some(path.clone()),
                AgentAction::NavigateToUrl { url, .. } => Some(url.clone()),
                _ => None,
            },
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AgentResponsePayload {
    #[serde(default)]
    pub narration: String,
    #[serde(default)]
    pub actions: Vec<AgentAction>,
    #[serde(default)]
    pub quick_suggestions: Vec<QuickSuggestionItem>,
    #[serde(default)]
    pub invalid_request: bool,
    #[serde(default, rename = "nextPass", alias = "next_pass")]
    pub next_pass: Option<bool>,
    #[serde(default, alias = "next_passes", alias = "max_passes", alias = "reasoning_passes")]
    pub next_passes: Option<usize>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChatResponseFormat {
    pub r#type: String,
}

#[derive(Serialize, Debug)]
pub struct DeepSeekChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: f32,
    pub max_tokens: u32,
    pub top_p: f32,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<ChatResponseFormat>,
}

#[derive(Deserialize, Debug)]
pub struct DeepSeekChoice {
    pub message: ChatMessage,
}

#[derive(Deserialize, Debug)]
pub struct DeepSeekChatResponse {
    pub choices: Vec<DeepSeekChoice>,
}