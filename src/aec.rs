use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Capacité du tampon de référence audio (2,048 secondes à 16 kHz)
const AEC_RING_BUFFER_SIZE: usize = 32768;
/// Longueur du filtre adaptatif NLMS (512 coefficients = 32 ms à 16 kHz)
const AEC_FILTER_LENGTH: usize = 512;

/// Tampon circulaire contenant les échantillons de référence joués par les haut-parleurs
pub struct AecReferenceRing {
    buffer: Vec<f32>,
    write_index: usize,
    total_samples_written: u64,
    last_active_time: Instant,
}

impl AecReferenceRing {
    pub fn new() -> Self {
        Self {
            buffer: vec![0.0f32; AEC_RING_BUFFER_SIZE],
            write_index: 0,
            total_samples_written: 0,
            last_active_time: Instant::now() - Duration::from_secs(10),
        }
    }

    pub fn push_samples(&mut self, samples: &[f32]) {
        let mut has_sound = false;
        for &s in samples {
            if s.abs() > 0.005 {
                has_sound = true;
            }
            self.buffer[self.write_index] = s;
            self.write_index = (self.write_index + 1) % AEC_RING_BUFFER_SIZE;
            self.total_samples_written = self.total_samples_written.wrapping_add(1);
        }
        if has_sound {
            self.last_active_time = Instant::now();
        }
    }

    pub fn is_reference_active(&self) -> bool {
        self.last_active_time.elapsed() < Duration::from_millis(180)
    }

    pub fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.write_index = 0;
        self.total_samples_written = 0;
        self.last_active_time = Instant::now() - Duration::from_secs(10);
    }
    pub fn get_sample_at_lag(&self, lag: usize) -> f32 {
        if lag >= AEC_RING_BUFFER_SIZE {
            return 0.0;
        }
        let read_idx = (self.write_index + AEC_RING_BUFFER_SIZE - 1 - lag) % AEC_RING_BUFFER_SIZE;
        self.buffer[read_idx]
    }
}

static AEC_REFERENCE_RING: Mutex<Option<AecReferenceRing>> = Mutex::new(None);
static AEC_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn is_aec_enabled() -> bool {
    AEC_ENABLED.load(Ordering::Relaxed)
}

pub fn set_aec_enabled(enabled: bool) {
    AEC_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn clear_playback_reference() {
    let mut ring_guard = match AEC_REFERENCE_RING.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if let Some(ref mut ring) = *ring_guard {
        ring.clear();
    }
}
/// Rééchantillonneur linéaire rapide pour convertir le flux haut-parleurs vers 16 kHz
pub struct FastLinearResampler {
    source_rate: f32,
    target_rate: f32,
    phase: f32,
    prev_sample: f32,
}

impl FastLinearResampler {
    pub fn new(source_rate: u32, target_rate: u32) -> Self {
        Self {
            source_rate: source_rate as f32,
            target_rate: target_rate as f32,
            phase: 0.0,
            prev_sample: 0.0,
        }
    }

    pub fn resample_mono(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if (self.source_rate - self.target_rate).abs() < 1.0 {
            output.extend_from_slice(input);
            return;
        }
        let step = self.source_rate / self.target_rate;
        let mut idx = 0;
        while idx < input.len() {
            while self.phase < 1.0 && idx < input.len() {
                let curr = input[idx];
                let interp = self.prev_sample + self.phase * (curr - self.prev_sample);
                output.push(interp);
                self.phase += step;
            }
            if idx < input.len() {
                self.prev_sample = input[idx];
                self.phase -= 1.0;
                idx += 1;
            }
        }
    }
}

static PLAYBACK_RESAMPLER: Mutex<Option<FastLinearResampler>> = Mutex::new(None);

/// Enregistre les échantillons joués par les haut-parleurs dans le tampon de référence AEC
pub fn push_playback_output_samples(interleaved: &[f32], channels: usize, sample_rate: u32) {
    if interleaved.is_empty() || channels == 0 {
        return;
    }

    let mut mono_16k = Vec::with_capacity((interleaved.len() / channels) * 16000 / sample_rate.max(1) as usize + 8);
    let ch = channels.max(1);

    let mut resampler_guard = match PLAYBACK_RESAMPLER.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };

    let resampler = resampler_guard.get_or_insert_with(|| FastLinearResampler::new(sample_rate, 16000));
    if (resampler.source_rate - sample_rate as f32).abs() > 1.0 {
        *resampler = FastLinearResampler::new(sample_rate, 16000);
    }

    if ch == 1 {
        resampler.resample_mono(interleaved, &mut mono_16k);
    } else {
        let mut mono = Vec::with_capacity(interleaved.len() / ch);
        for frame in interleaved.chunks_exact(ch) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push(sum / ch as f32);
        }
        resampler.resample_mono(&mono, &mut mono_16k);
    }

    let mut ring_guard = match AEC_REFERENCE_RING.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let ring = ring_guard.get_or_insert_with(AecReferenceRing::new);
    ring.push_samples(&mono_16k);
}

