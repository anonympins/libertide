use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender as StdSender};
use std::time::{Duration, Instant};

use crate::audio_player::AudioPlayer;
use crate::fs_util::read_env_var_from_file;
use crate::set_tts_audio_level;
pub(crate) use crate::types::{AgentEvent, AgentStatus, TtsCommand, VoiceGender};

/// Vérifie si la narration vocale est autorisée dans le contexte actuel.
/// Par défaut, la narration ne doit pas se faire en dehors de la fenêtre Libertide.
/// Il faut avoir activé la déficience visuelle pour autoriser la narration hors de la fenêtre.
pub fn is_narration_allowed() -> bool {
    if crate::automation::is_libertide_active_window() {
        return true;
    }
    crate::automation::has_visual_disability()
}

/// Convertit les caractères non latins (cyrillique, grec, arabe, hébreu, kana japonais) en leur équivalent phonétique
fn transliterate_non_latin(c: char) -> Option<&'static str> {
    match c {
        // Cyrillique
        'а' | 'А' => Some("a"),
        'б' | 'Б' => Some("b"),
        'в' | 'В' => Some("v"),
        'г' | 'Г' => Some("g"),
        'д' | 'Д' => Some("d"),
        'е' | 'Е' | 'э' | 'Э' => Some("e"),
        'ё' | 'Ё' => Some("yo"),
        'ж' | 'Ж' => Some("j"),
        'з' | 'З' => Some("z"),
        'и' | 'И' => Some("i"),
        'й' | 'Й' => Some("y"),
        'к' | 'К' => Some("k"),
        'л' | 'Л' => Some("l"),
        'м' | 'М' => Some("m"),
        'н' | 'Н' => Some("n"),
        'о' | 'О' => Some("o"),
        'п' | 'П' => Some("p"),
        'р' | 'Р' => Some("r"),
        'с' | 'С' => Some("s"),
        'т' | 'Т' => Some("t"),
        'у' | 'У' => Some("ou"),
        'ф' | 'Ф' => Some("f"),
        'х' | 'Х' => Some("kh"),
        'ц' | 'Ц' => Some("ts"),
        'ч' | 'Ч' => Some("tch"),
        'ш' | 'Ш' => Some("ch"),
        'щ' | 'Щ' => Some("chtch"),
        'ъ' | 'Ъ' | 'ь' | 'Ь' => Some(""),
        'ы' | 'Ы' => Some("y"),
        'ю' | 'Ю' => Some("you"),
        'я' | 'Я' => Some("ya"),
        // Cyrillique étendu (ukrainien, biélorusse, serbe, macédonien)
        'і' | 'І' => Some("i"),
        'ї' | 'Ї' => Some("yi"),
        'є' | 'Є' => Some("ye"),
        'ґ' | 'Ґ' => Some("g"),
        'ў' | 'Ў' => Some("ou"),
        'ј' | 'Ј' => Some("y"),
        'љ' | 'Љ' => Some("ly"),
        'њ' | 'Њ' => Some("ny"),
        'ћ' | 'Ћ' => Some("tch"),
        'џ' | 'Џ' => Some("dj"),
        // Grec
        'α' | 'Α' => Some("a"),
        'β' | 'Β' => Some("v"),
        'γ' | 'Γ' => Some("g"),
        'δ' | 'Δ' => Some("d"),
        'ε' | 'Ε' => Some("e"),
        'ζ' | 'Ζ' => Some("z"),
        'η' | 'Η' => Some("i"),
        'θ' | 'Θ' => Some("th"),
        'ι' | 'Ι' => Some("i"),
        'κ' | 'Κ' => Some("k"),
        'λ' | 'Λ' => Some("l"),
        'μ' | 'Μ' => Some("m"),
        'ν' | 'Ν' => Some("n"),
        'ξ' | 'Ξ' => Some("x"),
        'ο' | 'Ο' => Some("o"),
        'π' | 'Π' => Some("p"),
        'ρ' | 'Ρ' => Some("r"),
        'σ' | 'Σ' | 'ς' => Some("s"),
        'τ' | 'Τ' => Some("t"),
        'υ' | 'Υ' => Some("y"),
        'φ' | 'Φ' => Some("ph"),
        'χ' | 'Χ' => Some("kh"),
        'ψ' | 'Ψ' => Some("ps"),
        'ω' | 'Ω' => Some("o"),
        // Hébreu
        'א' => Some("a"),
        'ב' => Some("b"),
        'ג' => Some("g"),
        'ד' => Some("d"),
        'ה' => Some("h"),
        'ו' => Some("v"),
        'ז' => Some("z"),
        'ח' => Some("kh"),
        'ט' => Some("t"),
        'י' => Some("y"),
        'כ' | 'ך' => Some("kh"),
        'ל' => Some("l"),
        'מ' | 'ם' => Some("m"),
        'נ' | 'ן' => Some("n"),
        'ס' => Some("s"),
        'ע' => Some("a"),
        'פ' | 'ף' => Some("f"),
        'צ' | 'ץ' => Some("ts"),
        'ק' => Some("k"),
        'ר' => Some("r"),
        'ש' => Some("ch"),
        'ת' => Some("t"),
        // Arabe
        'ا' | 'أ' | 'إ' | 'آ' => Some("a"),
        'ب' => Some("b"),
        'ت' | 'ة' => Some("t"),
        'ث' => Some("th"),
        'ج' => Some("dj"),
        'ح' => Some("h"),
        'خ' => Some("kh"),
        'د' => Some("d"),
        'ذ' => Some("dh"),
        'ر' => Some("r"),
        'ز' => Some("z"),
        'س' => Some("s"),
        'ش' => Some("ch"),
        'ص' => Some("s"),
        'ض' => Some("d"),
        'ط' => Some("t"),
        'ظ' => Some("dh"),
        'ع' => Some("a"),
        'غ' => Some("gh"),
        'ف' => Some("f"),
        'ق' => Some("q"),
        'ك' => Some("k"),
        'ل' => Some("l"),
        'م' => Some("m"),
        'ن' => Some("n"),
        'ه' => Some("h"),
        'و' | 'ؤ' => Some("ou"),
        'ي' | 'ى' | 'ئ' => Some("y"),
        'ء' => Some(""),
        // Syllabaire japonais (hiragana et katakana)
        'あ' | 'ア' => Some("a"),
        'い' | 'イ' => Some("i"),
        'う' | 'ウ' => Some("ou"),
        'え' | 'エ' => Some("e"),
        'お' | 'オ' => Some("o"),
        'か' | 'カ' => Some("ka"),
        'き' | 'キ' => Some("ki"),
        'く' | 'ク' => Some("kou"),
        'け' | 'ケ' => Some("ke"),
        'こ' | 'コ' => Some("ko"),
        'さ' | 'サ' => Some("sa"),
        'し' | 'シ' => Some("chi"),
        'す' | 'ス' => Some("sou"),
        'せ' | 'セ' => Some("se"),
        'そ' | 'ソ' => Some("so"),
        'た' | 'タ' => Some("ta"),
        'ち' | 'チ' => Some("tchi"),
        'つ' | 'ツ' => Some("tsou"),
        'て' | 'テ' => Some("te"),
        'と' | 'ト' => Some("to"),
        'な' | 'ナ' => Some("na"),
        'に' | 'ニ' => Some("ni"),
        'ぬ' | 'ヌ' => Some("nou"),
        'ね' | 'ネ' => Some("ne"),
        'の' | 'ノ' => Some("no"),
        'は' | 'ハ' => Some("ha"),
        'ひ' | 'ヒ' => Some("hi"),
        'ふ' | 'フ' => Some("fou"),
        'へ' | 'ヘ' => Some("he"),
        'ほ' | 'ホ' => Some("ho"),
        'ま' | 'マ' => Some("ma"),
        'み' | 'ミ' => Some("mi"),
        'む' | 'ム' => Some("mou"),
        'め' | 'メ' => Some("me"),
        'も' | 'モ' => Some("mo"),
        'や' | 'ヤ' => Some("ya"),
        'ゆ' | 'ユ' => Some("you"),
        'よ' | 'ヨ' => Some("yo"),
        'ら' | 'ラ' => Some("ra"),
        'り' | 'リ' => Some("ri"),
        'る' | 'ル' => Some("rou"),
        'れ' | 'レ' => Some("re"),
        'ろ' | 'ロ' => Some("ro"),
        'わ' | 'ワ' => Some("wa"),
        'を' | 'ヲ' => Some("wo"),
        'ん' | 'ン' => Some("n"),
        'が' | 'ガ' => Some("ga"),
        'ぎ' | 'ギ' => Some("gi"),
        'ぐ' | 'グ' => Some("gou"),
        'げ' | 'ゲ' => Some("ge"),
        'ご' | 'ゴ' => Some("go"),
        'ざ' | 'ザ' => Some("za"),
        'じ' | 'ジ' => Some("ji"),
        'ず' | 'ズ' => Some("zou"),
        'ぜ' | 'ゼ' => Some("ze"),
        'ぞ' | 'ゾ' => Some("zo"),
        'だ' | 'ダ' => Some("da"),
        'ぢ' | 'ヂ' => Some("dji"),
        'づ' | 'ヅ' => Some("dzou"),
        'で' | 'デ' => Some("de"),
        'ど' | 'ド' => Some("do"),
        'ば' | 'バ' => Some("ba"),
        'び' | 'ビ' => Some("bi"),
        'ぶ' | 'ブ' => Some("bou"),
        'べ' | 'ベ' => Some("be"),
        'ぼ' | 'ボ' => Some("bo"),
        'ぱ' | 'パ' => Some("pa"),
        'ぴ' | 'ピ' => Some("pi"),
        'ぷ' | 'プ' => Some("pou"),
        'ぺ' | 'ペ' => Some("pe"),
        'ぽ' | 'ポ' => Some("po"),
        _ => None,
    }
}

/// Nettoie le texte Markdown/HTML et convertit les symboles en texte parlé naturel
pub fn sanitize_for_tts(text: &str) -> String {
    // Normalisation préalable des caractères typographiques français et Unicode
    let normalized = text
        .replace('\0', " ")
        .replace(['’', '‘', 'ʼ', 'ʻ'], "'")
        .replace(['«', '»', '“', '”', '"'], " ")
        .replace('…', "...")
        .replace(['—', '–'], ", ")
        .replace('œ', "oe")
        .replace('Œ', "Oe")
        .replace('æ', "ae")
        .replace('Æ', "Ae");

    let mut cleaned = String::new();
    let mut in_code_block = false;

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            continue;
        }
        cleaned.push_str(line);
        cleaned.push(' ');
    }

    let chars: Vec<char> = cleaned.chars().collect();
    let mut result = String::with_capacity(cleaned.len());
    let mut i = 0;
    let mut in_xml_tag = false;

    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            in_xml_tag = true;
            i += 1;
            continue;
        }
        if in_xml_tag {
            if c == '>' {
                in_xml_tag = false;
            }
            i += 1;
            continue;
        }
        // Traitement de la macro [link="url"]label[/link] -> on conserve le label et on saute les balises
        if c == '[' && i + 2 < chars.len() && chars[i + 1] == '/' {
            let rem: String = chars[i..std::cmp::min(i + 10, chars.len())].iter().collect();
            if rem.to_ascii_lowercase().starts_with("[/link") {
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i < chars.len() && chars[i] == ']' {
                    i += 1;
                }
                result.push(' ');
                continue;
            }
        }
        if c == '[' && i + 5 < chars.len() {
            let prefix: String = chars[i..i + 5].iter().collect();
            if prefix.eq_ignore_ascii_case("[link") && (chars[i + 5] == '=' || chars[i + 5] == ' ' || chars[i + 5] == ']') {
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i < chars.len() && chars[i] == ']' {
                    i += 1;
                }
                result.push(' ');
                continue;
            }
        }
        // Traitement des liens Markdown [texte](url) -> on conserve le texte et on saute l'url
        if c == ']' && i + 1 < chars.len() && chars[i + 1] == '(' {
            i += 2;
            while i < chars.len() && chars[i] != ')' {
                i += 1;
            }
            result.push(' ');
            i += 1;
            continue;
        }
        // Détection et suppression des URLs brutes
        if (c == 'h' || c == 'H') && i + 6 < chars.len() {
            let end = (i + 8).min(chars.len());
            let slice: String = chars[i..end].iter().collect();
            if slice.eq_ignore_ascii_case("https://") || slice.to_lowercase().starts_with("http://") {
                while i < chars.len() && !chars[i].is_whitespace() && chars[i] != ')' && chars[i] != ']' && chars[i] != '>' {
                    i += 1;
                }
                continue;
            }
        }
        // Remplacement des emojis et symboles graphiques non prononçables par un espace
        if ('\u{1F000}'..='\u{1FAFF}').contains(&c)
            || ('\u{2600}'..='\u{27BF}').contains(&c)
            || ('\u{2300}'..='\u{23FF}').contains(&c)
            || ('\u{2B50}'..='\u{2B55}').contains(&c)
            || ('\u{FE00}'..='\u{FE0F}').contains(&c)
        {
            result.push(' ');
            i += 1;
            continue;
        }
        // Translittération phonétique des alphabets non latins (cyrillique, grec)
        if let Some(equiv) = transliterate_non_latin(c) {
            result.push_str(equiv);
            i += 1;
            continue;
        }
        match c {
            '*' | '#' | '`' | '_' | '~' | '{' | '}' | '[' | ']' | '(' | ')' | '|' | '\\' | '^' | '@' => result.push(' '),
            '&' => result.push_str(" et "),
            '%' => result.push_str(" pour cent "),
            '€' => result.push_str(" euros "),
            '$' => result.push_str(" dollars "),
            '+' => result.push_str(" plus "),
            '=' => result.push_str(" égal "),
            '°' => result.push_str(" degrés "),
            '>' | '<' | '/' => result.push(' '),
            _ if c != '\0' && !c.is_control() => result.push(c),
            _ => {}
        }
        i += 1;
    }
    result.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// Découpe un texte nettoyé en phrases ou segments naturels pour une synthèse fluide et préemptible
