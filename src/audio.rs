use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::automation::IS_DICTATION_ACTIVE;
use crate::types::{AgentEvent, AgentStatus, AudioCommand};

/// Indicateur de mode assistance respiratoire (cycles ventilatoires / trachéotomie)
pub static VENTILATOR_ASSIST_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_ventilator_assist_mode() -> bool {
    VENTILATOR_ASSIST_MODE.load(Ordering::Relaxed)
        || std::env::var("VENTILATOR_ASSIST_MODE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
}

pub fn set_ventilator_assist_mode(enabled: bool) {
    VENTILATOR_ASSIST_MODE.store(enabled, Ordering::SeqCst);
    let _ = crate::fs_util::write_env_var_to_file(".env", "VENTILATOR_ASSIST_MODE", if enabled { "true" } else { "false" });
}

// ============================================================================
// 1. Rééchantillonneur audio continu (vers mono 16 kHz)
// ============================================================================

/// Détecte les bruits parasites, didascalies ou hallucinations fréquentes de Whisper sur le silence
fn is_hallucination_or_noise(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('(') && trimmed.ends_with(')'))
        || (trimmed.starts_with('*') && trimmed.ends_with('*'))
        || (trimmed.starts_with('♪') || trimmed.ends_with('♪'))
        || (trimmed.starts_with('♫') || trimmed.ends_with('♫'))
        || trimmed.chars().all(|c| !c.is_alphanumeric())
    {
        return true;
    }

    let normalized: String = trimmed
        .to_lowercase()
        .replace(['’', '‘', 'ʼ', 'ʻ', '\'', '-', '_', '.'], " ")
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ => c,
        })
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();

    let clean_str = normalized.split_whitespace().collect::<Vec<&str>>().join(" ");
    if clean_str.is_empty() {
        return true;
    }

    const EXACT_NOISE_PHRASES: &[&str] = &[
        "merci",
        "merci beaucoup",
        "merci d avoir regarde",
        "merci davoir regarde",
        "merci a tous",
        "merci davoir visionne",
        "sous titres",
        "sous titrage",
        "sous titres realises par",
        "amara org",
        "musique",
        "musique douce",
        "musique de fond",
        "applaudissements",
        "rires",
        "soupir",
        "bruit",
        "bruit de fond",
        "chuchotement",
        "silence",
        "you",
        "thank you",
        "thanks for watching",
        "subtitles",
        "transcription",
        "a bientot",
        "au revoir",
        "bye",
    ];

    EXACT_NOISE_PHRASES.iter().any(|&p| clean_str == p)
}

/// Détecte la présence d'un verbe d'action au début de la phrase pour préchauffer le routeur d'intention
pub fn detect_action_intent_prefix(text: &str) -> Option<&'static str> {
    let lower = text.trim().to_lowercase();
    let prefixes_csv = crate::intent::get_intent_keywords("system_action_prefixes");
    for raw_pfx in prefixes_csv.split(',') {
        let pfx = raw_pfx.trim();
        if !pfx.is_empty() && lower.starts_with(pfx) {
            let rest = &lower[pfx.len()..];
            if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\'') || rest.starts_with(',') {
                return Some("action_prefix");
            }
        }
    }
    if lower.starts_with("open ") || lower.starts_with("close ") || lower.starts_with("search ") {
        return Some("action_prefix");
    }
    None
}

/// Filtre biquad Butterworth passe-bas pour éliminer l'aliasing avant décimation
pub struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    s1: f32,
    s2: f32,
    enabled: bool,
}

impl BiquadFilter {
    pub fn lowpass(sample_rate: f64, cutoff_hz: f64) -> Self {
        if sample_rate <= cutoff_hz * 2.0 {
            return Self {
                b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0,
                s1: 0.0, s2: 0.0, enabled: false,
            };
        }
        let omega = 2.0 * std::f64::consts::PI * cutoff_hz / sample_rate;
        let sin_omega = omega.sin();
        let cos_omega = omega.cos();
        let q = std::f64::consts::FRAC_1_SQRT_2; // 0.7071 (Butterworth)
        let alpha = sin_omega / (2.0 * q);

        let b0 = (1.0 - cos_omega) / 2.0;
        let b1 = 1.0 - cos_omega;
        let b2 = (1.0 - cos_omega) / 2.0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_omega;
        let a2 = 1.0 - alpha;

        Self {
            b0: (b0 / a0) as f32,
            b1: (b1 / a0) as f32,
            b2: (b2 / a0) as f32,
            a1: (a1 / a0) as f32,
            a2: (a2 / a0) as f32,
            s1: 0.0,
            s2: 0.0,
            enabled: true,
        }
    }

    #[inline(always)]
    pub fn process(&mut self, input: f32) -> f32 {
        if !self.enabled {
            return input;
        }
        // Forme directe II transposée
        let out = self.b0 * input + self.s1;
        self.s1 = self.b1 * input - self.a1 * out + self.s2;
        self.s2 = self.b2 * input - self.a2 * out;
        out
    }
}

/// Rééchantillonneur anti-repliement avec filtre biquad et interpolation cubique Catmull-Rom
pub struct ContinuousResampler {
    in_rate: f64,
    out_rate: f64,
    channels: usize,
    buffer: Vec<f32>,
    phase: f64,
    filter: BiquadFilter,
}

impl ContinuousResampler {
    pub fn new(in_rate: u32, channels: u16, out_rate: u32) -> Self {
        let cutoff = (out_rate as f64 * 0.45).min(7200.0);
        let filter = BiquadFilter::lowpass(in_rate as f64, cutoff);
        Self {
            in_rate: in_rate as f64,
            out_rate: out_rate as f64,
            channels: (channels as usize).max(1),
            buffer: Vec::with_capacity(4096),
            phase: 0.0,
            filter,
        }
    }

    pub fn push_interleaved_f32(&mut self, data: &[f32]) {
        let ch = self.channels;
        for frame in data.chunks(ch) {
            let mono: f32 = frame.iter().sum::<f32>() / ch as f32;
            let filtered = self.filter.process(mono);
            self.buffer.push(filtered);
        }
    }

    pub fn drain_resampled(&mut self, out: &mut Vec<f32>) {
        if self.buffer.len() < 4 {
            return;
        }
        let step = self.in_rate / self.out_rate;
        let max_idx = self.buffer.len() - 1;
        while self.phase < (max_idx.saturating_sub(1)) as f64 {
            let idx = self.phase.floor() as usize;
            let frac = (self.phase - idx as f64) as f32;

            // Interpolation cubique Catmull-Rom (continuité C1)
            let p0 = if idx > 0 { self.buffer[idx - 1] } else { self.buffer[idx] };
            let p1 = self.buffer[idx];
            let p2 = self.buffer[(idx + 1).min(max_idx)];
            let p3 = self.buffer[(idx + 2).min(max_idx)];

            let t = frac;
            let t2 = t * t;
            let t3 = t2 * t;
            let val = 0.5 * (
                (2.0 * p1) +
                (-p0 + p2) * t +
                (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 +
                (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
            );

            out.push(val);
            self.phase += step;
        }
        let consumed = self.phase.floor() as usize;
        if consumed > 0 {
            self.buffer.drain(0..consumed);
            self.phase -= consumed as f64;
        }
    }
}

// ============================================================================
// 2. Moteur d'inférence Whisper local (whisper.cpp)
// ============================================================================

pub struct WhisperEngine {
    ctx: WhisperContext,
}

impl WhisperEngine {
    pub fn load(model_path: &Path) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let abs_path = if model_path.is_absolute() {
            model_path.to_path_buf()
        } else if let Ok(cwd) = std::env::current_dir() {
            cwd.join(model_path)
        } else {
            model_path.to_path_buf()
        };
        
        // Supprime le préfixe UNC '\\?\' non supporté par la CRT C fopen/fread
        let clean_path = abs_path.to_string_lossy().replace(r"\\?\", "");
        let path_buf = PathBuf::from(&clean_path);

        println!("[Whisper Load] Début du chargement du modèle : {:?}", clean_path);

        // Lecture intégrale du fichier en mémoire par Rust pour contourner les I/O C bas niveau (read.cpp)
        let model_bytes = match std::fs::read(&path_buf) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("[Whisper Load] ERREUR : Impossible d'ouvrir le fichier modèle en lecture : {e}");
                return Err(format!("Fichier introuvable ou inaccessible : {e}").into());
            }
        };

        let file_len = model_bytes.len();
        println!("[Whisper Load] Fichier modèle chargé en RAM (taille: {} octets / {:.1} Mo)", file_len, file_len as f64 / (1024.0 * 1024.0));
        if file_len < 40_000_000 {
            return Err(format!("Le fichier modèle Whisper est anormalement petit ({} octets)", file_len).into());
        }

        // Vérification du magic number GGML (0x67676d6c = "ggml", 0x67676d66 = "ggmf", etc.)
        if file_len >= 4 {
            let magic = &model_bytes[0..4];
            if magic != b"ggml" && magic != b"ggmf" && magic != b"ggjt" && magic != b"GGUF" {
                eprintln!("[Whisper Load] ATTENTION : Magic number inattendu dans l'en-tête : {:?} (ASCII: {:?})", magic, String::from_utf8_lossy(magic));
            } else {
                println!("[Whisper Load] En-tête GGML valide : {:?}", String::from_utf8_lossy(magic));
            }
        }

        let use_gpu = !crate::local_llm::is_compat_mode()
            && !crate::local_llm::is_legacy_or_unsupported_gpu()
            && std::env::var("WHISPER_USE_GPU")
                .map(|v| v.trim() != "0" && !v.trim().eq_ignore_ascii_case("false"))
                .unwrap_or(true);

        // 1. Tentative avec accélération GPU si demandée
        if use_gpu {
            println!("[Whisper Load] Tentative d'initialisation avec accélération GPU depuis le buffer mémoire...");
            let mut params = WhisperContextParameters::default();
            params.use_gpu(true);
            println!("[Whisper Load] Appel de WhisperContext::new_from_buffer_with_params (GPU)...");
            if let Ok(ctx) = WhisperContext::new_from_buffer_with_params(&model_bytes, params) {
                println!("[Whisper Load] Succès du chargement WhisperContext sur GPU.");
                return Ok(Self { ctx });
            }
            eprintln!("[Whisper Load] Avertissement : Échec initialisation GPU (backends/VRAM). Repli sécurisé sur CPU...");
        }

        // 2. Repli sécurisé sur CPU pour éviter tout crash de mémoire partagée
        println!("[Whisper Load] Initialisation WhisperContext en mode CPU pur...");
        let mut params = WhisperContextParameters::default();
        params.use_gpu(false);
        println!("[Whisper Load] Appel de WhisperContext::new_from_buffer_with_params (CPU)...");
        let ctx = WhisperContext::new_from_buffer_with_params(&model_bytes, params)
            .map_err(|e| format!("Erreur initialisation whisper.cpp (CPU): {e}"))?;
        println!("[Whisper Load] Modèle Whisper chargé avec succès sur CPU.");
        Ok(Self { ctx })
    }

    pub fn transcribe(&mut self, samples_16k: &[f32]) -> Result<String, String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }

        let max_abs = samples_16k.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        if max_abs < 0.012 {
            return Ok(String::new());
        }

        let mut state = self.ctx.create_state()
            .map_err(|e| format!("Erreur création état Whisper: {e}"))?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let active_locale = rust_i18n::locale();
        let lang_code = active_locale.split(['-', '_']).next().unwrap_or("fr");
        let num_threads = std::thread::available_parallelism()
            .map(|n| (n.get() as i32 * 3 / 4).clamp(4, 8))
            .unwrap_or(4);
        params.set_n_threads(num_threads);
        params.set_language(Some(lang_code));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_single_segment(true);
        params.set_no_timestamps(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        state.full(params, samples_16k)
            .map_err(|e| format!("Erreur inférence whisper.cpp: {e}"))?;

        let num_segments = state.full_n_segments();

        let mut result = String::new();
        for i in 0..num_segments {
            if let Some(segment) = state.get_segment(i) {
                result.push_str(&segment.to_string());
            }
        }

        Ok(result.trim().to_string())
    }

    pub fn transcribe_multilingual(&mut self, samples_16k: &[f32], translate: bool) -> Result<String, String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }

        let max_abs = samples_16k.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        if max_abs < 0.008 {
            return Ok(String::new());
        }

        let mut state = self.ctx.create_state()
            .map_err(|e| format!("Erreur création état Whisper: {e}"))?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        let num_threads = std::thread::available_parallelism()
            .map(|n| (n.get() as i32 * 3 / 4).clamp(4, 8))
            .unwrap_or(4);
        params.set_n_threads(num_threads);
        // "auto" active la détection automatique de n'importe quelle langue parlée
        params.set_language(Some("auto"));
        params.set_translate(translate);
        params.set_no_context(true);
        params.set_single_segment(true);
        params.set_no_timestamps(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        state.full(params, samples_16k)
            .map_err(|e| format!("Erreur inférence whisper.cpp: {e}"))?;

        let num_segments = state.full_n_segments();
        let mut result = String::new();
        for i in 0..num_segments {
            if let Some(segment) = state.get_segment(i) {
                result.push_str(&segment.to_string());
            }
        }
        Ok(result.trim().to_string())
    }
}

