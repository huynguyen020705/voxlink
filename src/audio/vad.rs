//! Voice Activity Detection (VAD), Push-to-Talk (PTT), Auto Gain Control (AGC),
//! and RNNoise denoising.

use nnnoiseless::DenoiseState;

use crate::protocol::FRAME_SAMPLES;

/// Hangover duration in 20 ms frames (~240 ms) so word tails aren't clipped.
const VAD_HANGOVER_FRAMES: u8 = 12;

/// Selectable Push-to-Talk key bindings (mapped to Windows virtual-key codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PttKey {
    V,
    LeftAlt,
    CapsLock,
    MouseX1,
    MouseX2,
}

impl PttKey {
    pub const ALL: [PttKey; 5] = [
        Self::V,
        Self::LeftAlt,
        Self::CapsLock,
        Self::MouseX1,
        Self::MouseX2,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::V => "V",
            Self::LeftAlt => "Left Alt",
            Self::CapsLock => "Caps Lock",
            Self::MouseX1 => "Mouse 4 (Back)",
            Self::MouseX2 => "Mouse 5 (Forward)",
        }
    }

    pub fn vkey(self) -> i32 {
        match self {
            Self::V => 0x56,        // VK_V
            Self::LeftAlt => 0xA4,  // VK_LMENU
            Self::CapsLock => 0x14, // VK_CAPITAL
            Self::MouseX1 => 0x05,  // VK_XBUTTON1
            Self::MouseX2 => 0x06,  // VK_XBUTTON2
        }
    }

    pub fn from_vkey(vkey: i32) -> Self {
        match vkey {
            0xA4 => Self::LeftAlt,
            0x14 => Self::CapsLock,
            0x05 => Self::MouseX1,
            0x06 => Self::MouseX2,
            _ => Self::V,
        }
    }
}

/// Polls whether a virtual key is currently pressed globally on Windows
/// so Push-to-Talk works even while gaming in fullscreen/borderless apps.
pub fn is_vkey_pressed(vkey: i32) -> bool {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetAsyncKeyState(vkey: i32) -> i16;
        }
        // High-order bit indicates key is currently down.
        unsafe { (GetAsyncKeyState(vkey) as u16 & 0x8000) != 0 }
    }
    #[cfg(not(windows))]
    {
        let _ = vkey;
        false
    }
}

/// Soft knee limiter preventing harsh digital clipping while keeping loud speech intact.
fn soft_limit_frame(frame: &mut [f32; FRAME_SAMPLES]) {
    const KNEE: f32 = 0.85;
    const HEADROOM: f32 = 0.13; // ceiling = 0.98
    for sample in frame.iter_mut() {
        let abs = sample.abs();
        if abs > KNEE {
            let sign = sample.signum();
            let excess = (abs - KNEE) / HEADROOM;
            *sample = sign * (KNEE + HEADROOM * excess.tanh());
        }
    }
}

/// Discord/WebRTC-style automatic gain control for quiet Windows WASAPI microphones.
///
/// Targets ~`-14.9 dBFS` (`0.18` RMS) during active speech while avoiding boosting room hiss
/// below the noise floor (`0.004` RMS).
pub struct AutoGainControl {
    gain: f32,
    target_rms: f32,
    min_gain: f32,
    max_gain: f32,
    noise_floor_rms: f32,
}

impl AutoGainControl {
    pub fn new() -> Self {
        Self {
            gain: 2.0,
            target_rms: 0.18,
            min_gain: 0.5,
            max_gain: 12.0,
            noise_floor_rms: 0.004,
        }
    }

    pub fn process(&mut self, frame: &mut [f32; FRAME_SAMPLES]) {
        let mut sum_sq = 0.0_f32;
        let mut peak = 0.0_f32;
        for &s in frame.iter() {
            sum_sq += s * s;
            let a = s.abs();
            if a > peak {
                peak = a;
            }
        }
        let rms = (sum_sq / FRAME_SAMPLES as f32).sqrt();

        if rms >= self.noise_floor_rms {
            let mut desired = (self.target_rms / rms).clamp(self.min_gain, self.max_gain);
            if peak > 1e-5 {
                let peak_cap = (1.25 / peak).clamp(self.min_gain, self.max_gain);
                desired = desired.min(peak_cap);
            }
            // Fast attack when reducing gain (shouting), smooth release when boosting.
            let alpha = if desired < self.gain { 0.45 } else { 0.12 };
            self.gain += alpha * (desired - self.gain);
        } else {
            // During silence, gently relax toward baseline without amplifying background hiss.
            self.gain += 0.03 * (2.0 - self.gain);
        }

        let g = self.gain;
        for s in frame.iter_mut() {
            *s *= g;
        }
    }
}

/// Processes 20 ms (960-sample) mono capture frames through manual mic gain, AGC,
/// optional RNNoise, and computes smoothed RMS level + VAD / Push-to-Talk transmit gating.
pub struct AudioPreprocessor {
    denoiser: Box<DenoiseState<'static>>,
    agc: AutoGainControl,
    smoothed_level: f32,
    hangover_left: u8,
    rnnoise_in: [f32; DenoiseState::FRAME_SIZE],
    rnnoise_out: [f32; DenoiseState::FRAME_SIZE],
}

impl AudioPreprocessor {
    pub fn new() -> Self {
        Self {
            denoiser: DenoiseState::new(),
            agc: AutoGainControl::new(),
            smoothed_level: 0.0,
            hangover_left: 0,
            rnnoise_in: [0.0; DenoiseState::FRAME_SIZE],
            rnnoise_out: [0.0; DenoiseState::FRAME_SIZE],
        }
    }