pub fn split_into_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = 0;

    const ABBREVIATIONS: &[&str] = &[
        "m", "mr", "mme", "mlle", "dr", "pr", "prof", "ex", "etc", "vs", "av", "apr", "st", "ste",
    ];

    while i < len {
        let c = chars[i];
        current.push(c);

        let is_cjk_ender = c == '。' || c == '！' || c == '？' || c == '；';
        let is_sentence_ender = c == '.' || c == '!' || c == '?' || c == ';' || c == ':' || is_cjk_ender;
        if is_sentence_ender {
            // Vérification si c'est un point décimal (ex: 3.5 ou 1.0)
            let is_decimal = c == '.'
                && i > 0
                && chars[i - 1].is_ascii_digit()
                && i + 1 < len
                && chars[i + 1].is_ascii_digit();

            // Vérification si c'est un point ou deux-points après un numéro d'index (ex: "1.", "1 :", "2.", "2 :")
            let is_index_prefix = (c == ':' || c == '.')
                && !current.trim_end_matches([':', '.', ' ']).trim().is_empty()
                && current.trim_end_matches([':', '.', ' ']).trim().split_whitespace().last()
                    .map_or(false, |w| w.chars().all(|ch| ch.is_ascii_digit()));

            // Vérification si c'est une abréviation
            let is_abbreviation = if c == '.' {
                let last_word = current
                    .trim_end_matches('.')
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .to_lowercase();
                ABBREVIATIONS.contains(&last_word.as_str())
            } else {
                false
            };

            let next_is_space_or_end = i + 1 >= len || chars[i + 1].is_whitespace() || is_cjk_ender;

            if !is_decimal && !is_index_prefix && !is_abbreviation && next_is_space_or_end {
                while i + 1 < len && (chars[i + 1] == '.' || chars[i + 1] == '!' || chars[i + 1] == '?') {
                    i += 1;
                    current.push(chars[i]);
                }
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    sentences.push(trimmed.to_string());
                }
                current.clear();
            }
        } else if c == '\n' {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                sentences.push(trimmed.to_string());
            }
            current.clear();
        } else if current.len() >= 180 && (c == ',' || c == '—' || c == '-') && i + 1 < len && chars[i + 1].is_whitespace() {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                sentences.push(trimmed.to_string());
            }
            current.clear();
        }
        i += 1;
    }

    let remainder = current.trim();
    if !remainder.is_empty() {
        sentences.push(remainder.to_string());
    }

    sentences
        .into_iter()
        .map(|s| {
            s.trim_matches(|ch: char| ch == ' ' || ch == '\t')
                .to_string()
        })
        .filter(|s| s.chars().any(|c| c.is_alphanumeric()))
        .collect()
}

#[cfg(windows)]
unsafe fn token_matches_attributes(
    token: &windows::Win32::Media::Speech::ISpObjectToken,
    attrs: windows::core::PCWSTR,
) -> bool {
    let mut matches = windows::Win32::Foundation::BOOL(0);
    token.MatchesAttributes(attrs, &mut matches).is_ok() && matches.as_bool()
}

#[cfg(windows)]
unsafe fn find_and_apply_voice(
    voice: &windows::Win32::Media::Speech::ISpVoice,
    profile: VoiceGender,
) {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, SpObjectTokenCategory,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    extern "system" {
        fn CoTaskMemFree(pv: *const std::ffi::c_void);
    }

    let (preferred_names, is_female, target_lang): (&[&str], bool, &str) = match profile {
        VoiceGender::Denise => (&["denise", "hortense", "julie"], true, "fr"),
        VoiceGender::Henri => (&["henri", "paul", "claude"], false, "fr"),
        VoiceGender::Hortense => (&["hortense", "denise", "julie"], true, "fr"),
        VoiceGender::Paul => (&["paul", "henri", "claude"], false, "fr"),
        VoiceGender::Sylvie => (&["sylvie", "harmonie", "denise"], true, "fr"),
        VoiceGender::Jean => (&["jean", "mathieu", "henri", "paul"], false, "fr"),
        VoiceGender::Chinese => (&["huihui", "yaoyao", "kangkang", "xiaoxiao", "hanhan"], true, "zh"),
        VoiceGender::Russian => (&["irina", "pavel", "ekaterina"], true, "ru"),
        VoiceGender::Japanese => (&["haruka", "ayumi", "ichiro", "sayaka"], true, "ja"),
        VoiceGender::Clone => {
            let is_male = std::env::var("VOICE_CLONE_GENDER")
                .ok()
                .or_else(|| read_env_var_from_file(".env", "VOICE_CLONE_GENDER"))
                .map_or(false, |g| g.trim().eq_ignore_ascii_case("male") || g.trim().eq_ignore_ascii_case("homme"));
            if is_male {
                (&["henri", "paul", "claude"], false, "fr")
            } else {
                (&["denise", "hortense", "julie"], true, "fr")
            }
        }
    };

    // Recherche dans les voix modernes OneCore (où se trouvent Denise & Henri)
    // puis dans les voix Desktop SAPI classiques (Hortense & Paul)
    let category_paths = [
        w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices"),
        w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices"),
    ];

    let mut fallback_gender_token: Option<ISpObjectToken> = None;
    let mut fallback_french_token: Option<ISpObjectToken> = None;

    for &cat_path in &category_paths {
        let category: Result<ISpObjectTokenCategory, _> =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL);
        let Ok(category) = category else { continue };

        if category.SetId(cat_path, BOOL(0)).is_err() {
            continue;
        }

        let Ok(enum_tokens) = category.EnumTokens(PCWSTR::null(), PCWSTR::null()) else {
            continue;
        };

        let mut count = 0u32;
        if enum_tokens.GetCount(&mut count).is_err() {
            continue;
        };

        for i in 0..count {
            let Ok(token) = enum_tokens.Item(i) else { continue };

            let id_str = if let Ok(id) = token.GetId() {
                if !id.0.is_null() {
                    let mut len = 0;
                    while *id.0.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(id.0, len);
                    let s = String::from_utf16_lossy(slice);
                    CoTaskMemFree(id.0 as _);
                    s
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            let id_lower = id_str.to_lowercase();

            let lang_match = match target_lang {
                "zh" => token_matches_attributes(&token, w!("Language=804"))
                    || token_matches_attributes(&token, w!("Language=404"))
                    || id_lower.contains("zh-cn")
                    || id_lower.contains("zh-tw")
                    || id_lower.contains("chinese"),
                "ru" => token_matches_attributes(&token, w!("Language=419"))
                    || id_lower.contains("ru-ru")
                    || id_lower.contains("russian"),
                "ja" => token_matches_attributes(&token, w!("Language=411"))
                    || id_lower.contains("ja-jp")
                    || id_lower.contains("japanese"),
                _ => token_matches_attributes(&token, w!("Language=40c"))
                    || token_matches_attributes(&token, w!("Language=c0c"))
                    || id_lower.contains("fr-fr")
                    || id_lower.contains("frfr")
                    || id_lower.contains("fr-ca")
                    || id_lower.contains("frca")
                    || id_lower.contains("_40c")
                    || id_lower.contains("-40c"),
            };

            if !lang_match {
                continue;
            }

            // 1. Recherche par nom prioritaire (Denise / Henri, etc.)
            for &pref in preferred_names {
                if id_lower.contains(pref) {
                    if voice.SetVoice(&token).is_ok() {
                        let display = id_str.rsplit('\\').next().unwrap_or(&id_str);
                        println!("[TTS] Voix '{}' (correspondance: {pref}) sélectionnée.", display);
                        return;
                    }
                }
            }

            // Enregistrement des tokens de repli
            let matches_gender = if is_female {
                token_matches_attributes(&token, w!("Gender=Female"))
                    || id_lower.contains("female")
            } else {
                token_matches_attributes(&token, w!("Gender=Male"))
                    || id_lower.contains("male")
            };

            if matches_gender && fallback_gender_token.is_none() {
                fallback_gender_token = Some(token.clone());
            } else if fallback_french_token.is_none() {
                fallback_french_token = Some(token.clone());
            }
        }
    }

    // 2. Repli sur une voix française du genre demandé
    if let Some(token) = fallback_gender_token {
        if voice.SetVoice(&token).is_ok() {
            println!("[TTS] Voix de repli appliquée par genre ({:?}).", profile);
            return;
        }
    }

    // 3. Repli sur n'importe quelle voix française disponible
    if let Some(token) = fallback_french_token {
        if voice.SetVoice(&token).is_ok() {
            println!("[TTS] Voix de repli française appliquée.");
            return;
        }
    }

    // 4. Ultime repli universel Windows : n'importe quelle voix installée sur le système
    for &cat_path in &category_paths {
        let category: Result<ISpObjectTokenCategory, _> =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL);
        let Ok(category) = category else { continue };
        if category.SetId(cat_path, BOOL(0)).is_err() {
            continue;
        }
        let Ok(enum_tokens) = category.EnumTokens(PCWSTR::null(), PCWSTR::null()) else {
            continue;
        };
        let mut count = 0u32;
        if enum_tokens.GetCount(&mut count).is_err() || count == 0 {
            continue;
        }
        for i in 0..count {
            let Ok(token) = enum_tokens.Item(i) else { continue };
            if voice.SetVoice(&token).is_ok() {
                let id_str = if let Ok(id) = token.GetId() {
                    if !id.0.is_null() {
                        let mut len = 0;
                        while *id.0.add(len) != 0 {
                            len += 1;
                        }
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(id.0, len));
                        CoTaskMemFree(id.0 as _);
                        s
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                let display = id_str.rsplit('\\').next().unwrap_or(&id_str);
                println!("[TTS SAPI] Ultime repli universel : voix système active '{display}' sélectionnée.");
                return;
            }
        }
    }

    println!("[TTS SAPI] Aucune voix spécifique trouvée, conservation du paramètre système par défaut.");
}

/// Calcule le niveau d'ouverture labiale et de dynamique audio à partir des visèmes/phonèmes SAPI
fn calculate_viseme_audio_level(viseme_id: i32, phoneme_id: u32, elapsed_secs: f32, current_level: f32) -> f32 {
    // Les visèmes SAPI vont de 0 (silence) à 21 (formes de bouche distinctes)
    let target = match viseme_id {
        0 => {
            if phoneme_id > 0 {
                0.15
            } else {
                0.0
            }
        }
        // Voyelles très ouvertes (ah, aa, ae)
        1 | 2 | 11 | 12 => 0.85 + 0.15 * (elapsed_secs * 28.0).sin().abs(),
        // Voyelles intermédiaires (eh, ao, ih)
        3 | 4 | 5 | 6 => 0.65 + 0.18 * (elapsed_secs * 24.0).sin().abs(),
        // Voyelles arrondies ou fermées (uw, er, y)
        7 | 8 | 9 | 10 => 0.45 + 0.15 * (elapsed_secs * 22.0).cos().abs(),
        // Consonnes labiales (m, b, p) -> bouche fermée
        15 | 21 => 0.22,
        // Consonnes dentales et fricatives (f, v, th, s, z, ch, sh)
        13 | 14 | 16 | 17 | 18 => 0.40 + 0.12 * (elapsed_secs * 30.0).sin().abs(),
        // Consonnes palatales et gutturales (k, g, n, l, r)
        19 | 20 => 0.50 + 0.15 * (elapsed_secs * 25.0).cos().abs(),
        _ => {
            let p = phoneme_id as f32;
            (0.35 + 0.35 * (p * 0.19 + elapsed_secs * 20.0).sin().abs()).clamp(0.15, 0.90)
        }
    };

    // Filtrage récursif exponentiel : attaque rapide (0.45) et relâchement doux (0.25)
    if target > current_level {
        current_level + (target - current_level) * 0.45
    } else {
        current_level + (target - current_level) * 0.25
    }
}

/// Calcule la durée de pause prosodique optimale à la fin d'une phrase
fn punctuation_pause_duration(sentence: &str) -> Duration {
    let s = sentence.trim_end();
    if s.ends_with('.') || s.ends_with('!') || s.ends_with('?') {
        Duration::from_millis(80)
    } else if s.ends_with(';') || s.ends_with(':') || s.ends_with('—') {
        Duration::from_millis(40)
    } else if s.ends_with(',') {
        Duration::from_millis(20)
    } else {
        Duration::from_millis(5)
    }
}

/// Décodeur WAV natif léger (PCM 16 bits ou Float 32 bits)
pub fn decode_wav_to_samples(bytes: &[u8]) -> Option<(Vec<f32>, u32)> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut cursor = 12;
    let mut audio_format: u16 = 1;
    let mut channels: u16 = 1;
    let mut sample_rate: u32 = 24000;
    let mut bits_per_sample: u16 = 16;
    let mut data_offset = 0;
    let mut data_len = 0;

    while cursor + 8 <= bytes.len() {
        let chunk_id = &bytes[cursor..cursor + 4];
        let chunk_size = u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().ok()?) as usize;
        cursor += 8;

        if chunk_id == b"fmt " && chunk_size >= 16 && cursor + chunk_size <= bytes.len() {
            audio_format = u16::from_le_bytes(bytes[cursor..cursor + 2].try_into().ok()?);
            channels = u16::from_le_bytes(bytes[cursor + 2..cursor + 4].try_into().ok()?);
            sample_rate = u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().ok()?);
            bits_per_sample = u16::from_le_bytes(bytes[cursor + 14..cursor + 16].try_into().ok()?);
        } else if chunk_id == b"data" {
            data_offset = cursor;
            data_len = chunk_size.min(bytes.len().saturating_sub(cursor));
            break;
        }
        cursor += chunk_size;
    }

    if data_offset == 0 || data_len == 0 {
        return None;
    }

    let payload = &bytes[data_offset..data_offset + data_len];
    let ch = channels.max(1) as usize;
    let mut samples = Vec::new();

    if audio_format == 1 && bits_per_sample == 16 {
        for frame in payload.chunks_exact(2 * ch) {
            let mut sum = 0.0f32;
            for c in 0..ch {
                let sample_i16 = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
                sum += sample_i16 as f32 / 32768.0;
            }
            samples.push(sum / ch as f32);
        }
    } else if audio_format == 3 && bits_per_sample == 32 {
        for frame in payload.chunks_exact(4 * ch) {
            let mut sum = 0.0f32;
            for c in 0..ch {
                let sample_f32 = f32::from_le_bytes([frame[c * 4], frame[c * 4 + 1], frame[c * 4 + 2], frame[c * 4 + 3]]);
                sum += sample_f32;
            }
            samples.push(sum / ch as f32);
        }
    } else {
        return None;
    }

    Some((samples, sample_rate))
}