// ============================================================================
// 2b. Diarisation des Locuteurs (Moteur Acoustique Natif : MFCC, F0 & Formants)
// ============================================================================

pub static LIVE_SUBTITLES_TRANSLATE: AtomicBool = AtomicBool::new(false);
pub static LIVE_SUBTITLES_DIARIZATION: AtomicBool = AtomicBool::new(true);

pub fn is_live_subtitles_translate() -> bool {
    LIVE_SUBTITLES_TRANSLATE.load(Ordering::SeqCst)
}

pub fn set_live_subtitles_translate(translate: bool) {
    LIVE_SUBTITLES_TRANSLATE.store(translate, Ordering::SeqCst);
}

pub fn is_live_subtitles_diarization() -> bool {
    LIVE_SUBTITLES_DIARIZATION.load(Ordering::SeqCst)
}

pub fn set_live_subtitles_diarization(diarization: bool) {
    LIVE_SUBTITLES_DIARIZATION.store(diarization, Ordering::SeqCst);
}

#[derive(Clone, Debug)]
pub struct SpeakerProfile {
    pub id: usize, // 1..=32 ([Locuteur #timber-1]..[Locuteur #timber-32])
    pub anchor_embedding: Vec<f32>,
    pub centroid: Vec<f32>,
    pub median_f0_semitones: Option<f32>,
    pub timbre_hash: u64,
    pub sample_count: usize,
    pub last_seen: Instant,
}

#[derive(Clone, Debug)]
pub struct AcousticFeatures {
    pub embedding: Vec<f32>,
    pub median_f0_semitones: Option<f32>,
    pub timbre_hash: u64,
}

pub struct SpeakerDiarizer {
    pub profiles: Vec<SpeakerProfile>,
    pub threshold: f32,
}

impl SpeakerDiarizer {
    pub fn new() -> Self {
        Self {
            profiles: Vec::new(),
            threshold: 0.65,
        }
    }

    /// Calcule un hash 64-bit déterministe (FNV-1a) à partir des biomarqueurs fondamentaux
    fn compute_timbre_hash(
        med_f0_semi: Option<f32>,
        spectral_centroid: f32,
        glottal_slope: f32,
        formant_energies: &[f32; 5],
    ) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let f0_q = (med_f0_semi.unwrap_or(0.0) * 10.0).round() as i32;
        let sc_q = (spectral_centroid / 5.0).round() as i32;
        let gs_q = (glottal_slope * 10.0).round() as i32;
        let mut parts = [f0_q, sc_q, gs_q, 0, 0, 0, 0, 0];
        for (i, &e) in formant_energies.iter().enumerate() {
            parts[3 + i] = (e * 100.0).round() as i32;
        }
        for val in &parts {
            for b in val.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
        h
    }

    /// Transformée de Fourier Rapide (FFT) 512 points native en place (Radix-2 Cooley-Tukey)
    fn fft_512(re: &mut [f32; 512], im: &mut [f32; 512]) {
        let mut j = 0;
        for i in 0..512 {
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
            let mut m = 256;
            while m >= 1 && j >= m {
                j -= m;
                m >>= 1;
            }
            j += m;
        }

        let mut step = 2;
        while step <= 512 {
            let half = step / 2;
            let angle = -std::f32::consts::PI / half as f32;
            let (w_step_im, w_step_re) = angle.sin_cos();
            let mut i = 0;
            while i < 512 {
                let mut w_re = 1.0f32;
                let mut w_im = 0.0f32;
                for k in 0..half {
                    let u_re = re[i + k];
                    let u_im = im[i + k];
                    let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                    let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                    re[i + k] = u_re + v_re;
                    im[i + k] = u_im + v_im;
                    re[i + k + half] = u_re - v_re;
                    im[i + k + half] = u_im - v_im;
                    let next_w_re = w_re * w_step_re - w_im * w_step_im;
                    let next_w_im = w_re * w_step_im + w_im * w_step_re;
                    w_re = next_w_re;
                    w_im = next_w_im;
                }
                i += step;
            }
            step <<= 1;
        }
    }

    /// Conversion fréquence linéaire (Hz) vers l'échelle de Mel
    #[inline]
    fn hz_to_mel(hz: f32) -> f32 {
        2595.0 * (1.0 + hz / 700.0).log10()
    }

    /// Conversion Mel vers fréquence linéaire (Hz)
    #[inline]
    fn mel_to_hz(mel: f32) -> f32 {
        700.0 * (10.0f32.powf(mel / 2595.0) - 1.0)
    }

    /// Extrait la hauteur F0 (Hz) et la force de voisement avec interpolation parabolique sous-échantillon
    fn extract_pitch_and_voicing(frame: &[f32]) -> (f32, f32) {
        if frame.len() < 300 {
            return (0.0, 0.0);
        }
        // Fréquences vocales humaines de 70 Hz à 400 Hz (lags de 40 à 228 à 16 kHz)
        const MIN_LAG: usize = 40;
        const MAX_LAG: usize = 228;
        let win_len = frame.len() - MAX_LAG - 1;

        let energy0: f32 = frame[..win_len].iter().map(|&s| s * s).sum();
        if energy0 < 1e-4 {
            return (0.0, 0.0);
        }

        let mut correlations = [0.0f32; MAX_LAG + 2];
        let mut best_corr = 0.0f32;
        let mut best_lag = MIN_LAG;

        for lag in MIN_LAG..=MAX_LAG {
            let mut cross = 0.0f32;
            let mut energy_l = 0.0f32;
            for i in 0..win_len {
                let s0 = frame[i];
                let s1 = frame[i + lag];
                cross += s0 * s1;
                energy_l += s1 * s1;
            }
            let norm = (energy0 * energy_l).sqrt() + 1e-6;
            let r = (cross / norm).clamp(-1.0, 1.0);
            correlations[lag] = r;
            if r > best_corr {
                best_corr = r;
                best_lag = lag;
            }
        }

        if best_corr < 0.35 || best_lag <= MIN_LAG || best_lag >= MAX_LAG {
            return (0.0, best_corr.clamp(0.0, 1.0));
        }

        // Interpolation parabolique du pic d'autocorrélation pour une précision continue
        let alpha = correlations[best_lag - 1];
        let beta = correlations[best_lag];
        let gamma = correlations[best_lag + 1];
        let denom = 2.0 * (alpha - 2.0 * beta + gamma);
        let delta = if denom.abs() > 1e-6 {
            (alpha - gamma) / denom
        } else {
            0.0
        };
        let fine_lag = best_lag as f32 + delta.clamp(-0.5, 0.5);
        let f0 = 16000.0 / fine_lag;
        (f0, best_corr.clamp(0.0, 1.0))
    }

    /// Extrait une empreinte acoustique discriminante centrée sur le TIMBRE et la tessiture :
    /// - Résonances des formants du conduit vocal (F1, F2, F3/F4)
    /// - Moments spectraux : centroïde (brillance), dispersion (spread), rolloff, flatness (tonalité)
    /// - MFCCs lifterisés avec CMS (Cepstral Mean Subtraction) insensible au volume
    /// - F0 médian/moyen/dispersion (tessiture et hauteur fondamentale)
    pub fn extract_features(&self, samples: &[f32]) -> Option<AcousticFeatures> {
        if samples.len() < 1200 {
            return None;
        }
        let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / samples.len() as f32).sqrt();
        if rms < 0.005 {
            return None;
        }

        // 1. Filtre de pré-accentuation (boost des formants acoustiques aigus)
        let mut preemp = Vec::with_capacity(samples.len());
        preemp.push(samples[0]);
        for i in 1..samples.len() {
            preemp.push(samples[i] - 0.97 * samples[i - 1]);
        }

        // 2. Préparation du banc de 24 filtres de Mel triangulaires (80 Hz -> 7600 Hz)
        const NUM_MEL: usize = 24;
        const FFT_SIZE: usize = 512;
        let mel_min = Self::hz_to_mel(80.0);
        let mel_max = Self::hz_to_mel(7600.0);
        let mel_step = (mel_max - mel_min) / (NUM_MEL + 1) as f32;

        let mut bin_pts = [0usize; NUM_MEL + 2];
        for i in 0..(NUM_MEL + 2) {
            let hz = Self::mel_to_hz(mel_min + i as f32 * mel_step);
            let bin = ((FFT_SIZE as f32 * hz) / 16000.0).round() as usize;
            bin_pts[i] = bin.min(FFT_SIZE / 2);
        }
        for i in 1..(NUM_MEL + 2) {
            if bin_pts[i] <= bin_pts[i - 1] {
                bin_pts[i] = bin_pts[i - 1] + 1;
            }
        }

        // 3. Analyse trame par trame (fenêtre 25 ms = 400 éch, saut 10 ms = 160 éch)
        const FRAME_LEN: usize = 400;
        const HOP_LEN: usize = 160;
        let num_frames = (preemp.len().saturating_sub(FRAME_LEN) / HOP_LEN).max(1);

        let mut frame_mfccs: Vec<[f32; 13]> = Vec::with_capacity(num_frames);
        let mut f0_values: Vec<f32> = Vec::with_capacity(num_frames);
        let mut voicing_corrs: Vec<f32> = Vec::with_capacity(num_frames);
        let mut h1_h2_values: Vec<f32> = Vec::with_capacity(num_frames);
        let mut subband_energies = [0.0f32; 5];
        let mut spectral_centroids: Vec<f32> = Vec::with_capacity(num_frames);
        let mut spectral_spreads: Vec<f32> = Vec::with_capacity(num_frames);
        let mut spectral_rolloffs: Vec<f32> = Vec::with_capacity(num_frames);
        let mut spectral_flatnesses: Vec<f32> = Vec::with_capacity(num_frames);

        let mut re = [0.0f32; FFT_SIZE];
        let mut im = [0.0f32; FFT_SIZE];
        let mut power_spec = [0.0f32; FFT_SIZE / 2 + 1];