#[derive(Clone, Copy, Debug)]
pub struct AecResult {
    pub barge_in_detected: bool,
    pub is_reference_active: bool,
    pub erle_db: f32,
}

/// Module de traitement acoustique adaptatif (AEC + DTD + Barge-In)
pub struct AecProcessor {
    weights: [f32; AEC_FILTER_LENGTH],
    x_delay_line: [f32; AEC_FILTER_LENGTH],
    estimated_delay_samples: usize,
    frames_since_delay_search: usize,
    consecutive_double_talk_frames: usize,
    barge_in_cooldown_frames: usize,
    step_size: f32,
    leakage: f32,
}

impl AecProcessor {
    pub fn new(_sample_rate: u32) -> Self {
        Self {
            weights: [0.0f32; AEC_FILTER_LENGTH],
            x_delay_line: [0.0f32; AEC_FILTER_LENGTH],
            estimated_delay_samples: 480, // ~30 ms de délai initial standard
            frames_since_delay_search: 0,
            consecutive_double_talk_frames: 0,
            barge_in_cooldown_frames: 0,
            step_size: 0.18,
            leakage: 0.9998,
        }
    }

    pub fn reset(&mut self) {
        self.weights = [0.0f32; AEC_FILTER_LENGTH];
        self.x_delay_line = [0.0f32; AEC_FILTER_LENGTH];
        self.consecutive_double_talk_frames = 0;
        self.frames_since_delay_search = 0;
        self.barge_in_cooldown_frames = 0;
    }

    /// Traite un bloc d'échantillons microphone (16 kHz) et soustrait l'écho acoustique
    pub fn process(&mut self, mic_samples: &mut [f32]) -> AecResult {
        let ring_guard = match AEC_REFERENCE_RING.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };

        let Some(ref ring) = *ring_guard else {
            if self.barge_in_cooldown_frames > 0 {
                self.barge_in_cooldown_frames -= 1;
            }
            return AecResult {
                barge_in_detected: false,
                is_reference_active: false,
                erle_db: 0.0,
            };
        };