/// Normalise le gain des échantillons audio en supprimant l'offset continu et en montant la crête à `target_peak`
pub fn normalize_audio_samples(samples: &mut [f32], target_peak: f32) {
    if samples.is_empty() {
        return;
    }
    let mean: f32 = samples.iter().sum::<f32>() / samples.len() as f32;
    for s in samples.iter_mut() {
        *s -= mean;
    }
    let max_peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    if max_peak > 0.001 {
        let gain = (target_peak / max_peak).min(12.0); // Jusqu'à +21 dB de boost automatique
        for s in samples.iter_mut() {
            *s = (*s * gain).clamp(-1.0, 1.0);
        }
    }
}

/// Retourne le genre configuré pour la voix clonée ("female" ou "male")
pub fn get_voice_clone_gender() -> String {
    std::env::var("VOICE_CLONE_GENDER")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "VOICE_CLONE_GENDER"))
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s == "male" || s == "female" || s == "homme" || s == "femme")
        .map(|s| if s == "male" || s == "homme" { "male".to_string() } else { "female".to_string() })
        .unwrap_or_else(|| "female".to_string())
}

/// Encode une séquence d'échantillons audio normalisés [-1.0, 1.0] en flux binaire WAV PCM 16-bit mono
pub fn encode_samples_to_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let num_channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * (num_channels as u32) * (bits_per_sample as u32 / 8);
    let block_align = num_channels * (bits_per_sample / 8);
    let data_size = (samples.len() * 2) as u32;
    let chunk_size = 36 + data_size;

    let mut buf = Vec::with_capacity(44 + data_size as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&chunk_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");

    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&num_channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&bits_per_sample.to_le_bytes());

    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_size.to_le_bytes());

    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let s_i16 = (clamped * 32767.0).round() as i16;
        buf.extend_from_slice(&s_i16.to_le_bytes());
    }
    buf
}

/// Sauvegarde les échantillons audio dans un fichier WAV PCM 16-bit mono
pub fn save_wav_file(path: &std::path::Path, samples: &[f32], sample_rate: u32) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut norm = samples.to_vec();
    normalize_audio_samples(&mut norm, 0.92);
    let bytes = encode_samples_to_wav(&norm, sample_rate);
    std::fs::write(path, bytes)
}

/// Ajoute des échantillons audio à la fin d'un fichier WAV existant (avec 350 ms de silence de séparation).
/// Crée le fichier s'il n'existe pas encore.
pub fn append_wav_file(path: &std::path::Path, new_samples: &[f32], sample_rate: u32) -> std::io::Result<(usize, f32)> {
    let mut all_samples = Vec::new();
    if path.is_file() {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some((existing_samples, existing_rate)) = decode_wav_to_samples(&bytes) {
                if existing_rate == sample_rate {
                    all_samples = existing_samples;
                    let silence_len = (sample_rate as f32 * 0.35) as usize;
                    all_samples.extend(std::iter::repeat(0.0f32).take(silence_len));
                }
            }
        }
    }
    all_samples.extend_from_slice(new_samples);
    normalize_audio_samples(&mut all_samples, 0.92);
    let total_count = all_samples.len();
    let total_dur = total_count as f32 / sample_rate as f32;
    save_wav_file(path, &all_samples, sample_rate)?;
    Ok((total_count, total_dur))
}

/// Retourne la durée en secondes d'un fichier WAV s'il existe
pub fn get_wav_duration_secs(path: &std::path::Path) -> Option<f32> {
    if !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (samples, rate) = decode_wav_to_samples(&bytes)?;
    if rate > 0 { Some(samples.len() as f32 / rate as f32) } else { None }
}

/// Vérifie qu'un dossier espeak-ng-data contient des tables phonétiques complètes et non corrompues
fn is_valid_espeak_dir(p: &Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    let phontab = p.join("phontab");
    let phonindex = p.join("phonindex");
    let phondata = p.join("phondata");
    let intonations = p.join("intonations");
    let fr_dict = p.join("fr_dict");
    let voices = p.join("voices");

    let basic_tables = phontab.is_file() && phontab.metadata().map_or(false, |m| m.len() > 10_000)
        && phonindex.is_file() && phonindex.metadata().map_or(false, |m| m.len() > 200)
        && phondata.is_file() && phondata.metadata().map_or(false, |m| m.len() > 100_000)
        && intonations.is_file() && intonations.metadata().map_or(false, |m| m.len() > 500);

    if !basic_tables {
        return false;
    }

    let has_voices = voices.is_dir() && std::fs::read_dir(&voices).map_or(false, |mut it| it.next().is_some());
    let has_dict = fr_dict.is_file() || p.join("en_dict").is_file() || std::fs::read_dir(p).map_or(false, |entries| {
        entries.flatten().any(|e| e.file_name().to_string_lossy().ends_with("_dict"))
    });

    has_voices && has_dict
}

/// Recherche récursivement le dossier valide 'espeak-ng-data' (avec tables phonétiques valides)
pub fn find_espeak_ng_data(base_dir: &Path) -> Option<PathBuf> {
    // 1. Vérification directe
    if is_valid_espeak_dir(base_dir) {
        return Some(base_dir.to_path_buf());
    }
    let direct = base_dir.join("espeak-ng-data");
    if is_valid_espeak_dir(&direct) {
        return Some(direct);
    }

    // 2. Recherche dans le dossier parent et partage des données entre genres
    if let Some(parent) = base_dir.parent() {
        if is_valid_espeak_dir(parent) {
            return Some(parent.to_path_buf());
        }
        let p_direct = parent.join("espeak-ng-data");
        if is_valid_espeak_dir(&p_direct) {
            return Some(p_direct);
        }
        for sibling_name in &["female", "male", "ru", "zh", "ja"] {
            let sib_dir = parent.join(sibling_name).join("espeak-ng-data");
            if is_valid_espeak_dir(&sib_dir) {
                return Some(sib_dir);
            }
            if let Ok(entries) = std::fs::read_dir(parent.join(sibling_name)) {
                for entry in entries.flatten() {
                    let sub = entry.path().join("espeak-ng-data");
                    if is_valid_espeak_dir(&sub) {
                        return Some(sub);
                    }
                }
            }
        }
    }
    let fallback = Path::new("models").join("voice-clone").join("espeak-ng-data");
    if is_valid_espeak_dir(&fallback) {
        return Some(fallback);
    }

    // 3. Recherche récursive dans les sous-répertoires (jusqu'à 3 niveaux)
    fn scan_recursive(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth > 3 {
            return None;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if fname == "espeak-ng-data" && is_valid_espeak_dir(&p) {
                        return Some(p);
                    }
                    if is_valid_espeak_dir(&p) {
                        return Some(p);
                    }
                    if let Some(found) = scan_recursive(&p, depth + 1) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    scan_recursive(base_dir, 0)
}

/// Recherche récursivement les fichiers du modèle de synthèse vocale (ONNX, tokens, espeak data)
pub fn find_voice_clone_files(base_dir: &Path) -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    let mut model = None;
    let mut tokens = None;
    let scan_dir = |dir: &Path, m: &mut Option<PathBuf>, t: &mut Option<PathBuf>| {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                    let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                    if ext.eq_ignore_ascii_case("onnx") && m.is_none() {
                        *m = Some(p.clone());
                    } else if (fname == "tokens.txt" || (fname.ends_with(".txt") && fname.contains("token"))) && t.is_none() {
                        *t = Some(p.clone());
                    }
                }
            }
        }
    };

    scan_dir(base_dir, &mut model, &mut tokens);

    // Inspection des sous-répertoires si un fichier modèle manque
    if model.is_none() || tokens.is_none() {
        if let Ok(entries) = std::fs::read_dir(base_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    scan_dir(&p, &mut model, &mut tokens);
                    if model.is_some() && tokens.is_some() {
                        break;
                    }
                }
            }
        }
    }

    let data = find_espeak_ng_data(base_dir);
    (model, tokens, data)
}

