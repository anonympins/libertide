use eframe::egui::Color32;
use crate::fs_util::read_env_var_from_file;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    LlmProvider,
    Accessibility,
    Voice,
    Theme,
    Language,
    Macros,
    Devices,
    Keybindings,
    Credits,
    HomeAutomation,
    Profiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTheme {
    CyberCyan,
    EmeraldGreen,
    NeonPurple,
    ArcadeRetro,
    GivrePolaire,
    SolaireCrepuscule,
    PhosphoreTerminal,
    HighContrastYellow,
    HighContrastWhite,
    SoftAmber,
    ColorblindFriendly,
}

#[derive(Debug, Clone)]
pub struct ThemeColors {
    pub clear_color: [f32; 4],
    pub panel_bg: Color32,
    pub control_bg: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_user: Color32,
    pub text_agent: Color32,
    pub avatar_ring: [u8; 3],
    pub avatar_core: Color32,
    pub modal_bg: Color32,
    pub tab_active_bg: Color32,
    pub tab_inactive_bg: Color32,
}

impl AppTheme {
    pub const ALL: &'static [Self] = &[
        Self::CyberCyan,
        Self::EmeraldGreen,
        Self::NeonPurple,
        Self::ArcadeRetro,
        Self::GivrePolaire,
        Self::SolaireCrepuscule,
        Self::PhosphoreTerminal,
        Self::HighContrastYellow,
        Self::HighContrastWhite,
        Self::SoftAmber,
        Self::ColorblindFriendly,
    ];

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::CyberCyan => "Cyber cyan (sombre moderne)",
            Self::EmeraldGreen => "Émeraude menthe (vert apaisant)",
            Self::NeonPurple => "Améthyste néon (violet moderne)",
            Self::ArcadeRetro => "Arcade rétro (néon et magenta)",
            Self::GivrePolaire => "Givre polaire (bleu arctique)",
            Self::SolaireCrepuscule => "Solaire crépuscule (orange et pêche)",
            Self::PhosphoreTerminal => "Phosphore terminal (vert CRT)",
            Self::HighContrastYellow => "Contraste élevé jaune (WCAG AAA)",
            Self::HighContrastWhite => "Contraste élevé blanc et noir",
            Self::SoftAmber => "Ambre doux (confort visuel et nuit)",
            Self::ColorblindFriendly => "Bleu et jaune (daltonisme)",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::CyberCyan => "Thème sombre par défaut avec accents cyan néon.",
            Self::EmeraldGreen => "Teintes vert menthe et forêt sombre relaxantes pour la vue.",
            Self::NeonPurple => "Violet électrique et magenta sombre pour un style néo-synthwave.",
            Self::ArcadeRetro => "Ambiance synthwave et salle d'arcade rétro aux accents fuchsia et bleu électrique.",
            Self::GivrePolaire => "Teintes froides et pures inspirées des glaciers avec un contraste apaisant et cristallin.",
            Self::SolaireCrepuscule => "Palette chaleureuse et lumineuse aux teintes de coucher de soleil et d'agrumes vifs.",
            Self::PhosphoreTerminal => "Hommage aux anciens moniteurs d'ordinateur à haute lisibilité et vert cathodique éclatant.",
            Self::HighContrastYellow => "Noir pur et jaune d'or à fort contraste. Recommandé pour la malvoyance et la basse vision.",
            Self::HighContrastWhite => "Bordures et textes en blanc éclatant sur fond noir mat.",
            Self::SoftAmber => "Teintes chaudes réduisant la lumière bleue et la fatigue oculaire nocturne.",
            Self::ColorblindFriendly => "Bleu cobalt et jaune haute visibilité optimisés pour deutéranopie et protanopie.",
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Self::CyberCyan => "cyber_cyan",
            Self::EmeraldGreen => "emerald_green",
            Self::NeonPurple => "neon_purple",
            Self::ArcadeRetro => "arcade_retro",
            Self::GivrePolaire => "givre_polaire",
            Self::SolaireCrepuscule => "solaire_crepuscule",
            Self::PhosphoreTerminal => "phosphore_terminal",
            Self::HighContrastYellow => "high_contrast_yellow",
            Self::HighContrastWhite => "high_contrast_white",
            Self::SoftAmber => "soft_amber",
            Self::ColorblindFriendly => "colorblind_friendly",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_lowercase().as_str() {
            "cyber_cyan" | "cyan" | "default" | "sombre" => Some(Self::CyberCyan),
            "emerald_green" | "emerald" | "green" | "vert" | "emeraude" | "émeraude" => Some(Self::EmeraldGreen),
            "neon_purple" | "purple" | "violet" | "amethyste" | "améthyste" => Some(Self::NeonPurple),
            "arcade_retro" | "arcade" | "retro" | "synthwave" | "80s" => Some(Self::ArcadeRetro),
            "givre_polaire" | "givre" | "polaire" | "glacier" | "frost" | "nordic" => Some(Self::GivrePolaire),
            "solaire_crepuscule" | "solaire" | "crepuscule" | "crépuscule" | "sunset" | "coral" | "orange" => Some(Self::SolaireCrepuscule),
            "phosphore_terminal" | "phosphore" | "terminal" | "matrix" | "crt" => Some(Self::PhosphoreTerminal),
            "high_contrast_yellow" | "yellow" | "jaune" | "wcag" => Some(Self::HighContrastYellow),
            "high_contrast_white" | "white" | "blanc" => Some(Self::HighContrastWhite),
            "soft_amber" | "amber" | "ambre" | "nuit" => Some(Self::SoftAmber),
            "colorblind_friendly" | "colorblind" | "daltonisme" => Some(Self::ColorblindFriendly),
            _ => None,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::CyberCyan => Self::EmeraldGreen,
            Self::EmeraldGreen => Self::NeonPurple,
            Self::NeonPurple => Self::ArcadeRetro,
            Self::ArcadeRetro => Self::GivrePolaire,
            Self::GivrePolaire => Self::SolaireCrepuscule,
            Self::SolaireCrepuscule => Self::PhosphoreTerminal,
            Self::PhosphoreTerminal => Self::HighContrastYellow,
            Self::HighContrastYellow => Self::HighContrastWhite,
            Self::HighContrastWhite => Self::SoftAmber,
            Self::SoftAmber => Self::ColorblindFriendly,
            Self::ColorblindFriendly => Self::CyberCyan,
        }
    }

    pub fn resolve_theme() -> Self {
        if let Ok(val) = std::env::var("THEME") {
            if let Some(t) = Self::from_key(&val) {
                return t;
            }
        }
        if let Some(val) = read_env_var_from_file(".env", "THEME") {
            if let Some(t) = Self::from_key(&val) {
                return t;
            }
        }
        Self::CyberCyan
    }

    pub fn colors(&self) -> ThemeColors {
        match self {
            Self::CyberCyan => ThemeColors {
                clear_color: [0.0, 0.0, 0.0, 0.75],
                panel_bg: Color32::from_rgba_unmultiplied(0, 0, 0, 180),
                control_bg: Color32::from_rgb(18, 20, 26),
                border: Color32::from_rgba_unmultiplied(0, 180, 255, 75),
                border_subtle: Color32::from_rgba_unmultiplied(0, 180, 255, 45),
                accent: Color32::from_rgb(0, 200, 255),
                accent_text: Color32::from_rgb(220, 240, 255),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(170, 185, 205),
                text_user: Color32::from_rgb(255, 230, 150),
                text_agent: Color32::WHITE,
                avatar_ring: [0, 180, 255],
                avatar_core: Color32::from_rgba_unmultiplied(0, 180, 255, 220),
                modal_bg: Color32::from_rgb(12, 15, 20),
                tab_active_bg: Color32::from_rgba_unmultiplied(0, 180, 255, 55),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::EmeraldGreen => ThemeColors {
                clear_color: [0.03, 0.07, 0.05, 0.82],
                panel_bg: Color32::from_rgb(8, 20, 15),
                control_bg: Color32::from_rgb(12, 28, 20),
                border: Color32::from_rgb(0, 210, 140),
                border_subtle: Color32::from_rgba_unmultiplied(0, 210, 140, 55),
                accent: Color32::from_rgb(0, 230, 150),
                accent_text: Color32::from_rgb(220, 255, 240),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(160, 210, 190),
                text_user: Color32::from_rgb(160, 255, 210),
                text_agent: Color32::WHITE,
                avatar_ring: [0, 225, 145],
                avatar_core: Color32::from_rgb(0, 225, 145),
                modal_bg: Color32::from_rgb(10, 20, 16),
                tab_active_bg: Color32::from_rgba_unmultiplied(0, 220, 140, 60),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::NeonPurple => ThemeColors {
                clear_color: [0.06, 0.04, 0.09, 0.82],
                panel_bg: Color32::from_rgb(18, 12, 26),
                control_bg: Color32::from_rgb(26, 16, 38),
                border: Color32::from_rgb(180, 95, 255),
                border_subtle: Color32::from_rgba_unmultiplied(180, 95, 255, 55),
                accent: Color32::from_rgb(190, 105, 255),
                accent_text: Color32::from_rgb(245, 230, 255),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(195, 175, 225),
                text_user: Color32::from_rgb(255, 185, 245),
                text_agent: Color32::WHITE,
                avatar_ring: [190, 105, 255],
                avatar_core: Color32::from_rgb(190, 105, 255),
                modal_bg: Color32::from_rgb(16, 12, 24),
                tab_active_bg: Color32::from_rgba_unmultiplied(190, 105, 255, 60),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::ArcadeRetro => ThemeColors {
                clear_color: [0.05, 0.02, 0.08, 0.85],
                panel_bg: Color32::from_rgb(16, 8, 22),
                control_bg: Color32::from_rgb(24, 12, 34),
                border: Color32::from_rgb(255, 42, 133),
                border_subtle: Color32::from_rgba_unmultiplied(255, 42, 133, 60),
                accent: Color32::from_rgb(255, 42, 133),
                accent_text: Color32::from_rgb(255, 220, 240),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(215, 175, 225),
                text_user: Color32::from_rgb(0, 240, 255),
                text_agent: Color32::WHITE,
                avatar_ring: [255, 42, 133],
                avatar_core: Color32::from_rgb(0, 230, 255),
                modal_bg: Color32::from_rgb(14, 6, 20),
                tab_active_bg: Color32::from_rgba_unmultiplied(255, 42, 133, 60),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::GivrePolaire => ThemeColors {
                clear_color: [0.03, 0.06, 0.10, 0.85],
                panel_bg: Color32::from_rgb(8, 16, 26),
                control_bg: Color32::from_rgb(14, 24, 38),
                border: Color32::from_rgb(100, 210, 255),
                border_subtle: Color32::from_rgba_unmultiplied(100, 210, 255, 60),
                accent: Color32::from_rgb(100, 220, 255),
                accent_text: Color32::from_rgb(230, 248, 255),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(175, 210, 235),
                text_user: Color32::from_rgb(140, 245, 230),
                text_agent: Color32::WHITE,
                avatar_ring: [100, 210, 255],
                avatar_core: Color32::from_rgb(100, 220, 255),
                modal_bg: Color32::from_rgb(6, 12, 22),
                tab_active_bg: Color32::from_rgba_unmultiplied(100, 210, 255, 55),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::SolaireCrepuscule => ThemeColors {
                clear_color: [0.08, 0.04, 0.06, 0.85],
                panel_bg: Color32::from_rgb(22, 12, 18),
                control_bg: Color32::from_rgb(32, 18, 26),
                border: Color32::from_rgb(255, 120, 60),
                border_subtle: Color32::from_rgba_unmultiplied(255, 120, 60, 60),
                accent: Color32::from_rgb(255, 130, 70),
                accent_text: Color32::from_rgb(255, 235, 220),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(225, 180, 180),
                text_user: Color32::from_rgb(255, 215, 130),
                text_agent: Color32::WHITE,
                avatar_ring: [255, 120, 60],
                avatar_core: Color32::from_rgb(255, 180, 50),
                modal_bg: Color32::from_rgb(18, 10, 14),
                tab_active_bg: Color32::from_rgba_unmultiplied(255, 120, 60, 60),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::PhosphoreTerminal => ThemeColors {
                clear_color: [0.01, 0.04, 0.02, 0.90],
                panel_bg: Color32::from_rgb(4, 12, 6),
                control_bg: Color32::from_rgb(8, 20, 12),
                border: Color32::from_rgb(50, 255, 80),
                border_subtle: Color32::from_rgba_unmultiplied(50, 255, 80, 60),
                accent: Color32::from_rgb(50, 255, 80),
                accent_text: Color32::from_rgb(220, 255, 225),
                text_primary: Color32::from_rgb(225, 255, 230),
                text_secondary: Color32::from_rgb(140, 220, 155),
                text_user: Color32::from_rgb(240, 255, 120),
                text_agent: Color32::WHITE,
                avatar_ring: [50, 255, 80],
                avatar_core: Color32::from_rgb(50, 255, 80),
                modal_bg: Color32::from_rgb(2, 8, 4),
                tab_active_bg: Color32::from_rgba_unmultiplied(50, 255, 80, 55),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            },
            Self::HighContrastYellow => ThemeColors {
                clear_color: [0.0, 0.0, 0.0, 0.95],
                panel_bg: Color32::from_rgb(0, 0, 0),
                control_bg: Color32::from_rgb(10, 10, 10),
                border: Color32::from_rgb(255, 234, 0),
                border_subtle: Color32::from_rgba_unmultiplied(255, 234, 0, 120),
                accent: Color32::from_rgb(255, 234, 0),
                accent_text: Color32::from_rgb(255, 255, 0),
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(255, 234, 0),
                text_user: Color32::from_rgb(255, 234, 0),
                text_agent: Color32::WHITE,
                avatar_ring: [255, 234, 0],
                avatar_core: Color32::from_rgb(255, 234, 0),
                modal_bg: Color32::from_rgb(0, 0, 0),
                tab_active_bg: Color32::from_rgba_unmultiplied(255, 234, 0, 70),
                tab_inactive_bg: Color32::from_rgb(20, 20, 20),
            },
            Self::HighContrastWhite => ThemeColors {
                clear_color: [0.0, 0.0, 0.0, 0.95],
                panel_bg: Color32::from_rgb(0, 0, 0),
                control_bg: Color32::from_rgb(12, 12, 12),
                border: Color32::WHITE,
                border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 120),
                accent: Color32::WHITE,
                accent_text: Color32::WHITE,
                text_primary: Color32::WHITE,
                text_secondary: Color32::from_rgb(210, 210, 210),
                text_user: Color32::WHITE,
                text_agent: Color32::WHITE,
                avatar_ring: [255, 255, 255],
                avatar_core: Color32::WHITE,
                modal_bg: Color32::from_rgb(5, 5, 5),
                tab_active_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 65),
                tab_inactive_bg: Color32::from_rgb(25, 25, 25),
            },
            Self::SoftAmber => ThemeColors {
                clear_color: [0.08, 0.06, 0.04, 0.85],
                panel_bg: Color32::from_rgb(24, 18, 14),
                control_bg: Color32::from_rgb(32, 22, 16),
                border: Color32::from_rgb(220, 140, 45),
                border_subtle: Color32::from_rgba_unmultiplied(220, 140, 45, 60),
                accent: Color32::from_rgb(230, 145, 45),
                accent_text: Color32::from_rgb(255, 225, 170),
                text_primary: Color32::from_rgb(250, 240, 230),
                text_secondary: Color32::from_rgb(210, 185, 155),
                text_user: Color32::from_rgb(255, 200, 110),
                text_agent: Color32::from_rgb(255, 245, 235),
                avatar_ring: [220, 140, 45],
                avatar_core: Color32::from_rgb(220, 140, 45),
                modal_bg: Color32::from_rgb(22, 16, 12),
                tab_active_bg: Color32::from_rgba_unmultiplied(220, 140, 45, 60),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            },
            Self::ColorblindFriendly => ThemeColors {
                clear_color: [0.03, 0.05, 0.10, 0.82],
                panel_bg: Color32::from_rgb(10, 18, 28),
                control_bg: Color32::from_rgb(14, 24, 38),
                border: Color32::from_rgb(40, 135, 255),
                border_subtle: Color32::from_rgba_unmultiplied(40, 135, 255, 75),
                accent: Color32::from_rgb(40, 135, 255),
                accent_text: Color32::WHITE,
                text_primary: Color32::from_rgb(240, 245, 255),
                text_secondary: Color32::from_rgb(160, 195, 235),
                text_user: Color32::from_rgb(255, 235, 20),
                text_agent: Color32::from_rgb(230, 245, 255),
                avatar_ring: [40, 135, 255],
                avatar_core: Color32::from_rgb(255, 235, 20),
                modal_bg: Color32::from_rgb(10, 16, 26),
                tab_active_bg: Color32::from_rgba_unmultiplied(40, 135, 255, 65),
                tab_inactive_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            },
        }
    }
}

pub fn localized_theme_name(theme: AppTheme) -> String {
    let key = theme.key().to_lowercase();
    let name_low = theme.display_name().to_lowercase();
    if key.contains("arcade") || name_low.contains("arcade") {
        let tr = t!("themes.arcade_retro.name").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.display_name().to_string() } else { tr }
    } else if key.contains("givre") || name_low.contains("givre") || key.contains("polaire") || name_low.contains("polaire") {
        let tr = t!("themes.givre_polaire.name").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.display_name().to_string() } else { tr }
    } else if key.contains("solaire") || name_low.contains("solaire") || key.contains("crepuscule") {
        let tr = t!("themes.solaire_crepuscule.name").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.display_name().to_string() } else { tr }
    } else if key.contains("phosphore") || name_low.contains("phosphore") || key.contains("terminal") {
        let tr = t!("themes.phosphore_terminal.name").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.display_name().to_string() } else { tr }
    } else if key.contains("cyan") || name_low.contains("cyan") {
        t!("themes.cyber_cyan.name").to_string()
    } else if key.contains("emerald") || key.contains("emeraude") || name_low.contains("menthe") || name_low.contains("emerald") || name_low.contains("émeraude") {
        t!("themes.mint_emerald.name").to_string()
    } else if key.contains("purple") || key.contains("amethyst") || name_low.contains("améthyste") || name_low.contains("purple") {
        t!("themes.neon_purple.name").to_string()
    } else if (key.contains("yellow") || name_low.contains("jaune") || name_low.contains("yellow")) && (key.contains("contrast") || name_low.contains("contraste")) {
        t!("themes.high_contrast_yellow.name").to_string()
    } else if (key.contains("white") || name_low.contains("blanc") || name_low.contains("white")) && (key.contains("contrast") || name_low.contains("contraste")) {
        t!("themes.high_contrast_white.name").to_string()
    } else if key.contains("amber") || key.contains("ambre") || name_low.contains("ambre") || name_low.contains("amber") {
        t!("themes.soft_amber.name").to_string()
    } else if key.contains("colorblind") || key.contains("dalton") || name_low.contains("dalton") || name_low.contains("colorblind") {
        t!("themes.colorblind_friendly.name").to_string()
    } else {
        theme.display_name().to_string()
    }
}