    /// Processes `frame` in-place (applying mic gain, optional AGC, soft limiter, and optional RNNoise).
    /// Returns `(should_transmit, normalized_level)`.
    #[allow(clippy::too_many_arguments)]
    pub fn process_frame(
        &mut self,
        frame: &mut [f32; FRAME_SAMPLES],
        mic_gain: f32,
        agc_enabled: bool,
        noise_suppression: bool,
        vad_threshold: f32,
        mic_muted: bool,
        ptt_active: Option<bool>,
    ) -> (bool, f32) {
        if mic_muted {
            self.smoothed_level *= 0.6;
            self.hangover_left = 0;
            return (false, self.smoothed_level);
        }

        // 1. Apply manual mic input gain (0%..=400%).
        let gain = mic_gain.clamp(0.0, 4.0);
        if (gain - 1.0).abs() > 1e-4 {
            for s in frame.iter_mut() {
                *s *= gain;
            }
        }

        // 2. Run AGC BEFORE RNNoise so quiet mics aren't mistaken for noise and suppressed.
        if agc_enabled {
            self.agc.process(frame);
        }

        // 3. Soft-limit peaks before RNNoise/codec to keep speech clean.
        soft_limit_frame(frame);

        if noise_suppression {
            // RNNoise operates on 480-sample (10ms) frames scaled to 16-bit PCM range [-32768, 32767].
            for chunk in frame.chunks_exact_mut(DenoiseState::FRAME_SIZE) {
                for (dst, &src) in self.rnnoise_in.iter_mut().zip(chunk.iter()) {
                    *dst = (src * 32768.0).clamp(-32768.0, 32767.0);
                }
                let _vad_prob = self
                    .denoiser
                    .process_frame(&mut self.rnnoise_out, &self.rnnoise_in);
                for (dst, &src) in chunk.iter_mut().zip(self.rnnoise_out.iter()) {
                    *dst = (src / 32768.0).clamp(-1.0, 1.0);
                }
            }
            soft_limit_frame(frame);
        }

        // Compute normalized RMS mic level for meter & VAD threshold comparison.
        let sum_sq: f32 = frame.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / FRAME_SAMPLES as f32).sqrt();
        let perceptual_level = (rms * 2.5).clamp(0.0, 1.0);

        // Fast attack, smooth release for UI meter readability.
        if perceptual_level > self.smoothed_level {
            self.smoothed_level = 0.65 * perceptual_level + 0.35 * self.smoothed_level;
        } else {
            self.smoothed_level = 0.20 * perceptual_level + 0.80 * self.smoothed_level;
        }

        let transmit = match ptt_active {
            Some(held) => {
                self.hangover_left = 0;
                held
            }
            None => {
                if perceptual_level >= vad_threshold {
                    self.hangover_left = VAD_HANGOVER_FRAMES;
                    true
                } else if self.hangover_left > 0 {
                    self.hangover_left -= 1;
                    true
                } else {
                    false
                }
            }
        };

        (transmit, self.smoothed_level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnnoise_2x480_produces_finite_bounded_output() {
        let mut pre = AudioPreprocessor::new();
        let mut frame = [0.0_f32; FRAME_SAMPLES];
        for (i, s) in frame.iter_mut().enumerate() {
            *s = 0.25 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin();
        }
        let (tx, level) = pre.process_frame(&mut frame, 1.0, true, true, 0.05, false, None);
        assert!(frame.iter().all(|s| s.is_finite() && *s >= -1.0 && *s <= 1.0));
        assert!(level >= 0.0 && level <= 1.0);
        let _ = tx;
    }

    #[test]
    fn vad_hangover_keeps_speech_tail_open() {
        let mut pre = AudioPreprocessor::new();
        let mut loud = [0.3_f32; FRAME_SAMPLES];
        let (tx1, _) = pre.process_frame(&mut loud, 1.0, false, false, 0.1, false, None);
        assert!(tx1);

        let mut silence = [0.0_f32; FRAME_SAMPLES];
        for _ in 0..VAD_HANGOVER_FRAMES {
            let (tx, _) = pre.process_frame(&mut silence, 1.0, false, false, 0.1, false, None);
            assert!(tx);
        }
        let (tx_after, _) = pre.process_frame(&mut silence, 1.0, false, false, 0.1, false, None);
        assert!(!tx_after);
    }

    #[test]
    fn agc_boosts_quiet_voice_without_clipping() {
        let mut pre = AudioPreprocessor::new();
        let mut frame = [0.0_f32; FRAME_SAMPLES];
        for _ in 0..25 {
            for (i, s) in frame.iter_mut().enumerate() {
                *s = 0.02 * (2.0 * std::f32::consts::PI * 250.0 * i as f32 / 48_000.0).sin();
            }
            pre.process_frame(&mut frame, 1.0, true, false, 0.05, false, None);
        }
        let rms = (frame.iter().map(|&s| s * s).sum::<f32>() / FRAME_SAMPLES as f32).sqrt();
        assert!(rms > 0.10, "expected AGC to boost quiet voice RMS > 0.10, got {rms}");
        assert!(frame.iter().all(|&s| s.abs() <= 1.0));
    }

    #[test]
    fn agc_does_not_boost_silence_noise_floor() {
        let mut pre = AudioPreprocessor::new();
        let mut frame = [0.0_f32; FRAME_SAMPLES];
        for _ in 0..30 {
            for (i, s) in frame.iter_mut().enumerate() {
                *s = 0.0005 * (2.0 * std::f32::consts::PI * 100.0 * i as f32 / 48_000.0).sin();
            }
            pre.process_frame(&mut frame, 1.0, true, false, 0.08, false, None);
        }
        let rms = (frame.iter().map(|&s| s * s).sum::<f32>() / FRAME_SAMPLES as f32).sqrt();
        assert!(rms < 0.01, "silence/noise floor should stay quiet, got {rms}");
    }
}