pub fn ensure_voice_clone_model(model_dir: &Path) -> Result<(), String> {
    let gender = get_voice_clone_gender();
    ensure_voice_clone_model_for_gender(model_dir, &gender)
}

/// Télécharge et extrait automatiquement le modèle de voix clonée pour le genre spécifié ("female" ou "male")
pub fn ensure_voice_clone_model_for_gender(model_dir: &Path, gender: &str) -> Result<(), String> {
    let (model, tokens, data) = find_voice_clone_files(model_dir);
    if model.is_some() && tokens.is_some() && data.is_some() {
        return Ok(());
    }

    let _ = std::fs::create_dir_all(model_dir);
    let is_male = gender.eq_ignore_ascii_case("male") || gender.eq_ignore_ascii_case("homme");
    let is_ru = gender == "ru" || gender == "russian" || gender == "russe";
    let is_zh = gender == "zh" || gender == "chinese" || gender == "chinois";
    let is_ja = gender == "ja" || gender == "japanese" || gender == "japonais";

    let lang_display = if is_ru {
        "russe (Irina)"
    } else if is_zh {
        "chinois (Huayan)"
    } else if is_ja {
        "japonais"
    } else if is_male {
        "homme (Tom)"
    } else {
        "femme (Siwis)"
    };
    println!(
        "[TTS Native] Modèle local ({lang_display}) manquant dans '{}' : initialisation du téléchargement...",
        model_dir.display()
    );

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Runtime Tokio: {e}"))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("Client HTTP: {e}"))?;

    let custom_url = std::env::var("VOICE_CLONE_DOWNLOAD_URL")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "VOICE_CLONE_DOWNLOAD_URL"));

    let candidate_urls: Vec<String> = if let Some(u) = custom_url {
        vec![u]
    } else if is_ru {
        vec![
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-ru_RU-irina-medium.tar.bz2".to_string(),
            "https://huggingface.co/csukuangfj/vits-piper-ru_RU-irina-medium/resolve/main/vits-piper-ru_RU-irina-medium.tar.bz2".to_string(),
        ]
    } else if is_zh {
        vec![
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-zh_CN-huayan-medium.tar.bz2".to_string(),
            "https://huggingface.co/csukuangfj/vits-piper-zh_CN-huayan-medium/resolve/main/vits-piper-zh_CN-huayan-medium.tar.bz2".to_string(),
        ]
    } else if is_ja {
        vec![
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-ja_JP-*-medium.tar.bz2".to_string(),
        ]
    } else if is_male {
        vec![
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-fr_FR-tom-medium.tar.bz2".to_string(),
            "https://huggingface.co/csukuangfj/vits-piper-fr_FR-tom-medium/resolve/main/vits-piper-fr_FR-tom-medium.tar.bz2".to_string(),
        ]
    } else {
        vec![
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-fr_FR-siwis-medium.tar.bz2".to_string(),
            "https://huggingface.co/csukuangfj/vits-piper-fr_FR-siwis-medium/resolve/main/vits-piper-fr_FR-siwis-medium.tar.bz2".to_string(),
        ]
    };

    let download_target = model_dir.join("model_archive.tar.bz2");
    let mut downloaded = false;

    for url in &candidate_urls {
        println!("[TTS Clone] Téléchargement de l'archive modèle depuis : {url} ...");
        let res = rt.block_on(async {
            let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("Statut HTTP {}", resp.status()));
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            Ok::<_, String>(bytes)
        });

        match res {
            Ok(bytes) => {
                if bytes.is_empty() {
                    eprintln!("[TTS Clone] Réponse vide reçue ({url})");
                    continue;
                }
                if let Err(e) = std::fs::write(&download_target, &bytes) {
                    eprintln!("[TTS Clone] Erreur d'écriture de l'archive : {e}");
                    continue;
                }
                println!(
                    "[TTS Clone] Archive reçue ({:.1} Mo). Extraction en cours...",
                    bytes.len() as f32 / (1024.0 * 1024.0)
                );

                let ok = std::process::Command::new("tar")
                    .args([
                        "-xf",
                        download_target.to_str().unwrap_or_default(),
                        "-C",
                        model_dir.to_str().unwrap_or_default(),
                    ])
                    .status()
                    .map_or(false, |s| s.success());

                let _ = std::fs::remove_file(&download_target);

                if ok {
                    println!("[TTS Clone] Modèle extrait avec succès.");
                    downloaded = true;
                    break;
                } else {
                    eprintln!("[TTS Clone] Commande 'tar' non disponible ou extraction échouée. Repli sur téléchargement unitaire.");
                }
            }
            Err(e) => {
                eprintln!("[TTS Clone] Échec du téléchargement ({url}) : {e}");
            }
        }
    }

    // Repli : téléchargement direct des fichiers individuels ONNX et tokens si tar a échoué
    let (model, tokens, _) = find_voice_clone_files(model_dir);
    if model.is_some() && tokens.is_some() {
        return Ok(());
    }

    if !downloaded {
        println!("[TTS Clone] Téléchargement direct des fichiers séparés (model.onnx + tokens.txt + configuration JSON)...");
        let (onnx_url, tokens_url, json_url) = if is_ru {
            ("https://huggingface.co/csukuangfj/vits-piper-ru_RU-irina-medium/resolve/main/ru_RU-irina-medium.onnx",
             "https://huggingface.co/csukuangfj/vits-piper-ru_RU-irina-medium/resolve/main/tokens.txt",
             Some("https://huggingface.co/csukuangfj/vits-piper-ru_RU-irina-medium/resolve/main/ru_RU-irina-medium.onnx.json"))
        } else if is_zh {
            ("https://huggingface.co/csukuangfj/vits-piper-zh_CN-huayan-medium/resolve/main/zh_CN-huayan-medium.onnx",
             "https://huggingface.co/csukuangfj/vits-piper-zh_CN-huayan-medium/resolve/main/tokens.txt",
             Some("https://huggingface.co/csukuangfj/vits-piper-zh_CN-huayan-medium/resolve/main/zh_CN-huayan-medium.onnx.json"))
        } else if is_male {
            ("https://huggingface.co/csukuangfj/vits-piper-fr_FR-tom-medium/resolve/main/fr_FR-tom-medium.onnx",
             "https://huggingface.co/csukuangfj/vits-piper-fr_FR-tom-medium/resolve/main/tokens.txt",
             Some("https://huggingface.co/csukuangfj/vits-piper-fr_FR-tom-medium/resolve/main/fr_FR-tom-medium.onnx.json"))
        } else {
            ("https://huggingface.co/csukuangfj/vits-piper-fr_FR-siwis-medium/resolve/main/fr_FR-siwis-medium.onnx",
             "https://huggingface.co/csukuangfj/vits-piper-fr_FR-siwis-medium/resolve/main/tokens.txt",
             Some("https://huggingface.co/csukuangfj/vits-piper-fr_FR-siwis-medium/resolve/main/fr_FR-siwis-medium.onnx.json"))
        };

        let dest_onnx = model_dir.join("model.onnx");
        let dest_tokens = model_dir.join("tokens.txt");
        let dest_json = model_dir.join("model.onnx.json");

        let dl = |u: &str, d: &Path| -> Result<(), String> {
            rt.block_on(async {
                let resp = client.get(u).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("Statut HTTP {}", resp.status()));
                }
                let b = resp.bytes().await.map_err(|e| e.to_string())?;
                std::fs::write(d, b).map_err(|e| e.to_string())?;
                Ok(())
            })
        };

        dl(onnx_url, &dest_onnx)?;
        dl(tokens_url, &dest_tokens)?;
        if let Some(j_url) = json_url {
            let _ = dl(j_url, &dest_json);
            if is_male {
                let _ = dl(j_url, &model_dir.join("fr_FR-tom-medium.onnx.json"));
            }
        }
        println!("[TTS Clone] Fichiers model.onnx, tokens.txt et configuration JSON téléchargés avec succès.");
    }

    // Nettoie un éventuel dossier espeak-ng-data incomplet (sans dossier voices)
    let direct_espeak = model_dir.join("espeak-ng-data");
    if direct_espeak.exists() && !is_valid_espeak_dir(&direct_espeak) {
        eprintln!("[TTS Clone] Suppression de l'ancien dossier espeak-ng-data incomplet...");
        let _ = std::fs::remove_dir_all(&direct_espeak);
    }

    // Téléchargement et extraction de l'archive officielle complète espeak-ng-data.zip
    if find_espeak_ng_data(model_dir).is_none() {
        println!("[TTS Clone] Données espeak-ng-data complètes manquantes : téléchargement de espeak-ng-data.zip...");
        let zip_path = model_dir.join("espeak-ng-data.zip");
        let zip_urls = [
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/espeak-ng-data.zip",
            "https://huggingface.co/csukuangfj/espeak-ng-data/resolve/main/espeak-ng-data.zip",
        ];

        let mut zip_ok = false;
        for z_url in &zip_urls {
            let dl = rt.block_on(async {
                let resp = client.get(*z_url).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("Statut HTTP {}", resp.status()));
                }
                let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
                if bytes.len() < 1_000_000 {
                    return Err("Fichier zip trop petit".to_string());
                }
                std::fs::write(&zip_path, bytes).map_err(|e| e.to_string())?;
                Ok::<(), String>(())
            });
            if dl.is_ok() {
                zip_ok = true;
                break;
            }
        }

        if zip_ok && zip_path.is_file() {
            println!("[TTS Clone] Extraction complète de espeak-ng-data.zip...");
            #[cfg(windows)]
            let unzipped = {
                let ps_cmd = format!(
                    "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                    zip_path.display(),
                    model_dir.display()
                );
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                    .status()
                    .map_or(false, |s| s.success())
                    || std::process::Command::new("tar")
                        .args(["-xf", zip_path.to_str().unwrap_or_default(), "-C", model_dir.to_str().unwrap_or_default()])
                        .status()
                        .map_or(false, |s| s.success())
            };
            #[cfg(not(windows))]
            let unzipped = std::process::Command::new("unzip")
                .args(["-q", "-o", zip_path.to_str().unwrap_or_default(), "-d", model_dir.to_str().unwrap_or_default()])
                .status()
                .map_or(false, |s| s.success());

            let _ = std::fs::remove_file(&zip_path);
            if unzipped {
                println!("[TTS Clone] Tables espeak-ng-data et voix extraites avec succès.");
            } else {
                eprintln!("[TTS Clone] Échec extraction espeak-ng-data.zip.");
            }
        }
    }

    Ok(())
}

/// Backend de clonage vocal 100% Rust / Natif (sans Python)
pub struct NativeVoiceCloneBackend {
    player: AudioPlayer,
    reference_wav_path: Option<String>,
    gender: String,
    model_dir: PathBuf,
    #[cfg(feature = "sherpa")]
    tts_engine: Option<sherpa_rs::tts::VitsTts>,
    #[cfg(feature = "sherpa")]
    alt_tts_engine: Option<(String, sherpa_rs::tts::VitsTts)>,
}