pub fn localized_theme_desc(theme: AppTheme) -> String {
    let key = theme.key().to_lowercase();
    let name_low = theme.display_name().to_lowercase();
    if key.contains("arcade") || name_low.contains("arcade") {
        let tr = t!("themes.arcade_retro.desc").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.description().to_string() } else { tr }
    } else if key.contains("givre") || name_low.contains("givre") || key.contains("polaire") || name_low.contains("polaire") {
        let tr = t!("themes.givre_polaire.desc").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.description().to_string() } else { tr }
    } else if key.contains("solaire") || name_low.contains("solaire") || key.contains("crepuscule") {
        let tr = t!("themes.solaire_crepuscule.desc").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.description().to_string() } else { tr }
    } else if key.contains("phosphore") || name_low.contains("phosphore") || key.contains("terminal") {
        let tr = t!("themes.phosphore_terminal.desc").to_string();
        if tr.starts_with("themes.") || tr.is_empty() { theme.description().to_string() } else { tr }
    } else if key.contains("cyan") || name_low.contains("cyan") {
        t!("themes.cyber_cyan.desc").to_string()
    } else if key.contains("emerald") || key.contains("emeraude") || name_low.contains("menthe") || name_low.contains("emerald") || name_low.contains("émeraude") {
        t!("themes.mint_emerald.desc").to_string()
    } else if key.contains("purple") || key.contains("amethyst") || name_low.contains("améthyste") || name_low.contains("purple") {
        t!("themes.neon_purple.desc").to_string()
    } else if (key.contains("yellow") || name_low.contains("jaune") || name_low.contains("yellow")) && (key.contains("contrast") || name_low.contains("contraste")) {
        t!("themes.high_contrast_yellow.desc").to_string()
    } else if (key.contains("white") || name_low.contains("blanc") || name_low.contains("white")) && (key.contains("contrast") || name_low.contains("contraste")) {
        t!("themes.high_contrast_white.desc").to_string()
    } else if key.contains("amber") || key.contains("ambre") || name_low.contains("ambre") || name_low.contains("amber") {
        t!("themes.soft_amber.desc").to_string()
    } else if key.contains("colorblind") || key.contains("dalton") || name_low.contains("dalton") || name_low.contains("colorblind") {
        t!("themes.colorblind_friendly.desc").to_string()
    } else {
        theme.description().to_string()
    }
}