        for f in 0..num_frames {
            let offset = f * HOP_LEN;
            if offset + FRAME_LEN > preemp.len() {
                break;
            }
            let raw_frame = &samples[offset..offset + FRAME_LEN];
            let p_frame = &preemp[offset..offset + FRAME_LEN];

            // Analyse de voisement et F0 sur le signal brut
            let (f0, voicing) = Self::extract_pitch_and_voicing(raw_frame);
            voicing_corrs.push(voicing);

            let is_voiced = voicing > 0.28 && f0 >= 65.0 && f0 <= 420.0;
            if is_voiced {
                f0_values.push(f0);
            }

            // Fenêtrage de Hamming & Zero-Padding à 512
            for i in 0..FFT_SIZE {
                if i < FRAME_LEN {
                    let w = 0.54 - 0.46 * (2.0 * std::f32::consts::PI * i as f32 / (FRAME_LEN - 1) as f32).cos();
                    re[i] = p_frame[i] * w;
                } else {
                    re[i] = 0.0;
                }
                im[i] = 0.0;
            }

            Self::fft_512(&mut re, &mut im);

            let mut total_power = 0.0f32;
            let mut weighted_power = 0.0f32;
            for k in 0..=FFT_SIZE / 2 {
                let p = re[k] * re[k] + im[k] * im[k];
                power_spec[k] = p;
                total_power += p;
                weighted_power += (k as f32 * 31.25) * p;
            }

            if total_power < 1e-5 {
                continue;
            }

            // 2. Pente glottique H1 - H2 calculée uniquement sur les trames voisées
            if is_voiced {
                let k1 = ((f0 / 31.25).round() as usize).clamp(1, FFT_SIZE / 2);
                let k2 = (((2.0 * f0) / 31.25).round() as usize).clamp(1, FFT_SIZE / 2);
                let h1_power = (k1.saturating_sub(1)..=(k1 + 1).min(FFT_SIZE / 2))
                    .map(|k| power_spec[k])
                    .fold(0.0f32, f32::max);
                let h2_power = (k2.saturating_sub(1)..=(k2 + 1).min(FFT_SIZE / 2))
                    .map(|k| power_spec[k])
                    .fold(0.0f32, f32::max);
                let h1_h2_db = 10.0 * ((h1_power + 1e-9) / (h2_power + 1e-9)).log10();
                h1_h2_values.push(h1_h2_db.clamp(-25.0, 25.0));
            }

            // Énergies des sous-bandes formatiques (conduit vocal et signature de timbre) :
            // Band 0: 90 - 310 Hz (fondamentale & résonance thoracique)
            // Band 1: 310 - 900 Hz (Formant F1 - ouverture pharyngée)
            // Band 2: 900 - 2200 Hz (Formant F2 - corps lingual)
            // Band 3: 2200 - 3800 Hz (Formant F3/F4 - conduit vocal & signature du locuteur)
            // Band 4: 3800 - 7500 Hz (harmoniques aiguës & breathiness)
            for k in 3..10 { subband_energies[0] += power_spec[k]; }
            for k in 10..29 { subband_energies[1] += power_spec[k]; }
            for k in 29..71 { subband_energies[2] += power_spec[k]; }
            for k in 71..122 { subband_energies[3] += power_spec[k]; }
            for k in 122..240 { subband_energies[4] += power_spec[k]; }

            // Moments spectraux (Timbre & Brillance)
            let sc = weighted_power / total_power;
            spectral_centroids.push(sc);

            let mut var_num = 0.0f32;
            for k in 0..=FFT_SIZE / 2 {
                let diff = (k as f32 * 31.25) - sc;
                var_num += diff * diff * power_spec[k];
            }
            spectral_spreads.push((var_num / total_power).sqrt());

            // Rolloff spectral en Hz
            let cutoff = total_power * 0.85;
            let mut cum = 0.0f32;
            let mut ro_hz = 2500.0f32;
            for (k, &p) in power_spec.iter().enumerate() {
                cum += p;
                if cum >= cutoff {
                    ro_hz = k as f32 * 31.25;
                    break;
                }
            }
            spectral_rolloffs.push(ro_hz);

            // Spectral Flatness (Tonalité vs Bruit / Breathiness)
            let mut log_sum = 0.0f32;
            for k in 3..=200 {
                log_sum += (power_spec[k] + 1e-8).ln();
            }
            let geom_mean = (log_sum / 198.0).exp();
            let arith_mean = total_power / 200.0;
            spectral_flatnesses.push((geom_mean / (arith_mean + 1e-8)).clamp(0.0, 1.0));

            // Énergie des filtres de Mel triangulaires
            let mut mel_energies = [0.0f32; NUM_MEL];
            for m in 0..NUM_MEL {
                let left = bin_pts[m];
                let center = bin_pts[m + 1];
                let right = bin_pts[m + 2];
                let mut sum = 0.0f32;
                for k in left..center {
                    if center > left {
                        let w = (k - left) as f32 / (center - left) as f32;
                        sum += power_spec[k.min(FFT_SIZE / 2)] * w;
                    }
                }
                for k in center..right {
                    if right > center {
                        let w = (right - k) as f32 / (right - center) as f32;
                        sum += power_spec[k.min(FFT_SIZE / 2)] * w;
                    }
                }
                mel_energies[m] = sum.max(1e-6).ln();
            }

            // Cepstral Mean Subtraction (CMS) trame par trame :
            // Élimine complètement le volume / niveau d'entrée micro pour isoler la forme spectrale pure
            let mel_mean = mel_energies.iter().sum::<f32>() / NUM_MEL as f32;
            let mut centered_mel = [0.0f32; NUM_MEL];
            for m in 0..NUM_MEL {
                centered_mel[m] = mel_energies[m] - mel_mean;
            }

            // DCT-II pour extraire les 12 coefficients MFCC (m=1..12, sans le m=0 qui est l'énergie brute)
            let mut mfcc = [0.0f32; 13];
            for m in 1..=12 {
                let mut sum = 0.0f32;
                for k in 0..NUM_MEL {
                    sum += centered_mel[k] * (std::f32::consts::PI * m as f32 * (k as f32 + 0.5) / NUM_MEL as f32).cos();
                }
                let lifter = 1.0 + 6.0 * (std::f32::consts::PI * m as f32 / 12.0).sin();
                mfcc[m] = sum * lifter;
            }
            frame_mfccs.push(mfcc);
        }

        if frame_mfccs.is_empty() {
            return None;
        }

        // 4. Agrégation statistique du timbre
        let n_frames = frame_mfccs.len() as f32;
        let mut mfcc_mean = [0.0f32; 13];
        for mfcc in &frame_mfccs {
            for i in 0..13 {
                mfcc_mean[i] += mfcc[i];
            }
        }
        for val in &mut mfcc_mean {
            *val /= n_frames;
        }

        let mut mfcc_std = [0.0f32; 13];
        for mfcc in &frame_mfccs {
            for i in 0..13 {
                let diff = mfcc[i] - mfcc_mean[i];
                mfcc_std[i] += diff * diff;
            }
        }
        for val in &mut mfcc_std {
            *val = (*val / n_frames).sqrt().max(1e-4);
        }

        let mut embedding = Vec::with_capacity(40);
        let mut detected_median_f0_semi: Option<f32> = None;

        // ====================================================================
        // A. Hauteur / Pitch F0 & Tessiture (si voisement détecté)
        // ====================================================================
        if !f0_values.is_empty() {
            let mut sorted_f0 = f0_values.clone();
            sorted_f0.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let len = sorted_f0.len();

            let to_semi = |hz: f32| -> f32 {
                12.0 * (hz / 55.0).max(1.0).log2()
            };

            let med_hz = sorted_f0[len / 2];
            let p25_hz = sorted_f0[len / 4];
            let p75_hz = sorted_f0[(len * 3) / 4];
            let mean_hz = sorted_f0.iter().sum::<f32>() / len as f32;
            let variance_hz = sorted_f0.iter().map(|&v| (v - mean_hz).powi(2)).sum::<f32>() / len as f32;
            let std_hz = variance_hz.sqrt();

            let med_s = to_semi(med_hz);
            let mean_s = to_semi(mean_hz);
            let p25_s = to_semi(p25_hz);
            let p75_s = to_semi(p75_hz);
            let iqr_s = (p75_s - p25_s).max(0.1);
            let std_s = to_semi(55.0 + std_hz).max(0.1);
            detected_median_f0_semi = Some(med_s);

            embedding.push(((med_s - 18.5) / 4.8).clamp(-2.5, 2.5) * 2.5);
            embedding.push(((mean_s - 18.5) / 4.8).clamp(-2.5, 2.5) * 2.0);
            embedding.push(((p25_s - 16.5) / 4.8).clamp(-2.5, 2.5) * 1.5);
            embedding.push(((p75_s - 20.5) / 4.8).clamp(-2.5, 2.5) * 1.5);
            embedding.push(((iqr_s - 2.5) / 1.5).clamp(-2.0, 2.0));
            embedding.push(((std_s - 2.0) / 1.2).clamp(-2.0, 2.0));
        } else {
            for _ in 0..6 {
                embedding.push(0.0);
            }
        }

        let avg_voicing = if !voicing_corrs.is_empty() {
            voicing_corrs.iter().sum::<f32>() / voicing_corrs.len() as f32
        } else {
            0.0
        };
        let voiced_ratio = f0_values.len() as f32 / num_frames.max(1) as f32;
        embedding.push(((avg_voicing - 0.45) * 2.5).clamp(-2.0, 2.0));
        embedding.push(((voiced_ratio - 0.40) * 2.5).clamp(-2.0, 2.0));

        let mut representative_h1_h2 = 0.0f32;
        // Pente glottique H1 - H2 (biomarqueur de voisement glottique)
        if !h1_h2_values.is_empty() {
            let mut sorted_h = h1_h2_values.clone();
            sorted_h.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let h_len = sorted_h.len();
            let mean_h1_h2 = sorted_h.iter().sum::<f32>() / h_len as f32;
            let med_h1_h2 = sorted_h[h_len / 2];
            let var_h1_h2 = sorted_h.iter().map(|&v| (v - mean_h1_h2).powi(2)).sum::<f32>() / h_len as f32;
            let std_h1_h2 = var_h1_h2.sqrt();
            representative_h1_h2 = mean_h1_h2;
            embedding.push(((mean_h1_h2 - 2.5) / 6.0).clamp(-2.5, 2.5) * 2.8);
            embedding.push(((med_h1_h2 - 2.5) / 6.0).clamp(-2.5, 2.5) * 2.5);
            embedding.push(((std_h1_h2 - 2.5) / 3.5).clamp(-2.0, 2.0) * 2.0);
        } else {
            embedding.push(0.0);
            embedding.push(0.0);
            embedding.push(0.0);
        }

        // ====================================================================
        // B. Ratios de Formants & Résonance Vocale (Conduit vocal)
        // ====================================================================
        let total_subband: f32 = subband_energies.iter().sum::<f32>().max(1e-5);
        const SUBBAND_BASELINES: [f32; 5] = [-1.2, -0.8, -1.4, -2.1, -2.8];
        let mut norm_subbands = [0.0f32; 5];
        for (i, e) in subband_energies.iter().enumerate() {
            let rel = (e / total_subband).max(1e-4);
            let rel_log = rel.ln();
            embedding.push(((rel_log - SUBBAND_BASELINES[i]).clamp(-3.0, 3.0)) * 2.2);
            norm_subbands[i] = rel;
        }

        // Brillance, dispersion et texture spectrale
        let mean_sc = if !spectral_centroids.is_empty() {
            spectral_centroids.iter().sum::<f32>() / spectral_centroids.len() as f32
        } else {
            1600.0
        };
        let mean_spread = if !spectral_spreads.is_empty() {
            spectral_spreads.iter().sum::<f32>() / spectral_spreads.len() as f32
        } else {
            1000.0
        };
        let mean_ro = if !spectral_rolloffs.is_empty() {
            spectral_rolloffs.iter().sum::<f32>() / spectral_rolloffs.len() as f32
        } else {
            3000.0
        };
        let mean_flat = if !spectral_flatnesses.is_empty() {
            spectral_flatnesses.iter().sum::<f32>() / spectral_flatnesses.len() as f32
        } else {
            0.15
        };

        embedding.push(((mean_sc - 1600.0) / 450.0).clamp(-2.5, 2.5) * 1.5);
        embedding.push(((mean_spread - 1000.0) / 300.0).clamp(-2.5, 2.5) * 1.2);
        embedding.push(((mean_ro - 3000.0) / 700.0).clamp(-2.5, 2.5) * 1.2);
        embedding.push(((mean_flat - 0.15) / 0.10).clamp(-2.5, 2.5) * 1.2);

        // ====================================================================
        // C. Profil Cepstral MFCC (Forme des pics harmoniques et formants)
        // ====================================================================
        // Soustraction de la forme moyenne humaine pour discriminer les singularités individuelles
        const MFCC_BASELINES: [f32; 13] = [
            0.0, -3.8, 2.2, -1.2, 0.4, -0.3, 0.2, -0.2, 0.1, -0.1, 0.05, -0.05, 0.0,
        ];
        for m in 1..=12 {
            let centered = mfcc_mean[m] - MFCC_BASELINES[m];
            embedding.push((centered * 0.45).clamp(-4.0, 4.0) * 1.5);
            embedding.push(((mfcc_std[m] - 1.2) * 0.5).clamp(-3.0, 3.0) * 1.0);
        }

        let timbre_hash = Self::compute_timbre_hash(
            detected_median_f0_semi,
            mean_sc,
            representative_h1_h2,
            &norm_subbands,
        );

        // ====================================================================
        // D. Centrage à Moyenne Nulle (Zero-Mean) & Normalisation L2
        // ====================================================================
        // Le centrage transforme la similarité cosinus en Corrélation de Pearson
        // Cela évite que deux voix humaines quelconques aient une fausse similarité de 0.85
        let emb_mean = embedding.iter().sum::<f32>() / embedding.len() as f32;
        for v in embedding.iter_mut() {
            *v -= emb_mean;
        }