fn to_clean_path_for_c(path: &Path) -> String {
    let p = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    let s = p.to_string_lossy().replace(r"\\?\", "").to_string();
    #[cfg(windows)]
    {
        s.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        s
    }
}

impl NativeVoiceCloneBackend {
    #[cfg(feature = "sherpa")]
    fn create_engine(model_dir: &Path) -> Option<sherpa_rs::tts::VitsTts> {
        use sherpa_rs::tts::{VitsTts, VitsTtsConfig};

        println!("[TTS Clone] Inspection des fichiers du modèle Sherpa dans {:?}...", model_dir);
        let (resolved_model, resolved_tokens, resolved_data) = find_voice_clone_files(model_dir);
        if let (Some(model_path), Some(tokens_path)) = (resolved_model, resolved_tokens) {
            let model_str = to_clean_path_for_c(&model_path);
            let tokens_str = to_clean_path_for_c(&tokens_path);

            let lexicon_cand = model_path.parent().map(|p| p.join("lexicon.txt")).filter(|p| p.is_file());
            let lexicon_str = lexicon_cand.as_ref().map(|p| to_clean_path_for_c(p)).unwrap_or_default();

            let model_name = model_path.to_string_lossy().to_lowercase();
            let is_piper = model_name.contains("piper") || model_name.contains("siwis") || model_name.ends_with(".onnx");

            // Pour un modèle Piper, le dossier espeak-ng-data valide est strictement requis
            if is_piper {
                match resolved_data.as_ref() {
                    Some(d) if is_valid_espeak_dir(d) => {},
                    _ => {
                        eprintln!("[TTS Clone] ATTENTION : Dossier 'espeak-ng-data' manquant ou incomplet dans {:?}.", model_dir);
                        eprintln!("[TTS Clone] Initialisation Sherpa annulée pour empêcher l'assertion CRT _osfile(fh) & FOPEN.");
                        return None;
                    }
                }
            }

            if let Some(ref data_p) = resolved_data {
                let clean_data = to_clean_path_for_c(data_p);
                std::env::set_var("ESPEAK_DATA_PATH", &clean_data);
            }

            let data_dir_str = resolved_data
                .map(|d| to_clean_path_for_c(&d))
                .unwrap_or_default();

            println!("[TTS Clone] Initialisation de Sherpa VitsTts avec model={}, data_dir={}...", model_str, data_dir_str);
            let config = VitsTtsConfig {
                model: model_str,
                lexicon: lexicon_str,
                tokens: tokens_str,
                data_dir: data_dir_str,
                length_scale: 1.0,
                ..Default::default()
            };

            let engine_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                VitsTts::new(config)
            }));
            match engine_res {
                Ok(engine) => {
                    println!("[TTS Clone] Moteur vocal natif Sherpa initialisé avec succès !");
                    Some(engine)
                }
                Err(err) => {
                    eprintln!("[TTS Clone] Échec lors de l'initialisation de VitsTts : {:?}", err);
                    None
                }
            }
        } else {
            eprintln!("[TTS Clone] Fichiers modèles (model.onnx ou tokens.txt) introuvables.");
            None
        }
    }

    pub fn new() -> Option<Self> {
        let gender = get_voice_clone_gender();
        Self::new_with_gender(&gender)
    }

    pub fn new_with_gender(gender: &str) -> Option<Self> {
        let player = match AudioPlayer::new_with_ducking(true) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[TTS Native] AudioPlayer indisponible : {e}");
                return None;
            }
        };
        let clean_gender = match gender.to_lowercase().as_str() {
            "ru" | "russian" | "russe" => "ru".to_string(),
            "zh" | "chinese" | "chinois" => "zh".to_string(),
            "ja" | "japanese" | "japonais" => "ja".to_string(),
            g if g.eq_ignore_ascii_case("male") || g.eq_ignore_ascii_case("homme") => "male".to_string(),
            _ => "female".to_string(),
        };
        let model_dir = PathBuf::from("models").join("voice-clone").join(&clean_gender);

        // Ne pas bloquer le démarrage : initialiser le moteur uniquement si les fichiers sont déjà présents
        #[cfg(feature = "sherpa")]
        let tts_engine = if crate::local_llm::is_avx_supported() {
            Self::create_engine(&model_dir)
        } else {
            None
        };
        #[cfg(not(feature = "sherpa"))]
        let tts_engine = None;

        let reference_wav_path = std::env::var("VOICE_REFERENCE_WAV")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_REFERENCE_WAV"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                for cand in &["models/voice_reference.wav", "speaker.wav", "models/speaker.wav", "voice.wav"] {
                    if std::path::Path::new(cand).exists() {
                        return Some(cand.to_string());
                    }
                }
                None
            });

        Some(Self {
            player,
            reference_wav_path,
            gender: clean_gender,
            model_dir,
            #[cfg(feature = "sherpa")]
            tts_engine,
            #[cfg(feature = "sherpa")]
            alt_tts_engine: None,
        })
    }

    pub fn set_gender_str(&mut self, gender: &str) {
        let clean = match gender.to_lowercase().as_str() {
            "ru" | "russian" | "russe" => "ru".to_string(),
            "zh" | "chinese" | "chinois" => "zh".to_string(),
            "ja" | "japanese" | "japonais" => "ja".to_string(),
            g if g.eq_ignore_ascii_case("male") || g.eq_ignore_ascii_case("homme") => "male".to_string(),
            _ => "female".to_string(),
        };
        if self.gender != clean {
            self.gender = clean;
            self.model_dir = PathBuf::from("models").join("voice-clone").join(&self.gender);
            #[cfg(feature = "sherpa")]
            {
                self.tts_engine = Self::create_engine(&self.model_dir);
                self.alt_tts_engine = None;
            }
        }
    }

    #[cfg(feature = "sherpa")]
    fn run_sherpa_synthesis(
        engine: &mut sherpa_rs::tts::VitsTts,
        text: &str,
        gender_label: &str,
    ) -> Result<(Vec<f32>, u32), String> {
        let sid = std::env::var("VOICE_SPEAKER_ID")
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(0);
        let speed = std::env::var("VOICE_SPEED")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .unwrap_or(1.0);

        println!("[TTS Native] Synthèse Piper VITS ({}) pour : \"{}\"", gender_label, text);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            engine.create(text, sid, speed)
        }));

        match res {
            Ok(Ok(audio)) => {
                let mut samples = audio.samples;
                for s in samples.iter_mut() {
                    if !s.is_finite() {
                        *s = 0.0;
                    }
                }
                let max_peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
                if samples.is_empty() || max_peak < 0.0001 {
                    eprintln!(
                        "[TTS Native] Échec : audio généré vide ou inaudible ({}) (échantillons: {}, amplitude crête: {:.6}) pour : \"{}\"",
                        gender_label, samples.len(), max_peak, text
                    );
                    return Err(format!(
                        "Échantillons audio vides ou inaudibles (nb: {}, max: {:.6})",
                        samples.len(), max_peak
                    ));
                }
                Ok((samples, audio.sample_rate as u32))
            }
            Ok(Err(e)) => {
                eprintln!("[TTS Native] Erreur synthèse Sherpa Vits ({}) : {e}", gender_label);
                Err(format!("Erreur synthèse Sherpa Vits ({gender_label}) : {e}"))
            }
            Err(panic_payload) => {
                eprintln!("[TTS Native] Panic intercepté dans Sherpa Vits ({}) : {:?}", gender_label, panic_payload);
                Err("Panic dans Sherpa Vits".to_string())
            }
        }
    }

    pub fn synthesize(&mut self, text: &str) -> Result<(Vec<f32>, u32), String> {
        let clean = text.trim().replace('\0', "");
        if clean.is_empty() || !clean.chars().any(|c| c.is_alphanumeric()) {
            return Err("Texte vide ou sans caractère prononçable".to_string());
        }

        #[cfg(feature = "sherpa")]
        {
            if !crate::local_llm::is_avx_supported() {
                return Err("Processeur sans support AVX : Sherpa-ONNX neutralisé pour prévenir tout crash".to_string());
            }
            if self.tts_engine.is_none() {
                let _ = ensure_voice_clone_model_for_gender(&self.model_dir, &self.gender);
                self.tts_engine = Self::create_engine(&self.model_dir);
            }
            if self.tts_engine.is_none() {
                let _ = ensure_voice_clone_model(&self.model_dir);
                self.tts_engine = Self::create_engine(&self.model_dir);
            }

            // 1. Synthèse avec le moteur principal configuré
            let primary_res = if let Some(ref mut engine) = self.tts_engine {
                Self::run_sherpa_synthesis(engine, &clean, &self.gender)
            } else {
                Err(format!("Moteur Piper VITS ({}) non initialisé", self.gender))
            };

            match primary_res {
                Ok(result) => return Ok(result),
                Err(primary_err) => {
                    eprintln!(
                        "[TTS Native] Voix principale Piper ({}) en échec : {primary_err}",
                        self.gender
                    );
                    if primary_err.contains("Panic") {
                        self.tts_engine = None;
                    }

                    // 2. Repli local voix alternative (Piper) : si female échoue -> male, ou inversement
                    let alt_gender = match self.gender.as_str() {
                        "female" => "male",
                        "male" => "female",
                        _ => "",
                    };

                    if !alt_gender.is_empty() {
                        let alt_dir = PathBuf::from("models").join("voice-clone").join(alt_gender);
                        let (alt_model, alt_tokens, alt_data) = find_voice_clone_files(&alt_dir);
                        if alt_model.is_some() && alt_tokens.is_some() && alt_data.is_some() {
                            if self.alt_tts_engine.as_ref().map_or(true, |(g, _)| g != alt_gender) {
                                println!("[TTS Native] Initialisation du moteur alternatif Piper ({alt_gender})...");
                                if let Some(eng) = Self::create_engine(&alt_dir) {
                                    self.alt_tts_engine = Some((alt_gender.to_string(), eng));
                                }
                            }

                            if let Some((ref g, ref mut alt_eng)) = self.alt_tts_engine {
                                println!("[TTS Native] Tentative de repli Piper sur voix alternative ({g})...");
                                match Self::run_sherpa_synthesis(alt_eng, &clean, g) {
                                    Ok(res) => {
                                        println!("[TTS Native] Succès du repli voix alternative Piper ({g}) !");
                                        return Ok(res);
                                    }
                                    Err(alt_err) => {
                                        eprintln!("[TTS Native] Échec également avec la voix alternative Piper ({g}) : {alt_err}");
                                        if alt_err.contains("Panic") {
                                            self.alt_tts_engine = None;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Err(primary_err);
                }
            }
        }
    }

    pub fn stop(&self) {
        self.player.stop();
        crate::ui::release_audio_duck_immediate();
    }

    pub fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> Result<bool, String> {
        if let Ok(mut next_cmd) = rx.try_recv() {
            while let Ok(more) = rx.try_recv() {
                match more {
                    TtsCommand::SetGender(_) => {}
                    TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                    TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                    TtsCommand::Enqueue(t) => {
                        match &mut next_cmd {
                            TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                s.push(' ');
                                s.push_str(&t);
                            }
                            _ => next_cmd = TtsCommand::Enqueue(t),
                        }
                    }
                }
            }
            match next_cmd {
                TtsCommand::SetGender(_) => {}
                TtsCommand::Stop => {
                    self.player.stop();
                    set_tts_audio_level(0.0);
                    *pending_cmd = None;
                    return Ok(true);
                }
                TtsCommand::Speak(next_text) => {
                    self.player.stop();
                    set_tts_audio_level(0.0);
                    *pending_cmd = Some(TtsCommand::Speak(next_text));
                    return Ok(true);
                }
                TtsCommand::Enqueue(next_text) => {
                    let clean = sanitize_for_tts(&next_text);
                    for s in split_into_sentences(&clean) {
                        sentence_queue.push_back(s);
                    }
                }
            }
        }

        crate::ui::request_audio_duck();
        let start_synth = Instant::now();
        let (samples, rate) = self.synthesize(sentence)?;
        if samples.is_empty() {
            crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
            return Err("Aucun échantillon audio à jouer".to_string());
        }
        let dur = samples.len() as f32 / rate as f32;
        println!(
            "[TTS Native] Synthèse prête en {} ms -> lecture audio ({:.2}s, {} éch à {} Hz) : \"{}\"",
            start_synth.elapsed().as_millis(), dur, samples.len(), rate, sentence
        );
        self.player.play_samples(samples, rate);

        // Attente active sécurisée de l'injection des échantillons dans le flux
        let wait_start = Instant::now();
        while !self.player.is_playing() && wait_start.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(5));
        }

        while self.player.is_playing() {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as f32 * 0.015;
            let sim_level = (0.35 + 0.35 * (t * 1.8).sin().abs()).clamp(0.15, 0.85);
            set_tts_audio_level(sim_level);

            std::thread::sleep(Duration::from_millis(15));

            if let Ok(mut next_cmd) = rx.try_recv() {
                while let Ok(more) = rx.try_recv() {
                    match more {
                        TtsCommand::SetGender(_) => {}
                        TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                        TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                        TtsCommand::Enqueue(t) => {
                            match &mut next_cmd {
                                TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                    s.push(' ');
                                    s.push_str(&t);
                                }
                                _ => next_cmd = TtsCommand::Enqueue(t),
                            }
                        }
                    }
                }
                match next_cmd {
                    TtsCommand::SetGender(_) => {}
                    TtsCommand::Stop => {
                        self.player.stop();
                        set_tts_audio_level(0.0);
                        *pending_cmd = None;
                        return Ok(true);
                    }
                    TtsCommand::Speak(next_text) => {
                        self.player.stop();
                        set_tts_audio_level(0.0);
                        *pending_cmd = Some(TtsCommand::Speak(next_text));
                        return Ok(true);
                    }
                    TtsCommand::Enqueue(next_text) => {
                        let clean = sanitize_for_tts(&next_text);
                        for s in split_into_sentences(&clean) {
                            sentence_queue.push_back(s);
                        }
                    }
                }
            }

            // Pipelining ultra-basse latence : dès qu'il reste moins de 7000 échantillons (~300ms),
            // on anticipe la synthèse du segment suivant sans attendre l'extinction complète du son
            if !sentence_queue.is_empty() && self.player.remaining_samples() <= 7000 {
                return Ok(false);
            }
        }

        if sentence_queue.is_empty() {
            std::thread::sleep(Duration::from_millis(30));
            set_tts_audio_level(0.0);
            crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
        }
        Ok(false)
    }
}

/// Backend TTS pour modèle de clonage vocal (XTTS-v2 / F5-TTS / Kokoro / Piper)
pub struct HttpVoiceCloneBackend {
    endpoint: String,
    speaker_wav: Option<String>,
    player: AudioPlayer,
    client: reqwest::Client,
    rt: tokio::runtime::Runtime,
}

impl HttpVoiceCloneBackend {
    pub fn new() -> Option<Self> {
        let player = AudioPlayer::new_with_ducking(true).ok()?;
        let endpoint = std::env::var("VOICE_CLONE_URL")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_CLONE_URL"))
            .or_else(|| std::env::var("TTS_CLONE_URL").ok())
            .or_else(|| read_env_var_from_file(".env", "TTS_CLONE_URL"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;

        let speaker_wav = std::env::var("VOICE_REFERENCE_WAV")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_REFERENCE_WAV"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                for cand in &["models/voice_reference.wav", "speaker.wav", "models/speaker.wav", "voice.wav"] {
                    if std::path::Path::new(cand).exists() {
                        return Some(cand.to_string());
                    }
                }
                None
            })
            .map(|p| {
                let path = std::path::Path::new(&p);
                if path.is_relative() {
                    if let Ok(cwd) = std::env::current_dir() {
                        return cwd.join(path).to_string_lossy().to_string();
                    }
                }
                p
            });

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()
            .ok()?;

        println!("[TTS Clone] Moteur vocal cloné configuré sur '{}' (échantillon: {:?})", endpoint, speaker_wav);

        Some(Self {
            endpoint,
            speaker_wav,
            player,
            client,
            rt,
        })
    }

    pub fn synthesize(&self, text: &str) -> Result<(Vec<f32>, u32), String> {

        let cur_speaker_wav = std::env::var("VOICE_REFERENCE_WAV")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_REFERENCE_WAV"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                for cand in &["models/voice_reference.wav", "speaker.wav", "models/speaker.wav", "voice.wav"] {
                    if std::path::Path::new(cand).exists() {
                        return Some(cand.to_string());
                    }
                }
                None
            })
            .map(|p| {
                let path = std::path::Path::new(&p);
                if path.is_relative() {
                    if let Ok(cwd) = std::env::current_dir() {
                        return cwd.join(path).to_string_lossy().to_string();
                    }
                }
                p
            })
            .or_else(|| self.speaker_wav.clone());

        let ref_text = std::env::var("VOICE_REFERENCE_TEXT")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_REFERENCE_TEXT"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let is_clone_male = std::env::var("VOICE_CLONE_GENDER")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "VOICE_CLONE_GENDER"))
            .map_or(false, |g| g.trim().eq_ignore_ascii_case("male") || g.trim().eq_ignore_ascii_case("homme"));
        let gender_str = if is_clone_male { "male" } else { "female" };

        let mut body = serde_json::json!({
            "text": text,
            "language": "fr",
            "gender": gender_str,
            "speaker_wav": cur_speaker_wav,
            "reference_wav": cur_speaker_wav,
            "ref_audio": cur_speaker_wav,
            "reference_audio": cur_speaker_wav,
            "temperature": 0.65,
            "repetition_penalty": 2.0,
            "speed": 1.0,
        });

        if let Some(ref rt) = ref_text {
            body["speaker_text"] = serde_json::json!(rt);
            body["reference_text"] = serde_json::json!(rt);
            body["prompt_text"] = serde_json::json!(rt);
            body["ref_text"] = serde_json::json!(rt);
        }

        let endpoint = self.endpoint.clone();
        let client = self.client.clone();

        let bytes = self.rt.block_on(async {
            let res = client.post(&endpoint)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Connexion serveur TTS impossible: {e}"))?;

            if !res.status().is_success() {
                return Err(format!("Erreur HTTP TTS: {}", res.status()));
            }

            res.bytes().await.map_err(|e| format!("Lecture réponse audio: {e}"))
        })?;

        if let Some((mut samples, rate)) = decode_wav_to_samples(&bytes) {
            normalize_audio_samples(&mut samples, 0.92);
            let max_amp = samples.iter().fold(0.0f32, |acc, &x| acc.max(x.abs()));
            if samples.is_empty() || max_amp < 0.0001 {
                return Err(format!("Audio serveur de clonage vide ou inaudible (crête: {:.6})", max_amp));
            }
            Ok((samples, rate))
        } else {
            Err("Échec décodage WAV de la voix clonée".to_string())
        }
    }

    pub fn stop(&self) {
        self.player.stop();
        crate::ui::release_audio_duck_immediate();
    }

    pub fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> Result<bool, String> {
        if let Ok(mut next_cmd) = rx.try_recv() {
            while let Ok(more) = rx.try_recv() {
                match more {
                    TtsCommand::SetGender(_) => {}
                    TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                    TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                    TtsCommand::Enqueue(t) => {
                        match &mut next_cmd {
                            TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                s.push(' ');
                                s.push_str(&t);
                            }
                            _ => next_cmd = TtsCommand::Enqueue(t),
                        }
                    }
                }
            }
            match next_cmd {
                TtsCommand::SetGender(_) => {}
                TtsCommand::Stop => {
                    self.player.stop();
                    set_tts_audio_level(0.0);
                    *pending_cmd = None;
                    return Ok(true);
                }
                TtsCommand::Speak(next_text) => {
                    self.player.stop();
                    set_tts_audio_level(0.0);
                    *pending_cmd = Some(TtsCommand::Speak(next_text));
                    return Ok(true);
                }
                TtsCommand::Enqueue(next_text) => {
                    let clean = sanitize_for_tts(&next_text);
                    for s in split_into_sentences(&clean) {
                        sentence_queue.push_back(s);
                    }
                }
            }
        }

        crate::ui::request_audio_duck();
        let (samples, rate) = self.synthesize(sentence)?;
        self.player.play_samples(samples, rate);

        let wait_start = Instant::now();
        while !self.player.is_playing() && wait_start.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(5));
        }

        while self.player.is_playing() {
            std::thread::sleep(Duration::from_millis(20));

            if let Ok(mut next_cmd) = rx.try_recv() {
                while let Ok(more) = rx.try_recv() {
                    match more {
                        TtsCommand::SetGender(_) => {}
                        TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                        TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                        TtsCommand::Enqueue(t) => {
                            match &mut next_cmd {
                                TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                    s.push(' ');
                                    s.push_str(&t);
                                }
                                _ => next_cmd = TtsCommand::Enqueue(t),
                            }
                        }
                    }
                }
                match next_cmd {
                    TtsCommand::SetGender(_) => {}
                    TtsCommand::Stop => {
                        self.player.stop();
                        set_tts_audio_level(0.0);
                        *pending_cmd = None;
                        return Ok(true);
                    }
                    TtsCommand::Speak(next_text) => {
                        self.player.stop();
                        set_tts_audio_level(0.0);
                        *pending_cmd = Some(TtsCommand::Speak(next_text));
                        return Ok(true);
                    }
                    TtsCommand::Enqueue(next_text) => {
                        let clean = sanitize_for_tts(&next_text);
                        for s in split_into_sentences(&clean) {
                            sentence_queue.push_back(s);
                        }
                    }
                }
            }

            if !sentence_queue.is_empty() && self.player.remaining_samples() <= 7000 {
                return Ok(false);
            }
        }

        if sentence_queue.is_empty() {
            std::thread::sleep(Duration::from_millis(30));
            set_tts_audio_level(0.0);
            crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
        }
        Ok(false)
    }
}