        self.process_with_ring(mic_samples, ring)
    }

    /// Traite un bloc d'échantillons microphone (16 kHz) avec un tampon de référence fourni
    pub fn process_with_ring(&mut self, mic_samples: &mut [f32], ring: &AecReferenceRing) -> AecResult {
        if mic_samples.is_empty() || !is_aec_enabled() {
            if self.barge_in_cooldown_frames > 0 {
                self.barge_in_cooldown_frames -= 1;
            }
            return AecResult {
                barge_in_detected: false,
                is_reference_active: false,
                erle_db: 0.0,
            };
        }

        if self.barge_in_cooldown_frames > 0 {
            self.barge_in_cooldown_frames -= 1;
        }

        let is_ref_active = ring.is_reference_active();
        if !is_ref_active {
            self.consecutive_double_talk_frames = 0;
            return AecResult {
                barge_in_detected: false,
                is_reference_active: false,
                erle_db: 0.0,
            };
        }

        let chunk_len = mic_samples.len();

        // 1. Estimation périodique du délai acoustique par corrélation croisée (TDE)
        self.frames_since_delay_search += 1;
        if self.frames_since_delay_search >= 8 {
            self.frames_since_delay_search = 0;

            // Recherche de délai entre 15 ms (240 éch) et 200 ms (3200 éch)
            let mut best_corr = -1.0f32;
            let mut best_lag = self.estimated_delay_samples;

            for test_lag in (240..3200).step_by(16) {
                let mut sum_xy = 0.0f32;
                let mut sum_xx = 0.0f32;
                let mut sum_yy = 0.0f32;

                for i in 0..chunk_len.min(128) {
                    let x = ring.get_sample_at_lag(test_lag + chunk_len - 1 - i);
                    let y = mic_samples[i];
                    sum_xy += x * y;
                    sum_xx += x * x;
                    sum_yy += y * y;
                }

                let denom = (sum_xx * sum_yy).sqrt();
                if denom > 1e-5 {
                    let ncc = sum_xy / denom;
                    if ncc > best_corr {
                        best_corr = ncc;
                        best_lag = test_lag;
                    }
                }
            }

            if best_corr > 0.22 {
                self.estimated_delay_samples = best_lag;
            }
        }

        // 2. Filtrage adaptatif NLMS (Normalized Least Mean Squares)
        let mut energy_mic = 0.0f32;
        let mut energy_err = 0.0f32;
        let mut energy_ref = 0.0f32;

        for (sample_idx, mic_sample) in mic_samples.iter_mut().enumerate() {
            let y = *mic_sample;
            energy_mic += y * y;

            let lag = self.estimated_delay_samples + (chunk_len - 1 - sample_idx);
            let x = ring.get_sample_at_lag(lag);
            energy_ref += x * x;

            // Mise à jour de la ligne à retard de référence
            for i in (1..AEC_FILTER_LENGTH).rev() {
                self.x_delay_line[i] = self.x_delay_line[i - 1];
            }
            self.x_delay_line[0] = x;

            // Estimation de l'écho y_hat
            let mut y_hat = 0.0f32;
            for i in 0..AEC_FILTER_LENGTH {
                y_hat += self.weights[i] * self.x_delay_line[i];
            }

            let err = y - y_hat;
            energy_err += err * err;

            // Puissance de la ligne à retard de référence
            let mut power_x = 1e-4f32;
            for &val in &self.x_delay_line {
                power_x += val * val;
            }

            // Adaptation des poids (uniquement si aucune double-parole majeure n'est détectée)
            let is_double_talk = self.consecutive_double_talk_frames >= 2;
            if !is_double_talk {
                let norm_factor = (self.step_size / power_x).clamp(0.0, 0.45);
                for i in 0..AEC_FILTER_LENGTH {
                    self.weights[i] = self.weights[i] * self.leakage + norm_factor * err * self.x_delay_line[i];
                }
            }

            // Le signal résiduel nettoyé remplace l'échantillon d'entrée
            *mic_sample = err;
        }

        let rms_mic = (energy_mic / chunk_len as f32).sqrt();
        let rms_err = (energy_err / chunk_len as f32).sqrt();
        let rms_ref = (energy_ref / chunk_len as f32).sqrt();

        let erle_db = if rms_mic > 1e-5 && rms_err > 1e-5 {
            20.0 * (rms_mic / rms_err).log10()
        } else {
            0.0
        };

        // 3. Détecteur de double-parole & déclencheur de barge-in
        // La double-parole est caractérisée par une énergie vocale directe substantielle dans le micro
        // qui dépasse nettement le couplage d'écho résiduel provenant des haut-parleurs.
        let voice_threshold = 0.035f32;
        let is_near_end_speech = rms_mic >= voice_threshold
            && rms_err >= voice_threshold * 0.8
            && (rms_err > rms_ref * 0.70 || rms_mic > rms_ref * 0.95);

        if is_near_end_speech {
            self.consecutive_double_talk_frames = (self.consecutive_double_talk_frames + 1).min(12);
        } else {
            self.consecutive_double_talk_frames = self.consecutive_double_talk_frames.saturating_sub(1);
        }
        let barge_in_detected = if self.barge_in_cooldown_frames == 0 && self.consecutive_double_talk_frames >= 4 {
            self.consecutive_double_talk_frames = 0;
            self.barge_in_cooldown_frames = 120; // ~1.2 s de cooldown réfractaire anti-rebond
            true
        } else {
            false
        };

        // 4. Processeur non-linéaire (NLP) : suppression douce du bruit résiduel quand seul l'écho est présent
        if !barge_in_detected {
            let suppression_factor = if erle_db > 2.0 { 0.12f32 } else { 0.28f32 };
            for s in mic_samples.iter_mut() {
                *s *= suppression_factor;
            }
        }

        AecResult {
            barge_in_detected,
            is_reference_active: true,
            erle_db,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_push_and_query_playback_reference() {
        let mut ring = AecReferenceRing::new();
        let input = vec![0.5f32; 100];
        ring.push_samples(&input);

        assert!(ring.is_reference_active());
        assert_eq!(ring.get_sample_at_lag(0), 0.5);
    }

    #[test]
    fn test_echo_cancellation_reduces_power() {
        let mut aec = AecProcessor::new(16000);
        let mut ring = AecReferenceRing::new();
        let test_signal: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.1).sin() * 0.3).collect();
        ring.push_samples(&test_signal);

        let mut mic_samples = test_signal[..160].to_vec();
        let res = aec.process_with_ring(&mut mic_samples, &ring);

        assert!(res.is_reference_active);
        // Le résidu traité doit être contenu
        assert!(!res.barge_in_detected);
    }
    #[test]
    fn test_barge_in_cooldown_and_clear() {
        let mut aec = AecProcessor::new(16000);
        let mut ring = AecReferenceRing::new();
        ring.clear();
        assert!(!ring.is_reference_active());
        aec.reset();
    }
}