        // Normalisation Euclidienne L2 unitaire
        let l2 = embedding.iter().map(|v| v * v).sum::<f32>().sqrt();
        if l2 > 1e-6 {
            for v in embedding.iter_mut() {
                *v /= l2;
            }
        }
        Some(AcousticFeatures {
            embedding,
            median_f0_semitones: detected_median_f0_semi,
            timbre_hash,
        })
    }

    pub fn extract_embedding(&self, samples: &[f32]) -> Vec<f32> {
        self.extract_features(samples)
            .map(|f| f.embedding)
            .unwrap_or_default()
    }

    /// Similarité cosinus entre deux vecteurs déjà normalisés L2
    #[inline]
    fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
        let len = a.len().min(b.len());
        let mut dot = 0.0f32;
        for i in 0..len {
            dot += a[i] * b[i];
        }
        dot.clamp(-1.0, 1.0)
    }

    /// Identifie le locuteur courant (1..=32) par clustering cosinus incrémental en ligne avec ancre
    /// Si `allow_new_speaker` est faux (milieu de phrase), on force l'attribution à un profil existant
    pub fn identify_speaker(&mut self, samples: &[f32]) -> usize {
        self.identify_speaker_conditioned(samples, true)
    }

    pub fn identify_speaker_conditioned(&mut self, samples: &[f32], allow_new_speaker: bool) -> usize {
        let now = Instant::now();
        // Persistance session : conservation des profils jusqu'à 1 heure d'inactivité
        const SESSION_PROFILE_TTL: Duration = Duration::from_secs(3600);
        self.profiles.retain(|p| now.duration_since(p.last_seen) < SESSION_PROFILE_TTL);

        let Some(features) = self.extract_features(samples) else {
            return self.profiles.first().map(|p| p.id).unwrap_or(1);
        };

        let mut best_sim = -1.0f32;
        let mut second_best_sim = -1.0f32;
        let mut best_idx = 0;

        for (idx, p) in self.profiles.iter().enumerate() {
            let base_sim = Self::cosine_similarity(&features.embedding, &p.centroid);

            // Garde-fou acoustique par hauteur fondamentale F0 :
            // Deux voix ayant un écart supérieur à 4 demi-tons subissent une pénalité rédhibitoire
            let pitch_penalty = match (features.median_f0_semitones, p.median_f0_semitones) {
                (Some(f0_cand), Some(f0_prof)) => {
                    let diff = (f0_cand - f0_prof).abs();
                    if diff > 4.0 {
                        0.60 + (diff - 4.0) * 0.15
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };

            let sim = base_sim - pitch_penalty;
            if sim > best_sim {
                second_best_sim = best_sim;
                best_sim = sim;
                best_idx = idx;
            } else if sim > second_best_sim {
                second_best_sim = sim;
            }
        }

        // 3. Margin Test : seuil de confiance différentiel (au moins 0.07 d'avance sur le 2e candidat)
        const MARGIN_THRESHOLD: f32 = 0.07;
        let is_confident = self.profiles.len() <= 1 || (best_sim - second_best_sim >= MARGIN_THRESHOLD);

        if best_sim >= self.threshold {
            if let Some(p) = self.profiles.get_mut(best_idx) {
                p.last_seen = now;
                p.sample_count += 1;

                if is_confident {
                    // Adaptation du centroïde uniquement si aucune ambiguïté entre 2 profils
                    let alpha = 0.85f32;
                    for (c, &e) in p.centroid.iter_mut().zip(&features.embedding) {
                        *c = *c * alpha + e * (1.0 - alpha);
                    }
                    let c_mean = p.centroid.iter().sum::<f32>() / p.centroid.len() as f32;
                    for c in p.centroid.iter_mut() {
                        *c -= c_mean;
                    }
                    let norm = p.centroid.iter().map(|v| v * v).sum::<f32>().sqrt();
                    if norm > 1e-6 {
                        for c in p.centroid.iter_mut() {
                            *c /= norm;
                        }
                    }

                    // Rappel strict à l'ancre si dérive excessive (> 0.15 d'écart avec l'ancre originale)
                    let anchor_sim = Self::cosine_similarity(&p.centroid, &p.anchor_embedding);
                    if anchor_sim < 0.85 {
                        println!(
                            "[Diarisation] Locuteur #timber-{} : dérive détectée (sim ancre: {:.2} < 0.85) -> rappel automatique à l'ancre",
                            p.id, anchor_sim
                        );
                        p.centroid = p.anchor_embedding.clone();
                    } else {
                        println!(
                            "[Diarisation] Locuteur #timber-{} confirmé (corrélation: {:.2} >= {:.2}, marge: {:.2} >= {:.2}, ancre: {:.2})",
                            p.id, best_sim, self.threshold, best_sim - second_best_sim, MARGIN_THRESHOLD, anchor_sim
                        );
                    }
                } else {
                    // Ambiguïté détectée : attribution du locuteur mais figeage du centroïde anti-dérive
                    println!(
                        "[Diarisation] Locuteur #timber-{} retenu avec réserve (marge étroite: {:.2} < {:.2}, centroïde figé anti-dérive)",
                        p.id, best_sim - second_best_sim, MARGIN_THRESHOLD
                    );
                }
                return p.id;
            }
        }

        // En cours de phrase (non finalisé), interdiction formelle de créer un nouveau locuteur
        if !allow_new_speaker && !self.profiles.is_empty() {
            return self.profiles[best_idx].id;
        }

        // Création d'un nouveau profil locuteur (jusqu'à 32 simultanément)
        const MAX_SPEAKER_PROFILES: usize = 32;
        if self.profiles.len() < MAX_SPEAKER_PROFILES {
            let used_ids: Vec<usize> = self.profiles.iter().map(|p| p.id).collect();
            let next_id = (1..=MAX_SPEAKER_PROFILES).find(|id| !used_ids.contains(id)).unwrap_or(1);
            self.profiles.push(SpeakerProfile {
                id: next_id,
                anchor_embedding: features.embedding.clone(),
                centroid: features.embedding,
                median_f0_semitones: features.median_f0_semitones,
                timbre_hash: features.timbre_hash,
                sample_count: 1,
                last_seen: now,
            });
            println!(
                "[Diarisation] Nouvelle fiche timbre #timber-{} détectée (hash: {:016x}, corrélation: {:.2} < {:.2}, {} actif(s))",
                next_id, features.timbre_hash, best_sim, self.threshold, self.profiles.len()
            );
            next_id
        } else {
            // Réutilisation du profil le plus ancien
            self.profiles.sort_by_key(|profile| profile.last_seen);
            let target = &mut self.profiles[0];
            let id = target.id;
            target.anchor_embedding = features.embedding.clone();
            target.centroid = features.embedding;
            target.median_f0_semitones = features.median_f0_semitones;
            target.timbre_hash = features.timbre_hash;
            target.sample_count = 1;
            target.last_seen = now;
            println!(
                "[Diarisation] Recyclage profil le plus ancien -> #timber-{} (hash: {:016x}, corrélation: {:.2} < {:.2})",
                id, target.timbre_hash, best_sim, self.threshold
            );
            id
        }
    }
}

// ============================================================================
// 3. Gestion et téléchargement des modèles GGML Whisper
// ============================================================================

pub fn find_whisper_model_file() -> Option<PathBuf> {
    const MIN_WHISPER_SIZE: u64 = 40_000_000; // Au moins 40 Mo

    if let Ok(env_path) = std::env::var("WHISPER_MODEL_PATH") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() && p.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
            return Some(p);
        }
    }

    let model_names = ["ggml-base.bin", "ggml-tiny.bin"];

    // 1. Dossier models local relatif
    for name in &model_names {
        let p = PathBuf::from("models").join(name);
        if p.is_file() && p.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
            return Some(p);
        }
        let p_root = PathBuf::from(name);
        if p_root.is_file() && p_root.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
            return Some(p_root);
        }
    }

    // 2. Dossier de l'exécutable et ses parents
    if let Ok(exe) = std::env::current_exe() {
        let mut curr = exe.parent();
        for _ in 0..6 {
            if let Some(dir) = curr {
                for name in &model_names {
                    let p1 = dir.join("models").join(name);
                    if p1.is_file() && p1.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
                        return Some(p1);
                    }
                    let p2 = dir.join(name);
                    if p2.is_file() && p2.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
                        return Some(p2);
                    }
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }

    // 3. Répertoire de travail courant et ses parents
    if let Ok(cwd) = std::env::current_dir() {
        let mut curr = Some(cwd.as_path());
        for _ in 0..5 {
            if let Some(dir) = curr {
                for name in &model_names {
                    let p1 = dir.join("models").join(name);
                    if p1.is_file() && p1.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
                        return Some(p1);
                    }
                    let p2 = dir.join(name);
                    if p2.is_file() && p2.metadata().map_or(0, |m| m.len()) > MIN_WHISPER_SIZE {
                        return Some(p2);
                    }
                }
                curr = dir.parent();
            } else {
                break;
            }
        }
    }

    None
}

fn get_primary_models_dir() -> PathBuf {
    let p = PathBuf::from("models");
    if std::fs::create_dir_all(&p).is_ok() {
        return p;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p_exe = parent.join("models");
            if std::fs::create_dir_all(&p_exe).is_ok() {
                return p_exe;
            }
        }
    }
    PathBuf::from("models")
}