pub struct CompositeTtsBackend {
    current_gender: VoiceGender,
    clone_backend: Option<HttpVoiceCloneBackend>,
    native_clone_backend: Option<NativeVoiceCloneBackend>,
    #[cfg(windows)]
    system_backend: Option<SapiBackend>,
    #[cfg(not(windows))]
    system_backend: Option<UnixTtsBackend>,
}

trait SystemTtsBackend {
    fn set_gender(&mut self, gender: VoiceGender);
    fn stop(&mut self);
    fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> bool; // renvoie true si interrompu
}

#[cfg(windows)]
struct SapiBackend {
    voice: windows::Win32::Media::Speech::ISpVoice,
    current_gender: VoiceGender,
    base_flags: u32,
}

#[cfg(windows)]
impl SapiBackend {
    fn new(initial_voice: VoiceGender) -> Option<Self> {
        use windows::Win32::Media::Speech::{SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let voice: Result<windows::Win32::Media::Speech::ISpVoice, _> = CoCreateInstance(&SpVoice, None, CLSCTX_ALL);
            let Ok(voice) = voice else {
                eprintln!("[TTS] Impossible d'initialiser le synthétiseur vocal Windows.");
                return None;
            };

            find_and_apply_voice(&voice, initial_voice);
            let _ = voice.SetVolume(100);
            let _ = voice.SetRate(1);
            let base_flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;

            Some(Self {
                voice,
                current_gender: initial_voice,
                base_flags,
            })
        }
    }
}

#[cfg(windows)]
impl SystemTtsBackend for SapiBackend {
    fn set_gender(&mut self, gender: VoiceGender) {
        self.current_gender = gender;
        unsafe {
            find_and_apply_voice(&self.voice, self.current_gender);
        }
    }

    fn stop(&mut self) {
        use windows::core::PCWSTR;
        unsafe {
            let _ = self.voice.Speak(PCWSTR::null(), self.base_flags, None);
        }
        set_tts_audio_level(0.0);
        crate::ui::release_audio_duck_immediate();
    }

    fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> bool {
        use windows::core::PCWSTR;
        use windows::Win32::Media::Speech::SPVOICESTATUS;

        if let Ok(mut next_cmd) = rx.try_recv() {
            while let Ok(more) = rx.try_recv() {
                match more {
                    TtsCommand::SetGender(g) => self.set_gender(g),
                    TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                    TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                    TtsCommand::Enqueue(t) => {
                        match &mut next_cmd {
                            TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                s.push(' ');
                                s.push_str(&t);
                            }
                            _ => next_cmd = TtsCommand::Enqueue(t),
                        }
                    }
                }
            }
            match next_cmd {
                TtsCommand::SetGender(new_gender) => {
                    self.set_gender(new_gender);
                }
                TtsCommand::Stop => {
                    self.stop();
                    *pending_cmd = None;
                    return true;
                }
                TtsCommand::Speak(next_text) => {
                    self.stop();
                    *pending_cmd = Some(TtsCommand::Speak(next_text));
                    return true;
                }
                TtsCommand::Enqueue(next_text) => {
                    let clean = sanitize_for_tts(&next_text);
                    for s in split_into_sentences(&clean) {
                        sentence_queue.push_back(s);
                    }
                }
            }
        }

        crate::ui::request_audio_duck();
        let active_wide_buf: Vec<u16> = sentence.encode_utf16().chain(std::iter::once(0)).collect();

        unsafe {
            let mut speak_res = self.voice.Speak(PCWSTR(active_wide_buf.as_ptr()), self.base_flags, None);
            if speak_res.is_err() {
                // Découplage de la contention audio : si un earcon ou son spatialisé utilise
                // temporairement le périphérique audio, retenter après de brèves micro-pauses
                // au lieu d'avorter silencieusement la phrase.
                for _ in 0..6 {
                    std::thread::sleep(Duration::from_millis(30));
                    speak_res = self.voice.Speak(PCWSTR(active_wide_buf.as_ptr()), self.base_flags, None);
                    if speak_res.is_ok() {
                        break;
                    }
                }
            }
            if let Err(ref e) = speak_res {
                eprintln!("[TTS SAPI] Erreur lancement synthèse vocale SAPI (code: {:?}): {:?}", e.code(), sentence);
                return false;
            }

            let mut init_status = SPVOICESTATUS::default();
            let target_stream = if self.voice.GetStatus(&mut init_status, std::ptr::null_mut()).is_ok() {
                init_status.ulLastStreamQueued
            } else {
                0
            };

            let start_wait = Instant::now();
            let mut has_started = false;
            let mut smoothed_level = 0.0f32;
            const STARTUP_TIMEOUT: Duration = Duration::from_millis(3000);

            loop {
                std::thread::sleep(Duration::from_millis(15));

                if let Ok(mut next_cmd) = rx.try_recv() {
                    while let Ok(more) = rx.try_recv() {
                        match more {
                            TtsCommand::SetGender(g) => self.set_gender(g),
                            TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                            TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                            TtsCommand::Enqueue(t) => {
                                match &mut next_cmd {
                                    TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                        s.push(' ');
                                        s.push_str(&t);
                                    }
                                    _ => next_cmd = TtsCommand::Enqueue(t),
                                }
                            }
                        }
                    }
                    match next_cmd {
                        TtsCommand::SetGender(new_gender) => {
                            self.set_gender(new_gender);
                        }
                        TtsCommand::Stop => {
                            let _ = self.voice.Speak(PCWSTR::null(), self.base_flags, None);
                            set_tts_audio_level(0.0);
                            *pending_cmd = None;
                            return true;
                        }
                        TtsCommand::Speak(next_text) => {
                            let _ = self.voice.Speak(PCWSTR::null(), self.base_flags, None);
                            set_tts_audio_level(0.0);
                            *pending_cmd = Some(TtsCommand::Speak(next_text));
                            return true;
                        }
                        TtsCommand::Enqueue(next_text) => {
                            let clean = sanitize_for_tts(&next_text);
                            for s in split_into_sentences(&clean) {
                                sentence_queue.push_back(s);
                            }
                        }
                    }
                }

                let mut status = SPVOICESTATUS::default();
                if self.voice.GetStatus(&mut status, std::ptr::null_mut()).is_ok() {
                    if status.ulCurrentStream == target_stream {
                        if status.dwRunningState == 2 {
                            has_started = true;
                            let elapsed = start_wait.elapsed().as_secs_f32();
                            smoothed_level = calculate_viseme_audio_level(
                                status.VisemeId.0,
                                status.PhonemeId as u32,
                                elapsed,
                                smoothed_level,
                            );
                            set_tts_audio_level(smoothed_level);
                        } else if has_started {
                            set_tts_audio_level(0.0);
                            break;
                        } else if start_wait.elapsed() > STARTUP_TIMEOUT {
                            eprintln!("[TTS SAPI] Timeout en attente de flux audio : \"{}\"", sentence);
                            set_tts_audio_level(0.0);
                            break;
                        }
                    } else if status.ulCurrentStream > target_stream {
                        set_tts_audio_level(0.0);
                        break;
                    } else if start_wait.elapsed() > STARTUP_TIMEOUT {
                        set_tts_audio_level(0.0);
                        break;
                    } else {
                        set_tts_audio_level(0.0);
                    }
                } else {
                    set_tts_audio_level(0.0);
                    break;
                }
            }
        }
        crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
        false
    }
}

#[cfg(not(windows))]
struct UnixTtsBackend {
    current_gender: VoiceGender,
}

#[cfg(not(windows))]
impl UnixTtsBackend {
    fn new(initial_voice: VoiceGender) -> Option<Self> {
        Some(Self {
            current_gender: initial_voice,
        })
    }
}

#[cfg(not(windows))]
impl SystemTtsBackend for UnixTtsBackend {
    fn set_gender(&mut self, gender: VoiceGender) {
        self.current_gender = gender;
    }

    fn stop(&mut self) {
        set_tts_audio_level(0.0);
        crate::ui::release_audio_duck_immediate();
    }

    fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> bool {
        if let Ok(mut next_cmd) = rx.try_recv() {
            while let Ok(more) = rx.try_recv() {
                match more {
                    TtsCommand::SetGender(g) => self.set_gender(g),
                    TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                    TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                    TtsCommand::Enqueue(t) => {
                        match &mut next_cmd {
                            TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                s.push(' ');
                                s.push_str(&t);
                            }
                            _ => next_cmd = TtsCommand::Enqueue(t),
                        }
                    }
                }
            }
            match next_cmd {
                TtsCommand::SetGender(new_gender) => {
                    self.set_gender(new_gender);
                }
                TtsCommand::Stop => {
                    self.stop();
                    *pending_cmd = None;
                    return true;
                }
                TtsCommand::Speak(next_text) => {
                    self.stop();
                    *pending_cmd = Some(TtsCommand::Speak(next_text));
                    return true;
                }
                TtsCommand::Enqueue(next_text) => {
                    let clean = sanitize_for_tts(&next_text);
                    for s in split_into_sentences(&clean) {
                        sentence_queue.push_back(s);
                    }
                }
            }
        }

        crate::ui::request_audio_duck();
        let is_clone_male = self.current_gender == VoiceGender::Clone && get_voice_clone_gender() == "male";

        #[cfg(target_os = "macos")]
        let mut child_proc = {
            let macos_voice = match self.current_gender {
                VoiceGender::Denise | VoiceGender::Hortense | VoiceGender::Sylvie => "Amelie",
                VoiceGender::Henri | VoiceGender::Paul | VoiceGender::Jean => "Thomas",
                VoiceGender::Chinese => "Tingting",
                VoiceGender::Russian => "Milena",
                VoiceGender::Japanese => "Kyoko",
                VoiceGender::Clone => if is_clone_male { "Thomas" } else { "Amelie" },
            };
            std::process::Command::new("say")
                .args(["-v", macos_voice, sentence])
                .spawn()
                .or_else(|_| std::process::Command::new("say").arg(sentence).spawn())
                .ok()
        };

        #[cfg(not(target_os = "macos"))]
        let mut child_proc = {
            let (spd_voice, espeak_voice) = match self.current_gender {
                VoiceGender::Denise => ("female1", "fr+f2"),
                VoiceGender::Henri => ("male1", "fr+m2"),
                VoiceGender::Hortense => ("female2", "fr+f4"),
                VoiceGender::Paul => ("male2", "fr+m1"),
                VoiceGender::Sylvie => ("female3", "fr-ca+f2"),
                VoiceGender::Jean => ("male3", "fr+m3"),
                VoiceGender::Chinese => ("female1", "zh"),
                VoiceGender::Russian => ("female1", "ru"),
                VoiceGender::Japanese => ("female1", "ja"),
                VoiceGender::Clone => if is_clone_male { ("male1", "fr+m2") } else { ("female1", "fr+f2") },
            };

            std::process::Command::new("spd-say")
                .args(["-l", "fr", "-t", spd_voice, "-w", sentence])
                .spawn()
                .or_else(|_| std::process::Command::new("espeak-ng").args(["-v", espeak_voice, sentence]).spawn())
                .or_else(|_| std::process::Command::new("espeak").args(["-v", espeak_voice, sentence]).spawn())
                .ok()
        };

        if let Some(ref mut proc) = child_proc {
            while let Ok(None) = proc.try_wait() {
                let t = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as f32 * 0.015;
                let sim_level = (0.35 + 0.35 * (t * 1.8).sin().abs()).clamp(0.15, 0.85);
                set_tts_audio_level(sim_level);
                std::thread::sleep(Duration::from_millis(25));

                if let Ok(mut next_cmd) = rx.try_recv() {
                    while let Ok(more) = rx.try_recv() {
                        match more {
                            TtsCommand::SetGender(g) => self.set_gender(g),
                            TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                            TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                            TtsCommand::Enqueue(t) => {
                                match &mut next_cmd {
                                    TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                        s.push(' ');
                                        s.push_str(&t);
                                    }
                                    _ => next_cmd = TtsCommand::Enqueue(t),
                                }
                            }
                        }
                    }
                    match next_cmd {
                        TtsCommand::SetGender(new_gender) => {
                            self.set_gender(new_gender);
                        }
                        TtsCommand::Stop => {
                            let _ = proc.kill();
                            set_tts_audio_level(0.0);
                            *pending_cmd = None;
                            return true;
                        }
                        TtsCommand::Speak(next_text) => {
                            let _ = proc.kill();
                            set_tts_audio_level(0.0);
                            *pending_cmd = Some(TtsCommand::Speak(next_text));
                            return true;
                        }
                        TtsCommand::Enqueue(next_text) => {
                            let clean = sanitize_for_tts(&next_text);
                            for s in split_into_sentences(&clean) {
                                sentence_queue.push_back(s);
                            }
                        }
                    }
                }
            }
        }

        set_tts_audio_level(0.0);
        crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
        false
    }
}

impl SystemTtsBackend for CompositeTtsBackend {
    fn set_gender(&mut self, gender: VoiceGender) {
        self.current_gender = gender;
        let target_gender = match gender {
            VoiceGender::Russian => "ru",
            VoiceGender::Chinese => "zh",
            VoiceGender::Japanese => "ja",
            VoiceGender::Henri | VoiceGender::Paul | VoiceGender::Jean => "male",
            VoiceGender::Denise | VoiceGender::Hortense | VoiceGender::Sylvie => "female",
            VoiceGender::Clone => if get_voice_clone_gender() == "male" { "male" } else { "female" },
        };

        if gender == VoiceGender::Clone && self.clone_backend.is_none() {
            self.clone_backend = HttpVoiceCloneBackend::new();
        }
        if let Some(ref mut nat) = self.native_clone_backend {
            nat.set_gender_str(target_gender);
        }
        if let Some(ref mut sys) = self.system_backend {
            sys.set_gender(gender);
        }
    }

    fn stop(&mut self) {
        if let Some(ref mut clone) = self.clone_backend {
            clone.stop();
        }
        if let Some(ref mut nat) = self.native_clone_backend {
            nat.stop();
        }
        if let Some(ref mut sys) = self.system_backend {
            sys.stop();
        }
        set_tts_audio_level(0.0);
        crate::ui::release_audio_duck_immediate();
    }