fn ensure_model_downloaded(event_tx: &Sender<AgentEvent>) -> Result<PathBuf, String> {
    if let Some(existing) = find_whisper_model_file() {
        return Ok(existing);
    }

    let target_dir = get_primary_models_dir();
    let _ = std::fs::create_dir_all(&target_dir);
    let model_path = target_dir.join("ggml-base.bin");

    if model_path.is_file() && model_path.metadata().map_or(0, |m| m.len()) > 50_000_000 {
        return Ok(model_path);
    }

    let temp_path = target_dir.join("ggml-base.bin.tmp");

    let url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
    let full_label = "Modèle vocal Whisper".to_string();
    crate::overlay::register_download_running("Whisper");
    crate::overlay::register_download_running(&full_label);
    crate::overlay::reset_download_cancel("Whisper");
    crate::overlay::reset_download_cancel(&full_label);
    crate::overlay::set_download_paused("Whisper", false);
    crate::overlay::set_download_paused(&full_label, false);

    let _ = event_tx.send(AgentEvent::SilentNarration(
        "⏳ Téléchargement du modèle vocal Whisper (148 Mo) en arrière-plan...".into(),
    ));
    println!("[Whisper] Téléchargement de ggml-base.bin depuis Hugging Face...");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Runtime Tokio: {e}"))?;
    let event_tx_clone = event_tx.clone();
    let temp_path_clone = temp_path.clone();
    let full_label_clone = full_label.clone();

    let download_res = rt.block_on(async {
        use tokio::io::AsyncWriteExt;
        let mut existing_bytes = 0u64;
        if let Ok(meta) = tokio::fs::metadata(&temp_path_clone).await {
            existing_bytes = meta.len();
        }

        let client = reqwest::Client::builder()
            .user_agent("libertide/1.0 (https://github.com/libertide)")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let mut req = client.get(url);
        if existing_bytes > 0 {
            req = req.header("Range", format!("bytes={existing_bytes}-"));
        }

        let hf_token = crate::fs_util::get_secret("HF_TOKEN")
            .or_else(|| crate::fs_util::get_secret("HUGGING_FACE_HUB_TOKEN"));
        if let Some(token) = hf_token {
            let t = token.trim();
            if !t.is_empty() {
                req = req.bearer_auth(t);
            }
        }

        let mut res = req.send().await.map_err(|e| format!("Erreur réseau: {e}"))?;
        if !res.status().is_success() && res.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
                return Err(format!(
                    "Erreur HTTP {} : accès refusé par Hugging Face ({})",
                    res.status(),
                    url
                ));
            }
            return Err(format!("Erreur HTTP: {}", res.status()));
        }

        let is_partial = res.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let total_bytes = if is_partial {
            existing_bytes + res.content_length().unwrap_or(0)
        } else {
            existing_bytes = 0;
            res.content_length().unwrap_or(0)
        };

        let mut file = if is_partial && existing_bytes > 0 {
            tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&temp_path_clone)
                .await
                .map_err(|e| format!("Ouverture fichier temporaire: {e}"))?
        } else {
            tokio::fs::File::create(&temp_path_clone)
                .await
                .map_err(|e| format!("Création fichier temporaire: {e}"))?
        };
        let mut downloaded: u64 = existing_bytes;
        let start_time = Instant::now();
        let mut last_update = Instant::now();

        while let Some(chunk) = res.chunk().await.map_err(|e| format!("Lecture flux: {e}"))? {
            if crate::overlay::is_download_cancelled("Whisper")
                || crate::overlay::is_download_cancelled(&full_label_clone)
            {
                drop(file);
                let _ = tokio::fs::remove_file(&temp_path_clone).await;
                crate::overlay::reset_download_cancel("Whisper");
                crate::overlay::reset_download_cancel(&full_label_clone);
                crate::overlay::unregister_download_running("Whisper");
                crate::overlay::unregister_download_running(&full_label_clone);
                return Err("Téléchargement annulé par l'utilisateur".to_string());
            }
            while crate::overlay::is_download_paused("Whisper")
                || crate::overlay::is_download_paused(&full_label_clone)
            {
                if crate::overlay::is_download_cancelled("Whisper")
                    || crate::overlay::is_download_cancelled(&full_label_clone)
                {
                    drop(file);
                    let _ = tokio::fs::remove_file(&temp_path_clone).await;
                    crate::overlay::reset_download_cancel("Whisper");
                    crate::overlay::reset_download_cancel(&full_label_clone);
                    crate::overlay::unregister_download_running("Whisper");
                    crate::overlay::unregister_download_running(&full_label_clone);
                    return Err("Téléchargement annulé par l'utilisateur".to_string());
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }

            file.write_all(&chunk).await.map_err(|e| format!("Écriture disque: {e}"))?;
            downloaded += chunk.len() as u64;

            if last_update.elapsed() >= Duration::from_millis(100) || downloaded == total_bytes {
                last_update = Instant::now();
                let total_mb = total_bytes as f32 / (1024.0 * 1024.0);
                let downloaded_mb = downloaded as f32 / (1024.0 * 1024.0);
                let elapsed = start_time.elapsed().as_secs_f32().max(0.001);
                let speed_mb_s = (downloaded as f32 / (1024.0 * 1024.0)) / elapsed;
                let percent = if total_bytes > 0 {
                    (downloaded as f32 / total_bytes as f32) * 100.0
                } else {
                    0.0
                };

                let bar_width: usize = 30;
                let completed_width = ((percent / 100.0) * bar_width as f32).round() as usize;
                let remaining_width = bar_width.saturating_sub(completed_width);
                let arrow = if completed_width > 0 && remaining_width > 0 { ">" } else { "" };
                let fill = "=".repeat(completed_width.saturating_sub(arrow.len()));
                let blank = " ".repeat(remaining_width);

                print!(
                    "\r[Whisper] [{}{}{}] {:5.1}% ({:.1}/{:.1} Mo) à {:.1} Mo/s   ",
                    fill, arrow, blank, percent, downloaded_mb, total_mb, speed_mb_s
                );
                let _ = std::io::Write::flush(&mut std::io::stdout());

                let _ = event_tx_clone.send(AgentEvent::DownloadProgress {
                    label: full_label_clone.clone(),
                    percent,
                    downloaded_mb,
                    total_mb,
                    speed_mb_s,
                });
            }
        }
        file.flush().await.map_err(|e| format!("Flush disque: {e}"))?;
        println!();
        crate::overlay::unregister_download_running("Whisper");
        crate::overlay::unregister_download_running(&full_label_clone);
        let total_mb = total_bytes as f32 / (1024.0 * 1024.0);
        let downloaded_mb = downloaded as f32 / (1024.0 * 1024.0);
        let _ = event_tx_clone.send(AgentEvent::DownloadProgress {
            label: full_label_clone.clone(),
            percent: 100.0,
            downloaded_mb,
            total_mb,
            speed_mb_s: 0.0,
        });
        Ok::<(), String>(())
    });

    crate::overlay::unregister_download_running("Whisper");
    crate::overlay::unregister_download_running(&full_label);

    if let Err(err) = download_res {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }

    std::fs::rename(&temp_path, &model_path).map_err(|e| format!("Échec renommage modèle GGML: {e}"))?;
    println!("[Whisper] Modèle téléchargé avec succès dans {}", model_path.display());
    Ok(model_path)
}

// ============================================================================
// 4. Capture CPAL générique et gestion du flux
// ============================================================================

fn handle_cpal_stream_err(err: impl std::fmt::Display) {
    let msg = err.to_string().to_lowercase();
    if !msg.contains("overrun") && !msg.contains("underrun") {
        eprintln!("[Audio CPAL] Erreur de capture audio : {err}");
    }
}

/// Factorise la création d'un flux d'enregistrement pour les formats F32, I16 et U16
fn build_input_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    audio_tx: Sender<Vec<f32>>,
) -> Option<cpal::Stream> {
    match sample_format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.clone(),
            move |data: &[f32], _| {
                let _ = audio_tx.send(data.to_vec());
            },
            handle_cpal_stream_err,
            None,
        ).ok(),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.clone(),
            move |data: &[i16], _| {
                let converted: Vec<f32> =
                    data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                let _ = audio_tx.send(converted);
            },
            handle_cpal_stream_err,
            None,
        ).ok(),
        cpal::SampleFormat::I32 => device.build_input_stream(
            config.clone(),
            move |data: &[i32], _| {
                let converted: Vec<f32> = data.iter().map(|&s| s as f32 / i32::MAX as f32).collect();
                let _ = audio_tx.send(converted);
            },
            handle_cpal_stream_err,
            None,
        ).ok(),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config.clone(),
            move |data: &[u16], _| {
                let converted: Vec<f32> =
                    data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).collect();
                let _ = audio_tx.send(converted);
            },
            handle_cpal_stream_err,
            None,
        ).ok(),
        _ => None,
    }
}

// ============================================================================
// 5. Worker Audio : chargement asynchrone et boucle de traitement VAD
// ============================================================================

pub const WHISPER_HF_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
static SHARED_WHISPER: Mutex<Option<Arc<Mutex<Option<WhisperEngine>>>>> = Mutex::new(None);
static SHARED_IS_MODEL_READY: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

pub fn is_whisper_model_installed() -> bool {
    find_whisper_model_file().is_some()
}

pub fn delete_whisper_model() -> Result<(), String> {
    if let Ok(g) = SHARED_WHISPER.lock() {
        if let Some(arc) = g.as_ref() {
            *arc.lock().unwrap() = None;
        }
    }
    if let Ok(g) = SHARED_IS_MODEL_READY.lock() {
        if let Some(arc) = g.as_ref() {
            arc.store(false, Ordering::SeqCst);
        }
    }
    if let Some(p) = find_whisper_model_file() {
        std::fs::remove_file(&p).map_err(|e| format!("Erreur suppression Whisper: {e}"))?;
        Ok(())
    } else {
        Err("Fichier modèle Whisper introuvable.".to_string())
    }
}