    fn speak_sentence(
        &mut self,
        sentence: &str,
        rx: &std::sync::mpsc::Receiver<TtsCommand>,
        pending_cmd: &mut Option<TtsCommand>,
        sentence_queue: &mut VecDeque<String>,
    ) -> bool {
        let backend_pref = std::env::var("TTS_BACKEND")
            .ok()
            .or_else(|| read_env_var_from_file(".env", "TTS_BACKEND"))
            .unwrap_or_default()
            .to_lowercase();

        let force_system = backend_pref == "system" || backend_pref == "sapi" || backend_pref == "say" || backend_pref == "espeak";
        let force_native = backend_pref == "clone" || backend_pref == "sherpa" || backend_pref == "piper" || backend_pref == "native" || backend_pref == "http";

        let is_multilingual = matches!(
            self.current_gender,
            VoiceGender::Russian | VoiceGender::Chinese | VoiceGender::Japanese
        );

        #[cfg(not(windows))]
        let prefer_native = !force_system;
        #[cfg(windows)]
        let prefer_native = force_native || is_multilingual || self.current_gender == VoiceGender::Clone;

        if (self.current_gender == VoiceGender::Clone || prefer_native) && !force_system {
            // 1. Essai en priorité absolue du moteur de clonage appliquant l'échantillon vocal
            if self.current_gender == VoiceGender::Clone {
                if self.clone_backend.is_none() {
                    self.clone_backend = HttpVoiceCloneBackend::new();
                }
                if let Some(ref mut clone) = self.clone_backend {
                    match clone.speak_sentence(sentence, rx, pending_cmd, sentence_queue) {
                        Ok(interrupted) => return interrupted,
                        Err(err) => {
                            eprintln!("[TTS Clone] Serveur de clonage injoignable ({err}). Repli sur le moteur local.");
                        }
                    }
                }
            }

            // 2. Moteur local natif Sherpa-ONNX / Piper VITS (pur Rust)
            let target_gender = match self.current_gender {
                VoiceGender::Russian => "ru",
                VoiceGender::Chinese => "zh",
                VoiceGender::Japanese => "ja",
                VoiceGender::Henri | VoiceGender::Paul | VoiceGender::Jean => "male",
                VoiceGender::Denise | VoiceGender::Hortense | VoiceGender::Sylvie => "female",
                VoiceGender::Clone => if get_voice_clone_gender() == "male" { "male" } else { "female" },
            };

            if self.native_clone_backend.is_none() {
                self.native_clone_backend = NativeVoiceCloneBackend::new_with_gender(target_gender);
            }
            if let Some(ref mut nat) = self.native_clone_backend {
                nat.set_gender_str(target_gender);
                match nat.speak_sentence(sentence, rx, pending_cmd, sentence_queue) {
                    Ok(interrupted) => return interrupted,
                    Err(err) => {
                        eprintln!("[TTS Native] Échec synthèse native Piper ({err}). Repli automatique sur le synthétiseur système.");
                    }
                }
            }
        }

        // 3. Repli système (SAPI sur Windows, say sur macOS, spd-say/espeak sur Linux)
        if let Some(ref mut sys) = self.system_backend {
            println!("[TTS Fallback] Synthèse vocale système pour : \"{}\"", sentence);
            sys.speak_sentence(sentence, rx, pending_cmd, sentence_queue)
        } else {
            eprintln!("[TTS Fallback] Aucun backend système disponible pour la phrase : \"{}\"", sentence);
            false
        }
    }
}

/// Lance le worker de synthèse vocale réactif
pub fn spawn_tts_worker(event_tx: StdSender<AgentEvent>, initial_voice: VoiceGender) -> StdSender<TtsCommand> {
    let (tx, rx) = channel::<TtsCommand>();
    std::thread::spawn(move || {
        let mut last_spoken_text = String::new();
        let mut last_spoken_time = Instant::now();

        loop {
            let rx_ref = &rx;
            let event_tx_ref = &event_tx;
        let mut current_gender = initial_voice;

        #[cfg(windows)]
        let system_backend = SapiBackend::new(current_gender);

        #[cfg(not(windows))]
        let system_backend = UnixTtsBackend::new(current_gender);

        let init_native_backend = false;

        let initial_gender_str = match current_gender {
            VoiceGender::Russian => "ru",
            VoiceGender::Chinese => "zh",
            VoiceGender::Japanese => "ja",
            VoiceGender::Henri | VoiceGender::Paul | VoiceGender::Jean => "male",
            VoiceGender::Denise | VoiceGender::Hortense | VoiceGender::Sylvie => "female",
            VoiceGender::Clone => if get_voice_clone_gender() == "male" { "male" } else { "female" },
        };

        let clone_backend = if current_gender == VoiceGender::Clone { HttpVoiceCloneBackend::new() } else { None };
        let native_clone_backend = if init_native_backend {
            NativeVoiceCloneBackend::new_with_gender(initial_gender_str)
        } else {
            None
        };

        let mut composite_backend = CompositeTtsBackend {
            current_gender,
            clone_backend,
            native_clone_backend,
            system_backend,
        };

        let mut pending_cmd: Option<TtsCommand> = None;

        let worker_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            loop {
            let mut cmd = if let Some(c) = pending_cmd.take() {
                c
            } else {
                match rx_ref.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                }
            };

            // Vider et fusionner immédiatement les commandes en attente
            // afin d'interrompre et remplacer sans empilement sonore lors du défilement rapide
            while let Ok(next) = rx.try_recv() {
                match next {
                    TtsCommand::SetGender(new_gender) => {
                        current_gender = new_gender;
                        composite_backend.set_gender(new_gender);
                    }
                    TtsCommand::Stop => {
                        composite_backend.stop();
                        set_tts_audio_level(0.0);
                        crate::ui::release_audio_duck_immediate();
                        cmd = TtsCommand::Stop;
                    }
                    TtsCommand::Speak(text) => {
                        composite_backend.stop();
                        set_tts_audio_level(0.0);
                        cmd = TtsCommand::Speak(text);
                    }
                    TtsCommand::Enqueue(text) => {
                        match &mut cmd {
                            TtsCommand::Speak(cur) | TtsCommand::Enqueue(cur) => {
                                cur.push(' ');
                                cur.push_str(&text);
                            }
                            TtsCommand::Stop => {
                                cmd = TtsCommand::Speak(text);
                            }
                            _ => {}
                        }
                    }
                }
            }

            match cmd {
                TtsCommand::SetGender(new_gender) => {
                    current_gender = new_gender;
                    composite_backend.set_gender(new_gender);
                }
                TtsCommand::Stop => {
                    composite_backend.stop();
                    set_tts_audio_level(0.0);
                    let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                    crate::ui::release_audio_duck_immediate();
                }
                TtsCommand::Speak(raw_text) => {
                    composite_backend.stop();
                    set_tts_audio_level(0.0);
                    if !is_narration_allowed() {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        let _ = event_tx_ref.send(AgentEvent::TtsFinished);
                        crate::ui::release_audio_duck_immediate();
                        continue;
                    }
                    let clean_text = sanitize_for_tts(&raw_text);
                    if clean_text.trim().is_empty() {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        let _ = event_tx_ref.send(AgentEvent::TtsFinished);
                        crate::ui::release_audio_duck_immediate();
                        continue;
                    }
                    if clean_text == last_spoken_text && last_spoken_time.elapsed() < Duration::from_millis(400) {
                        continue;
                    }
                    last_spoken_text = clean_text.clone();
                    last_spoken_time = Instant::now();
                    let mut sentence_queue: VecDeque<String> = split_into_sentences(&clean_text).into();
                    if sentence_queue.is_empty() {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        let _ = event_tx_ref.send(AgentEvent::TtsFinished);
                        crate::ui::release_audio_duck_immediate();
                        continue;
                    }

                    crate::ui::request_audio_duck();
                    let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Speaking));
                    let mut was_interrupted = false;

                    while let Some(sentence) = sentence_queue.pop_front() {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(sentence.clone()));
                        if composite_backend.speak_sentence(&sentence, rx_ref, &mut pending_cmd, &mut sentence_queue) {
                            was_interrupted = true;
                            break;
                        }

                        // Pause prosodique entre les phrases
                        let pause_dur = punctuation_pause_duration(&sentence);
                        let pause_start = Instant::now();
                        while pause_start.elapsed() < pause_dur {
                            std::thread::sleep(Duration::from_millis(10));
                            if let Ok(mut next_cmd) = rx_ref.try_recv() {
                                while let Ok(more) = rx_ref.try_recv() {
                                    match more {
                                        TtsCommand::SetGender(g) => {
                                            current_gender = g;
                                            composite_backend.set_gender(g);
                                        }
                                        TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                                        TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                                        TtsCommand::Enqueue(t) => {
                                            match &mut next_cmd {
                                                TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                                    s.push(' ');
                                                    s.push_str(&t);
                                                }
                                                _ => next_cmd = TtsCommand::Enqueue(t),
                                            }
                                        }
                                    }
                                }
                                match next_cmd {
                                    TtsCommand::SetGender(new_gender) => {
                                        current_gender = new_gender;
                                        composite_backend.set_gender(new_gender);
                                    }
                                    TtsCommand::Stop => {
                                        composite_backend.stop();
                                        set_tts_audio_level(0.0);
                                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                                        was_interrupted = true;
                                        break;
                                    }
                                    TtsCommand::Speak(next_text) => {
                                        composite_backend.stop();
                                        set_tts_audio_level(0.0);
                                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                                        pending_cmd = Some(TtsCommand::Speak(next_text));
                                        was_interrupted = true;
                                        break;
                                    }
                                    TtsCommand::Enqueue(next_text) => {
                                        let clean = sanitize_for_tts(&next_text);
                                        for s in split_into_sentences(&clean) {
                                            sentence_queue.push_back(s);
                                        }
                                    }
                                }
                            }
                        }
                        if was_interrupted {
                            break;
                        }
                    }

                    if !was_interrupted {
                        set_tts_audio_level(0.0);
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        let _ = event_tx_ref.send(AgentEvent::TtsFinished);
                        crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
                    } else {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        crate::ui::release_audio_duck_immediate();
                    }
                }
                TtsCommand::Enqueue(raw_text) => {
                    if !is_narration_allowed() {
                        continue;
                    }
                    let clean_text = sanitize_for_tts(&raw_text);
                    let mut sentence_queue: VecDeque<String> = split_into_sentences(&clean_text).into();
                    if sentence_queue.is_empty() {
                        continue;
                    }

                    crate::ui::request_audio_duck();
                    let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Speaking));
                    let mut was_interrupted = false;

                    while let Some(sentence) = sentence_queue.pop_front() {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(sentence.clone()));
                        if composite_backend.speak_sentence(&sentence, rx_ref, &mut pending_cmd, &mut sentence_queue) {
                            was_interrupted = true;
                            break;
                        }

                        // Pause prosodique entre les phrases
                        let pause_dur = punctuation_pause_duration(&sentence);
                        let pause_start = Instant::now();
                        while pause_start.elapsed() < pause_dur {
                            std::thread::sleep(Duration::from_millis(10));
                            if let Ok(mut next_cmd) = rx_ref.try_recv() {
                                while let Ok(more) = rx_ref.try_recv() {
                                    match more {
                                        TtsCommand::SetGender(g) => {
                                            current_gender = g;
                                            composite_backend.set_gender(g);
                                        }
                                        TtsCommand::Stop => next_cmd = TtsCommand::Stop,
                                        TtsCommand::Speak(t) => next_cmd = TtsCommand::Speak(t),
                                        TtsCommand::Enqueue(t) => {
                                            match &mut next_cmd {
                                                TtsCommand::Speak(s) | TtsCommand::Enqueue(s) => {
                                                    s.push(' ');
                                                    s.push_str(&t);
                                                }
                                                _ => next_cmd = TtsCommand::Enqueue(t),
                                            }
                                        }
                                    }
                                }
                                match next_cmd {
                                    TtsCommand::SetGender(new_gender) => {
                                        current_gender = new_gender;
                                        composite_backend.set_gender(new_gender);
                                    }
                                    TtsCommand::Stop => {
                                        composite_backend.stop();
                                        set_tts_audio_level(0.0);
                                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                                        was_interrupted = true;
                                        break;
                                    }
                                    TtsCommand::Speak(next_text) => {
                                        composite_backend.stop();
                                        set_tts_audio_level(0.0);
                                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                                        pending_cmd = Some(TtsCommand::Speak(next_text));
                                        was_interrupted = true;
                                        break;
                                    }
                                    TtsCommand::Enqueue(next_text) => {
                                        let clean = sanitize_for_tts(&next_text);
                                        for s in split_into_sentences(&clean) {
                                            sentence_queue.push_back(s);
                                        }
                                    }
                                }
                            }
                        }
                        if was_interrupted {
                            break;
                        }
                    }

                    if !was_interrupted {
                        set_tts_audio_level(0.0);
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        let _ = event_tx_ref.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        let _ = event_tx_ref.send(AgentEvent::TtsFinished);
                        crate::ui::release_audio_duck_debounced(crate::ui::AUDIO_DUCK_DEBOUNCE);
                    } else {
                        let _ = event_tx_ref.send(AgentEvent::TtsSentence(String::new()));
                        crate::ui::release_audio_duck_immediate();
                    }
                }
            }
            }
        }));

        if let Err(panic_err) = worker_res {
            eprintln!("[TTS Worker] Récupération suite à une erreur critique : {:?}", panic_err);
            set_tts_audio_level(0.0);
            let _ = event_tx.send(AgentEvent::TtsSentence(String::new()));
            crate::ui::release_audio_duck_immediate();
            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
            let _ = event_tx.send(AgentEvent::TtsFinished);
            std::thread::sleep(Duration::from_millis(100));
        } else {
            break;
        }
        }
    });

    tx
}