pub fn load_whisper_model_sync(event_tx: &Sender<AgentEvent>) -> Result<(), String> {
    if let Some(path) = find_whisper_model_file() {
        match WhisperEngine::load(&path) {
            Ok(m) => {
                println!("[Whisper] Modèle Whisper chargé avec succès depuis {}", path.display());
                if let Ok(g) = SHARED_WHISPER.lock() {
                    if let Some(arc) = g.as_ref() {
                        *arc.lock().unwrap() = Some(m);
                    }
                }
                if let Ok(g) = SHARED_IS_MODEL_READY.lock() {
                    if let Some(arc) = g.as_ref() {
                        arc.store(true, Ordering::SeqCst);
                    }
                }
                let _ = event_tx.send(AgentEvent::WhisperReady);
                let _ = event_tx.send(AgentEvent::SilentNarration(
                    "✅ Modèle Whisper prêt. Reconnaissance vocale disponible.".into(),
                ));
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    } else {
        Err("Fichier modèle Whisper introuvable.".to_string())
    }
}

pub fn trigger_whisper_download_and_init(event_tx: Sender<AgentEvent>) {
    std::thread::spawn(move || {
        match ensure_model_downloaded(&event_tx) {
            Ok(model_path) => {
                println!("[Whisper] Modèle prêt ({}), initialisation...", model_path.display());
                let _ = load_whisper_model_sync(&event_tx);
            }
            Err(e) => {
                eprintln!("[Whisper] Échec du téléchargement du modèle : {e}");
                let _ = event_tx.send(AgentEvent::SilentNarration(format!("❌ Échec téléchargement Whisper : {e}")));
                crate::overlay::unregister_download_running("Whisper");
                crate::overlay::unregister_download_running("Modèle vocal Whisper");
            }
        }
    });
}

/// Transcrit directement un tampon d'échantillons audio PCM 16 kHz via l'instance Whisper locale
pub fn transcribe_audio_samples(samples: &[f32]) -> Option<String> {
    let engine_arc = {
        let lock = SHARED_WHISPER.lock().ok()?;
        lock.as_ref().cloned()?
    };
    let mut whisper_guard = engine_arc.lock().ok()?;
    let whisper = whisper_guard.as_mut()?;
    whisper.transcribe(samples).ok()
}

/// Enregistreur dédié pour capturer un échantillon vocal de référence (Click & Record)
pub fn record_voice_sample(
    sample_rate_out: u32,
) -> Result<(Sender<()>, std::sync::mpsc::Receiver<Vec<f32>>), String> {
    let host = cpal::default_host();
    let device = crate::devices::get_audio_input_device(&host)
        .ok_or_else(|| "Aucun microphone disponible".to_string())?;

    let config = device
        .default_input_config()
        .map_err(|e| format!("Erreur configuration micro: {e}"))?;

    let sample_rate = config.sample_rate();
    let channels = config.channels();
    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();
    let (audio_tx, audio_rx) = channel::<Vec<f32>>();
    let (stop_tx, stop_rx) = channel::<()>();
    let (result_tx, result_rx) = channel::<Vec<f32>>();

    let stream = build_input_stream(&device, &stream_config, sample_format, audio_tx)
        .ok_or_else(|| "Format d'enregistrement non supporté".to_string())?;

    stream.play().map_err(|e| format!("Échec lecture flux: {e}"))?;

    std::thread::Builder::new()
        .name("voice_sample_recorder".to_string())
        .spawn(move || {
            let _stream = stream;
            let mut resampler = ContinuousResampler::new(sample_rate, channels, sample_rate_out);
            let mut collected: Vec<f32> = Vec::with_capacity((sample_rate_out * 15) as usize);
            let start = Instant::now();
            const MAX_SECS: Duration = Duration::from_secs(60);

            loop {
                if stop_rx.try_recv().is_ok() || start.elapsed() >= MAX_SECS {
                    break;
                }
                while let Ok(chunk) = audio_rx.try_recv() {
                    resampler.push_interleaved_f32(&chunk);
                }
                let mut drain_buf = Vec::new();
                resampler.drain_resampled(&mut drain_buf);
                if !drain_buf.is_empty() {
                    collected.extend_from_slice(&drain_buf);
                }
                std::thread::sleep(Duration::from_millis(20));
            }

            while let Ok(chunk) = audio_rx.try_recv() {
                resampler.push_interleaved_f32(&chunk);
            }
            let mut drain_buf = Vec::new();
            resampler.drain_resampled(&mut drain_buf);
            if !drain_buf.is_empty() {
                collected.extend_from_slice(&drain_buf);
            }

            let _ = result_tx.send(collected);
        })
        .map_err(|e| format!("Échec lancement thread enregistreur: {e}"))?;

    Ok((stop_tx, result_rx))
}

pub fn spawn_audio_worker(event_tx: Sender<AgentEvent>, _api_key: String) -> Sender<AudioCommand> {
    let (cmd_tx, cmd_rx) = channel::<AudioCommand>();
    let whisper_instance: Arc<Mutex<Option<WhisperEngine>>> = Arc::new(Mutex::new(None));
    let is_model_ready = Arc::new(AtomicBool::new(false));
    let model_load_failed = Arc::new(AtomicBool::new(false));

    if let Ok(mut g) = SHARED_WHISPER.lock() {
        *g = Some(Arc::clone(&whisper_instance));
    }
    if let Ok(mut g) = SHARED_IS_MODEL_READY.lock() {
        *g = Some(Arc::clone(&is_model_ready));
    }

    // 1. Thread de chargement asynchrone : ne bloque pas l'affichage de l'interface
    {
        let event_tx = event_tx.clone();
        let whisper_instance = Arc::clone(&whisper_instance);
        let is_model_ready = Arc::clone(&is_model_ready);
        let model_load_failed = Arc::clone(&model_load_failed);
        std::thread::spawn(move || {
            if let Some(path) = find_whisper_model_file() {
                match WhisperEngine::load(&path) {
                    Ok(m) => {
                        println!("[Whisper] Modèle Whisper chargé avec succès depuis {}", path.display());
                        *whisper_instance.lock().unwrap() = Some(m);
                        is_model_ready.store(true, Ordering::SeqCst);
                        let _ = event_tx.send(AgentEvent::WhisperReady);
                        let _ = event_tx.send(AgentEvent::SilentNarration(
                            "✅ Modèle Whisper prêt. Reconnaissance vocale disponible.".into(),
                        ));
                    }
                    Err(err) => {
                        model_load_failed.store(true, Ordering::SeqCst);
                        eprintln!("[Whisper] Erreur lors du chargement de Whisper: {err}");
                        let _ = event_tx.send(AgentEvent::SilentNarration(
                            format!("❌ Erreur chargement Whisper : {err}"),
                        ));
                    }
                }
            } else {
                println!("[Whisper] Modèle vocal Whisper non présent sur le disque. Téléchargement manuel disponible dans les réglages.");
            }
        });
    }

    // 3. Thread de sous-titrage en direct (Loopback audio du système / fenêtres applicatives)
    {
        let event_tx = event_tx.clone();
        let whisper_instance = Arc::clone(&whisper_instance);
        let is_model_ready = Arc::clone(&is_model_ready);
        std::thread::Builder::new()
            .name("live_subtitles_worker".to_string())
            .spawn(move || {
                run_live_subtitles_loop(event_tx, whisper_instance, is_model_ready);
            })
            .expect("Échec lancement worker live_subtitles");
    }

    // Worker dédié au décodage incrémental spéculatif Whisper (Low-Latency STT)
    let (spec_tx, spec_rx) = channel::<(u64, Vec<f32>)>();
    let (spec_res_tx, spec_res_rx) = channel::<(u64, usize, Result<String, String>)>();
    let is_spec_busy = Arc::new(AtomicBool::new(false));

    {
        let whisper_instance = Arc::clone(&whisper_instance);
        let is_spec_busy = Arc::clone(&is_spec_busy);
        std::thread::Builder::new()
            .name("whisper_speculative_stt".to_string())
            .spawn(move || {
                while let Ok((mut session_id, mut samples)) = spec_rx.recv() {
                    // Si plusieurs requêtes s'accumulent, ne retenir que la plus récente
                    while let Ok((next_id, next_samples)) = spec_rx.try_recv() {
                        session_id = next_id;
                        samples = next_samples;
                    }
                    let samples_len = samples.len();
                    let res = {
                        let mut guard = whisper_instance.lock().unwrap();
                        if let Some(ref mut whisper) = *guard {
                            whisper.transcribe(&samples)
                        } else {
                            Err("Moteur Whisper non initialisé".to_string())
                        }
                    };
                    is_spec_busy.store(false, Ordering::SeqCst);
                    let _ = spec_res_tx.send((session_id, samples_len, res));
                }
            })
            .expect("Échec lancement worker whisper_speculative_stt");
    }

    // 2. Thread de capture audio : traite les commandes utilisateur
    let mut session_counter: u64 = 0;
    std::thread::spawn(move || {
        while let Ok(cmd) = cmd_rx.recv() {
            if !matches!(cmd, AudioCommand::Start) {
                continue;
            }

            session_counter += 1;
            let current_session = session_counter;
            // Résolution de la race condition : attente active si le modèle est encore en chargement
            if !is_model_ready.load(Ordering::SeqCst) {
                let _ = event_tx.send(AgentEvent::SilentNarration(
                    "⏳ Initialisation du modèle vocal en cours, mise en attente de l'écoute...".into(),
                ));
                let mut cancelled = false;
                while !is_model_ready.load(Ordering::SeqCst) {
                    if model_load_failed.load(Ordering::SeqCst) {
                        let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                        cancelled = true;
                        break;
                    }
                    if let Ok(next_cmd) = cmd_rx.try_recv() {
                        if matches!(next_cmd, AudioCommand::Stop) {
                            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                            cancelled = true;
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if cancelled {
                    continue;
                }
            }

            let host = cpal::default_host();
            let device = match crate::devices::get_audio_input_device(&host) {
                Some(d) => d,
                None => {
                    let _ = event_tx.send(AgentEvent::TranscriptionPartial(
                        "Aucun microphone d'entrée détecté par le système audio.".into(),
                    ));
                    let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                    continue;
                }
            };

            let config = match device.default_input_config() {
                Ok(c) => c,
                Err(e) => {
                    let _ = event_tx.send(AgentEvent::TranscriptionPartial(format!(
                        "Erreur configuration audio micro : {e}"
                    )));
                    let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                    continue;
                }
            };

            let sample_rate = config.sample_rate();
            let channels = config.channels();
            let sample_format = config.sample_format();
            let stream_config: cpal::StreamConfig = config.into();
            let (audio_tx, audio_rx) = channel::<Vec<f32>>();

            let Some(stream) = build_input_stream(&device, &stream_config, sample_format, audio_tx) else {
                let _ = event_tx.send(AgentEvent::TranscriptionPartial(
                    "Format de capture microphone non pris en charge.".into(),
                ));
                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                continue;
            };

            if stream.play().is_err() {
                let _ = event_tx.send(AgentEvent::TranscriptionPartial(
                    "Impossible de lancer le flux d'enregistrement audio.".into(),
                ));
                let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                continue;
            }

            let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Listening));
            let mut resampler = ContinuousResampler::new(sample_rate, channels, 16000);
            let mut aec = crate::aec::AecProcessor::new(16000);
            let mut audio_16k_buffer: Vec<f32> = Vec::with_capacity(16000 * 40);
            let mut speech_detected = false;
            let mut last_speech_time = Instant::now();
            let mut last_barge_in_time = Instant::now() - Duration::from_secs(5);
            let mut start_recording_time = Instant::now();
            let mut noise_floor: f32 = 0.004;
            const PRE_ROLL_SAMPLES: usize = 8000; // 500 ms à 16 kHz pour sécuriser l'attaque
            const MAX_RECORDING_DURATION: Duration = Duration::from_secs(40);

            let mut last_speculative_instant = Instant::now();
            let mut last_speculative_samples_dispatched = 0;
            let mut latest_transcribed_text = String::new();
            let mut latest_transcribed_samples_len = 0;
            let mut action_intent_detected: Option<&'static str> = None;

            let is_listening = true;
            while is_listening {
                if let Ok(AudioCommand::Stop) = cmd_rx.try_recv() {
                    let _ = event_tx.send(AgentEvent::StatusChanged(AgentStatus::Idle));
                    crate::set_mic_audio_level(0.0);
                    crate::audio_player::check_volume_watchdog();
                    break;
                }

                while let Ok(chunk) = audio_rx.try_recv() {
                    resampler.push_interleaved_f32(&chunk);
                }

                let mut new_16k = Vec::new();
                resampler.drain_resampled(&mut new_16k);

                if !new_16k.is_empty() {
                    // Annulation d'écho acoustique (AEC) et détection de double-parole (barge-in)
                    let aec_result = aec.process(&mut new_16k);
                    if aec_result.barge_in_detected {
                        let is_agent_speaking = crate::get_tts_audio_level() > 0.01
                            || crate::audio_player::get_or_init_audio_player().map_or(false, |p| p.is_playing());
                        if is_agent_speaking && last_barge_in_time.elapsed() >= Duration::from_millis(350) {
                            last_barge_in_time = Instant::now();
                            println!("[AEC] 🗣️ Barge-in détecté : interruption vocale naturelle de l'agent !");
                            crate::audio_player::stop_all_playback();
                            crate::audio_player::restore_volume_safeguard();
                            crate::local_llm::cancel_local_llm_generation();
                            crate::aec::clear_playback_reference();
                            aec.reset();
                            let _ = event_tx.send(AgentEvent::BargeInTriggered);
                        }
                    }

                    let sum_sq: f32 = new_16k.iter().map(|&s| s * s).sum();
                    let rms = (sum_sq / new_16k.len() as f32).sqrt();

                    if !speech_detected && !aec_result.is_reference_active {
                        // Moyenne glissante adaptative du bruit de fond hors parole avec constante de temps ajustée
                        let adapt_rate = if is_ventilator_assist_mode() {
                            0.02 // Lissage plus fort pour amortir le souffle cyclique du respirateur
                        } else {
                            0.05
                        };
                        noise_floor = noise_floor * 0.95 + rms * 0.05;
                    }
                    let dynamic_threshold = (noise_floor * 2.6).clamp(0.010, 0.038);

                    let mic_level = if rms > noise_floor {
                        ((rms - noise_floor) * 16.0).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    crate::set_mic_audio_level(mic_level);

                    if rms > dynamic_threshold {
                        if !speech_detected {
                            speech_detected = true;
                            start_recording_time = Instant::now();
                            let _ = event_tx.send(AgentEvent::TranscriptionPartial(
                                "Écoute de votre voix...".into(),
                            ));
                        }
                        last_speech_time = Instant::now();
                    }

                    if speech_detected {
                        audio_16k_buffer.extend_from_slice(&new_16k);
                    } else {
                        // Pré-tampon de 500 ms pour conserver le début de phrase
                        audio_16k_buffer.extend_from_slice(&new_16k);
                        if audio_16k_buffer.len() > PRE_ROLL_SAMPLES {
                            let overflow = audio_16k_buffer.len() - PRE_ROLL_SAMPLES;
                            audio_16k_buffer.drain(0..overflow);
                        }
                    }
                }

                // Dépouillement des résultats de décodage spéculatif en cours
                while let Ok((s_id, s_len, res)) = spec_res_rx.try_recv() {
                    if s_id == current_session {
                        if let Ok(text) = res {
                            let trimmed = text.trim();
                            if !trimmed.is_empty()
                                && trimmed.chars().any(|c| c.is_alphanumeric())
                                && !is_hallucination_or_noise(trimmed)
                            {
                                latest_transcribed_text = trimmed.to_string();
                                latest_transcribed_samples_len = s_len;
                                let _ = event_tx.send(AgentEvent::TranscriptionPartial(latest_transcribed_text.clone()));

                                // Préchauffage du routeur d'intention dès les premiers verbes d'action
                                if action_intent_detected.is_none() {
                                    if let Some(intent) = detect_action_intent_prefix(&latest_transcribed_text) {
                                        action_intent_detected = Some(intent);
                                        println!(
                                            "[Whisper Stream] ⚡ Verbe d'action détecté ('{intent}') dans \"{latest_transcribed_text}\" -> préchauffage anticipé"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                // Déclenchement spéculatif par fenêtres glissantes pendant la parole active (~450 ms)
                if speech_detected
                    && audio_16k_buffer.len() >= 3200
                    && audio_16k_buffer.len().saturating_sub(last_speculative_samples_dispatched) >= 2000
                    && last_speculative_instant.elapsed() >= Duration::from_millis(200)
                    && !is_spec_busy.load(Ordering::SeqCst)
                {
                    is_spec_busy.store(true, Ordering::SeqCst);
                    last_speculative_instant = Instant::now();
                    last_speculative_samples_dispatched = audio_16k_buffer.len();
                    let _ = spec_tx.send((current_session, audio_16k_buffer.clone()));
                }

                if speech_detected {
                    let silence_elapsed = last_speech_time.elapsed();
                    let total_elapsed = start_recording_time.elapsed();

                    let is_ventilator = is_ventilator_assist_mode();
                    let is_dictation = IS_DICTATION_ACTIVE.load(Ordering::Relaxed);
                    let silence_timeout = if is_ventilator {
                        // Tolérance accrue pour les cycles respiratoires mécaniques (pause inspiratoire de 800 à 1200 ms)
                        Duration::from_millis(1450)
                    } else if is_dictation {
                        Duration::from_millis(1300)
                    } else if action_intent_detected.is_some() {
                        // Pause raccourcie après un verbe d'action identifié pour une exécution ultra-rapide
                        Duration::from_millis(500)
                    } else if !latest_transcribed_text.is_empty() {
                        // Du texte a déjà été capté et affiché en direct
                        Duration::from_millis(700)
                    } else {
                        Duration::from_millis(1200)
                    };

                    if (silence_elapsed >= silence_timeout && audio_16k_buffer.len() >= 8000)
                        || total_elapsed >= MAX_RECORDING_DURATION
                    {
                        crate::set_mic_audio_level(0.0);

                        // Attente brève (max 250ms) si le worker spéculatif est sur le point d'achever son inférence
                        let wait_start = Instant::now();
                        while is_spec_busy.load(Ordering::SeqCst) && wait_start.elapsed() < Duration::from_millis(250) {
                            std::thread::sleep(Duration::from_millis(10));
                        }

                        while let Ok((s_id, s_len, res)) = spec_res_rx.try_recv() {
                            if s_id == current_session {
                                if let Ok(text) = res {
                                    let trimmed = text.trim();
                                    if !trimmed.is_empty()
                                        && trimmed.chars().any(|c| c.is_alphanumeric())
                                        && !is_hallucination_or_noise(trimmed)
                                    {
                                        latest_transcribed_text = trimmed.to_string();
                                        latest_transcribed_samples_len = s_len;
                                    }
                                }
                            }
                        }

                        // Si la transcription spéculative récente couvre l'audio parlé, réutilisation immédiate
                        let unharvested_samples = audio_16k_buffer.len().saturating_sub(latest_transcribed_samples_len);
                        let transcribe_res = if !latest_transcribed_text.is_empty() && unharvested_samples <= 16000 {
                            Ok(latest_transcribed_text.clone())
                        } else {
                            let _ = event_tx.send(AgentEvent::TranscriptionPartial(
                                "Finalisation...".into(),
                            ));
                            let mut guard = whisper_instance.lock().unwrap();
                            if let Some(ref mut whisper) = *guard {
                                whisper.transcribe(&audio_16k_buffer)
                            } else {
                                Err("Moteur Whisper non disponible.".to_string())
                            }
                        };

                        match transcribe_res {
                            Ok(text) if !text.trim().is_empty()
                                && text.chars().any(|c| c.is_alphanumeric())
                                && !is_hallucination_or_noise(&text) => {
                                let _ = event_tx.send(AgentEvent::VoicePromptReady(text));
                                break;
                            }
                            Ok(_) => {
                                speech_detected = false;
                                noise_floor = 0.004;
                                audio_16k_buffer.clear();
                                latest_transcribed_text.clear();
                                latest_transcribed_samples_len = 0;
                                last_speculative_samples_dispatched = 0;
                                action_intent_detected = None;
                                let _ = event_tx.send(AgentEvent::TranscriptionPartial(String::new()));
                            }
                            Err(err) => {
                                eprintln!("[Whisper] Erreur de transcription : {err}");
                                speech_detected = false;
                                noise_floor = 0.004;
                                audio_16k_buffer.clear();
                                latest_transcribed_text.clear();
                                latest_transcribed_samples_len = 0;
                                last_speculative_samples_dispatched = 0;
                                action_intent_detected = None;
                            }
                        }
                    }
                }

                std::thread::sleep(Duration::from_millis(10));
            }
            crate::set_mic_audio_level(0.0);
        }
    });
    cmd_tx
}

// ============================================================================
// 6. Gestion du sous-titrage en direct (Live Subtitles)
// ============================================================================

pub static LIVE_SUBTITLES_RUNNING: AtomicBool = AtomicBool::new(false);
pub static LIVE_SUBTITLES_TARGET: Mutex<Option<String>> = Mutex::new(None);

pub fn start_live_subtitles(target_window: Option<String>) {
    LIVE_SUBTITLES_RUNNING.store(true, Ordering::SeqCst);
    LIVE_SUBTITLES_DIARIZATION.store(true, Ordering::SeqCst);
    if let Ok(mut lock) = LIVE_SUBTITLES_TARGET.lock() {
        *lock = target_window;
    }
}

pub fn stop_live_subtitles() {
    LIVE_SUBTITLES_RUNNING.store(false, Ordering::SeqCst);
    if let Ok(mut lock) = LIVE_SUBTITLES_TARGET.lock() {
        *lock = None;
    }
}

pub fn is_live_subtitles_active() -> bool {
    LIVE_SUBTITLES_RUNNING.load(Ordering::SeqCst)
}

/// Indique si la cible demandée correspond à l'ensemble des sources (« Tous » / Système global)
pub fn is_all_sources_target(target: Option<&str>) -> bool {
    match target {
        None => true,
        Some(s) => {
            let t = s.trim().to_lowercase();
            t.is_empty()
                || t == "tous"
                || t == "all"
                || t == "alle"
                || t == "todos"
                || t == "tutti"
                || t == "все"
                || t == "すべて"
                || t == "全部"
                || t.starts_with("tous (")
                || t.starts_with("all (")
                || t.starts_with("alle (")
                || t.starts_with("todos (")
                || t.starts_with("tutti (")
                || t.starts_with("все (")
                || t == "__all__"
        }
    }
}

pub fn set_live_subtitles_target(target: Option<String>) {
    if let Ok(mut lock) = LIVE_SUBTITLES_TARGET.lock() {
        *lock = target;
    }
}

const FREQ_BANDS: [f32; 16] = [
    80.0, 150.0, 250.0, 400.0, 600.0, 850.0, 1200.0, 1600.0,
    2100.0, 2700.0, 3400.0, 4200.0, 5200.0, 6400.0, 7800.0, 9500.0,
];

fn compute_spectrum_16(samples: &[f32], sample_rate: f32, current: &mut [f32; 16]) {
    if samples.len() < 128 || sample_rate <= 0.0 {
        for b in current.iter_mut() {
            *b *= 0.82;
        }
        return;
    }
    let n = samples.len().min(512);
    let slice = &samples[samples.len() - n..];
    for (i, &center_f) in FREQ_BANDS.iter().enumerate() {
        let omega = 2.0 * std::f32::consts::PI * center_f / sample_rate;
        let mut sum_cos = 0.0f32;
        let mut sum_sin = 0.0f32;
        for (idx, &s) in slice.iter().enumerate() {
            let val = if s.is_finite() { s } else { 0.0 };
            let w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * idx as f32 / n as f32).cos());
            let ws = val * w;
            let angle = omega * idx as f32;
            sum_cos += ws * angle.cos();
            sum_sin += ws * angle.sin();
        }
        let mag = (sum_cos * sum_cos + sum_sin * sum_sin).sqrt() / (n as f32 * 0.15);
        let band_boost = 1.0 + (i as f32 * 0.18);
        let target = (mag * 2.5 * band_boost).clamp(0.0, 1.0);
        if target > current[i] {
            current[i] += (target - current[i]) * 0.65;
        } else {
            current[i] += (target - current[i]) * 0.25;
        }
    }
}

fn run_live_subtitles_loop(
    event_tx: Sender<AgentEvent>,
    whisper_instance: Arc<Mutex<Option<WhisperEngine>>>,
    is_model_ready: Arc<AtomicBool>,
) {
    while !is_model_ready.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(100));
    }

    struct LiveSubtitleTask {
        samples: Vec<f32>,
        translate: bool,
        diarize: bool,
        is_final: bool,
    }

    let (transcribe_tx, transcribe_rx) = channel::<LiveSubtitleTask>();
    let is_transcribing = Arc::new(AtomicBool::new(false));

    let mut diarizer = SpeakerDiarizer::new();
    let mut active_speaker_id: Option<usize> = None;
    // Worker dédié à l'inférence Whisper pour ne jamais bloquer la capture ni l'égaliseur
    {
        let whisper_instance = Arc::clone(&whisper_instance);
        let is_transcribing = Arc::clone(&is_transcribing);
        let event_tx_worker = event_tx.clone();
        std::thread::Builder::new()
            .name("live_subtitles_inference".to_string())
            .spawn(move || loop {
                let mut task = match transcribe_rx.recv() {
                    Ok(payload) => payload,
                    Err(_) => break,
                };
                // Coalescing immédiat : absorber toutes les requêtes en attente pour ne traiter que la plus récente
                if !task.is_final {
                    while let Ok(next) = transcribe_rx.try_recv() {
                        task = next;
                        if task.is_final {
                            break;
                        }
                    }
                }
                let LiveSubtitleTask { samples, translate, diarize, is_final } = task;
                {
                    let transcribe_res = {
                        let mut guard = whisper_instance.lock().unwrap();
                        if let Some(ref mut whisper) = *guard {
                            whisper.transcribe_multilingual(&samples, translate)
                        } else {
                            Err("Moteur Whisper non disponible.".to_string())
                        }
                    };
                    is_transcribing.store(false, Ordering::SeqCst);

                    if let Ok(text) = transcribe_res {
                        let mut trimmed = text.trim().to_string();
                        if !trimmed.is_empty()
                            && trimmed.chars().any(|c| c.is_alphanumeric())
                            && !is_hallucination_or_noise(&trimmed)
                        {
                            if diarize {
                                let has_sentence_ender = trimmed.ends_with('.')
                                    || trimmed.ends_with('!')
                                    || trimmed.ends_with('?')
                                    || trimmed.ends_with('…');
                                let can_create_speaker = is_final || has_sentence_ender;
                                let speaker_id = diarizer.identify_speaker_conditioned(&samples, can_create_speaker);
                                active_speaker_id = Some(speaker_id);
                                if is_final {
                                    // Réinitialiser le locuteur actif au terme du segment complet
                                    active_speaker_id = None;
                                }
                                trimmed = format!("[Locuteur #{speaker_id}] {trimmed}");
                            }
                            if translate && !trimmed.contains("🌐") {
                                trimmed = format!("{trimmed} 🌐");
                            }
                            let _ = event_tx_worker.send(AgentEvent::LiveSubtitleUpdate {
                                text: trimmed,
                                spectrum: [0.0; 16],
                                is_final,
                            });
                        } else if is_final {
                            let _ = event_tx_worker.send(AgentEvent::LiveSubtitleUpdate {
                                text: String::new(),
                                spectrum: [0.0; 16],
                                is_final: true,
                            });
                        }
                    }
                }
            })
            .expect("Échec lancement worker live_subtitles_inference");
    }

    loop {
        if !LIVE_SUBTITLES_RUNNING.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        }

        #[cfg(windows)]
        {
            let need_target = LIVE_SUBTITLES_TARGET.lock().map(|l| l.is_none()).unwrap_or(false);
            if need_target {
                // Énumération des fenêtres effectuée hors du verrou pour éviter tout blocage de l'UI
                    let user_wins = crate::window_util::list_user_windows();
                    let found = user_wins.iter()
                        .find(|(_, t)| {
                            let low = t.to_lowercase();
                            low.contains("youtube")
                                || low.contains("spotify")
                                || low.contains("twitch")
                                || low.contains("netflix")
                                || low.contains("deezer")
                                || low.contains("vlc")
                        })
                        .map(|(_, t)| t.clone())
                        .or_else(|| {
                            crate::window_util::find_best_browser_window(&user_wins, None)
                                .and_then(|h| user_wins.iter().find(|(win_h, _)| *win_h == h).map(|(_, t)| t.clone()))
                        });
                    if let Some(src) = found {
                    if let Ok(mut lock) = LIVE_SUBTITLES_TARGET.lock() {
                        *lock = Some(src);
                    }
                }
            }
        }

        let is_mic_source = {
            let lock = LIVE_SUBTITLES_TARGET.lock().ok();
            lock.as_ref().and_then(|l| l.as_deref()).map_or(false, |s| {
                let lower = s.to_lowercase();
                lower.contains("micro") || lower == "mic"
            })
        };

        // Construction résiliente du flux audio : microphone dédié ou loopback système
        let host = cpal::default_host();
        let (loopback_tx, loopback_rx) = channel::<Vec<f32>>();
        let mut stream_opt: Option<cpal::Stream> = None;
        let mut sample_rate = 44100;
        let mut channels = 2;
        let mut source_name = "Inconnu".to_string();

        if is_mic_source {
            if let Some(in_dev) = crate::devices::get_audio_input_device(&host) {
                source_name = in_dev.to_string();
                if let Ok(config) = in_dev.default_input_config() {
                    sample_rate = config.sample_rate();
                    channels = config.channels();
                    let fmt = config.sample_format();
                    let s_cfg: cpal::StreamConfig = config.into();
                    if let Some(s) = build_input_stream(&in_dev, &s_cfg, fmt, loopback_tx.clone()) {
                        if s.play().is_ok() {
                            stream_opt = Some(s);
                        }
                    }
                }
            }
        }

        // Stratégie de sélection de l'appareil de capture audio :
        // 1. (Linux/macOS uniquement) Recherche d'un appareil virtuel explicite (.monitor, BlackHole, etc.)
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if !is_mic_source {
        if let Ok(devices) = host.input_devices() {
            for device in devices {
                let name = device.to_string();
                    let lower_name = name.to_lowercase();
                    #[cfg(target_os = "linux")]
                    let is_match = lower_name.contains("monitor");
                    #[cfg(target_os = "macos")]
                    let is_match = lower_name.contains("blackhole") || lower_name.contains("soundflower") || lower_name.contains("loopback");

                    if is_match {
                        println!("[Audio] Périphérique de loopback détecté : {}", name);
                        if let Ok(config) = device.default_input_config() {
                            sample_rate = config.sample_rate();
                            channels = config.channels();
                            let fmt = config.sample_format();
                            let s_cfg: cpal::StreamConfig = config.into();
                            if let Some(s) = build_input_stream(&device, &s_cfg, fmt, loopback_tx.clone()) {
                                if s.play().is_ok() {
                                    source_name = name;
                                    stream_opt = Some(s);
                                    break;
                                }
                            }
                        }
                    }
            }
        }
        }

        // 2. (Windows) Capture loopback WASAPI directe sur le périphérique de sortie par défaut
        #[cfg(target_os = "windows")]
        if !is_mic_source && stream_opt.is_none() {
            if let Some(out_dev) = host.default_output_device() {
                source_name = out_dev.to_string();
                if let Ok(config) = out_dev.default_output_config() {
                    sample_rate = config.sample_rate();
                    channels = config.channels();
                    let fmt = config.sample_format();
                    let s_cfg: cpal::StreamConfig = config.into();
                    if let Some(s) = build_input_stream(&out_dev, &s_cfg, fmt, loopback_tx.clone()) {
                        if s.play().is_ok() {
                            stream_opt = Some(s);
                        }
                    }
                }
            }
        }

        // 3. Repli sur le microphone par défaut si aucune option de loopback n'a fonctionné
        if stream_opt.is_none() {
            if let Some(in_dev) = crate::devices::get_audio_input_device(&host) {
                source_name = in_dev.to_string();
                if let Ok(config) = in_dev.default_input_config() {
                    sample_rate = config.sample_rate();
                    channels = config.channels();
                    let fmt = config.sample_format();
                    let s_cfg: cpal::StreamConfig = config.into();
                    if let Some(s) = build_input_stream(&in_dev, &s_cfg, fmt, loopback_tx.clone()) {
                        if s.play().is_ok() {
                            stream_opt = Some(s);
                        }
                    }
                }
            }
        }

        let Some(stream) = stream_opt else {
            eprintln!("[Live Subtitles] Aucun flux audio disponible.");
            std::thread::sleep(Duration::from_millis(1000));
            continue;
        };

        println!("[Live Subtitles] Flux de capture actif sur '{}' ({} Hz, {} canaux).", source_name, sample_rate, channels);

        let mut resampler = ContinuousResampler::new(sample_rate, channels, 16000);
        let mut raw_mono_buffer: Vec<f32> = Vec::with_capacity(1024);
        let mut audio_16k_buffer: Vec<f32> = Vec::with_capacity(16000 * 10);
        let mut current_spectrum = [0.0f32; 16];
        let mut speech_detected = false;
        let mut last_sound_time = Instant::now();
        let mut speech_start = Instant::now();
        let mut last_spectrum_send = Instant::now();
        let mut last_transcribe_time = Instant::now();
        let mut last_dispatched_len = 0usize;
        let mut noise_floor: f32 = 0.005;

        while LIVE_SUBTITLES_RUNNING.load(Ordering::SeqCst) {
            // Détection du basculement à chaud de la source audio (Microphone <-> Système)
            let cur_is_mic = {
                let lock = LIVE_SUBTITLES_TARGET.lock().ok();
                lock.as_ref().and_then(|l| l.as_deref()).map_or(false, |s| {
                    let lower = s.to_lowercase();
                    lower.contains("micro") || lower == "mic"
                })
            };
            if cur_is_mic != is_mic_source {
                break;
            }
            while let Ok(chunk) = loopback_rx.try_recv() {
                let ch = channels as usize;
                for frame in chunk.chunks(ch) {
                    let mono: f32 = frame.iter().sum::<f32>() / ch as f32;
                    let clean_mono = if mono.is_finite() { mono } else { 0.0 };
                    raw_mono_buffer.push(clean_mono);
                }
                if raw_mono_buffer.len() > 1024 {
                    let overflow = raw_mono_buffer.len() - 1024;
                    raw_mono_buffer.drain(0..overflow);
                }
                resampler.push_interleaved_f32(&chunk);
            }

            compute_spectrum_16(&raw_mono_buffer, sample_rate as f32, &mut current_spectrum);

            if last_spectrum_send.elapsed() >= Duration::from_millis(25) {
                last_spectrum_send = Instant::now();
                if LIVE_SUBTITLES_RUNNING.load(Ordering::SeqCst) {
                    let _ = event_tx.send(AgentEvent::LiveSubtitleUpdate {
                        text: String::new(),
                        spectrum: current_spectrum,
                        is_final: false,
                    });
                }
            }

            let mut new_16k = Vec::new();
            resampler.drain_resampled(&mut new_16k);

            if !new_16k.is_empty() {
                let sum_sq: f32 = new_16k.iter().map(|&s| s * s).sum();
                let rms = (sum_sq / new_16k.len() as f32).sqrt();

                if !speech_detected {
                    noise_floor = noise_floor * 0.95 + rms * 0.05;
                }
                let voice_threshold = (noise_floor * 2.2).clamp(0.008, 0.032);

                if rms > voice_threshold {
                    if !speech_detected {
                        speech_detected = true;
                        speech_start = Instant::now();
                    }
                    last_sound_time = Instant::now();
                    audio_16k_buffer.extend_from_slice(&new_16k);
                } else if speech_detected {
                    audio_16k_buffer.extend_from_slice(&new_16k);
                }
            }

            if speech_detected {
                let silence_dur = last_sound_time.elapsed();
                let total_dur = speech_start.elapsed();
                let delta_samples = audio_16k_buffer.len().saturating_sub(last_dispatched_len);

                let has_natural_pause = silence_dur >= Duration::from_millis(280) && audio_16k_buffer.len() >= 4000;
                let max_duration_reached = (total_dur >= Duration::from_millis(1400) || audio_16k_buffer.len() >= 22400)
                    && audio_16k_buffer.len() >= 4000;
                let delta_ready = !has_natural_pause && !max_duration_reached && delta_samples >= 1200;

                // 1. Décodage incrémental spéculatif temps réel (< 80 ms, 2x plus réactif)
                if delta_ready
                    && !is_transcribing.load(Ordering::SeqCst)
                    && last_transcribe_time.elapsed() >= Duration::from_millis(75)
                {
                    last_transcribe_time = Instant::now();
                    last_dispatched_len = audio_16k_buffer.len();

                    let window_size = 22400; // Fenêtre glissante courte de 1.4s max
                    let transcribe_buf = if audio_16k_buffer.len() > window_size {
                        audio_16k_buffer[audio_16k_buffer.len() - window_size..].to_vec()
                    } else {
                        audio_16k_buffer.clone()
                    };

                    is_transcribing.store(true, Ordering::SeqCst);
                    let translate = is_live_subtitles_translate();
                    let diarize = is_live_subtitles_diarization();
                    let _ = transcribe_tx.send(LiveSubtitleTask {
                        samples: transcribe_buf,
                        translate,
                        diarize,
                        is_final: false,
                    });
                }

                // 2. Clôture de segment (pause naturelle ou découpage de phrase glissante)
                if (has_natural_pause || max_duration_reached)
                    && !is_transcribing.load(Ordering::SeqCst)
                {
                    let final_buf = audio_16k_buffer.clone();
                    if has_natural_pause {
                        speech_detected = false;
                        audio_16k_buffer.clear();
                        last_dispatched_len = 0;
                        noise_floor = 0.005;
                    } else if max_duration_reached {
                        // Masquage de phase (250 ms = 4000 échantillons à 16 kHz) lors du découpage glissant
                        let keep = 4000.min(audio_16k_buffer.len());
                        let drain_len = audio_16k_buffer.len() - keep;
                        audio_16k_buffer.drain(0..drain_len);
                        last_dispatched_len = keep;
                        speech_start = Instant::now();
                    }

                    is_transcribing.store(true, Ordering::SeqCst);
                    let translate = is_live_subtitles_translate();
                    let diarize = is_live_subtitles_diarization();
                    let _ = transcribe_tx.send(LiveSubtitleTask {
                        samples: final_buf,
                        translate,
                        diarize,
                        is_final: true,
                    });
                } else if audio_16k_buffer.len() > 22400 * 2 {
                    // Écrêter les données les plus anciennes
                    let overflow = audio_16k_buffer.len() - 22400;
                    audio_16k_buffer.drain(0..overflow);
                    last_dispatched_len = last_dispatched_len.saturating_sub(overflow);
                }
            }

            std::thread::sleep(Duration::from_millis(8));
        }

        drop(stream);
        println!("[Live Subtitles] Flux de capture loopback arrêté.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_continuous_resampler_downsample() {
        let mut resampler = ContinuousResampler::new(48000, 2, 16000);
        // Simule 480 frames stéréo (960 échantillons = 10 ms à 48 kHz)
        let input: Vec<f32> = (0..960).map(|i| ((i as f32) * 0.05).sin()).collect();
        resampler.push_interleaved_f32(&input);

        let mut output = Vec::new();
        resampler.drain_resampled(&mut output);

        assert!(!output.is_empty());
        assert!(output.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn test_is_hallucination_or_noise() {
        assert!(is_hallucination_or_noise("merci d'avoir regardé"));
        assert!(is_hallucination_or_noise("[Musique]"));
        assert!(is_hallucination_or_noise("  ...  "));
        assert!(!is_hallucination_or_noise("Ouvre Google Chrome"));
    }

    #[test]
    fn test_speaker_diarizer_native() {
        let mut diarizer = SpeakerDiarizer::new();
        // Synthétise une voix basse (110 Hz) et une voix aiguë (240 Hz)
        let sample_rate = 16000.0f32;
        let low_voice: Vec<f32> = (0..8000)
            .map(|i| (2.0 * std::f32::consts::PI * 110.0 * i as f32 / sample_rate).sin())
            .collect();
        let high_voice: Vec<f32> = (0..8000)
            .map(|i| (2.0 * std::f32::consts::PI * 240.0 * i as f32 / sample_rate).sin())
            .collect();

        let spk1 = diarizer.identify_speaker(&low_voice);
        let spk1_again = diarizer.identify_speaker(&low_voice);
        let spk2 = diarizer.identify_speaker(&high_voice);

        assert_eq!(spk1, spk1_again, "Le même locuteur doit conserver le même identifiant");
        assert_ne!(spk1, spk2, "Deux timbres/hauteurs distincts doivent obtenir des IDs différents");
    }

    #[test]
    fn test_speaker_diarizer_timbre_same_pitch() {
        let mut diarizer = SpeakerDiarizer::new();
        let sample_rate = 16000.0f32;
        // Deux voix à la MÊME fréquence fondamentale (150 Hz), mais avec des timbres et formants radicalement différents :
        // Voix 1 : timbre chaud / doux (harmoniques basses prépondérantes)
        let voice_warm: Vec<f32> = (0..8000)
            .map(|i| {
                let t = i as f32 / sample_rate;
                (2.0 * std::f32::consts::PI * 150.0 * t).sin()
                    + 0.5 * (2.0 * std::f32::consts::PI * 300.0 * t).sin()
            })
            .collect();
        // Voix 2 : timbre perçant / nasillard (harmoniques aiguës 4e, 6e et 8e dominantes)
        let voice_bright: Vec<f32> = (0..8000)
            .map(|i| {
                let t = i as f32 / sample_rate;
                (2.0 * std::f32::consts::PI * 150.0 * t).sin()
                    + 0.8 * (2.0 * std::f32::consts::PI * 600.0 * t).sin()
                    + 0.7 * (2.0 * std::f32::consts::PI * 1200.0 * t).sin()
                    + 0.6 * (2.0 * std::f32::consts::PI * 2400.0 * t).sin()
            })
            .collect();

        let spk_warm = diarizer.identify_speaker(&voice_warm);
        let spk_bright = diarizer.identify_speaker(&voice_bright);

        assert_ne!(spk_warm, spk_bright, "Deux timbres différents à la même fréquence F0 doivent être distingués");
    }

    #[test]
    fn test_speaker_pitch_guardrail() {
        let mut diarizer = SpeakerDiarizer::new();
        let sample_rate = 16000.0f32;
        let male_voice: Vec<f32> = (0..8000)
            .map(|i| (2.0 * std::f32::consts::PI * 115.0 * i as f32 / sample_rate).sin())
            .collect();
        let female_voice: Vec<f32> = (0..8000)
            .map(|i| (2.0 * std::f32::consts::PI * 210.0 * i as f32 / sample_rate).sin())
            .collect();

        let spk_male = diarizer.identify_speaker(&male_voice);
        let spk_female = diarizer.identify_speaker(&female_voice);
        assert_ne!(spk_male, spk_female, "Un écart de F0 > 4 demi-tons doit empêcher l'assimilation");
    }
}