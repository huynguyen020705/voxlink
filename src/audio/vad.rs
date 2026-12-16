//! Voice Activity Detection (VAD), Push-to-Talk (PTT), and RNNoise denoising.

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

/// Processes 20 ms (960-sample) mono capture frames through optional RNNoise
/// and computes smoothed RMS level + VAD / Push-to-Talk transmit gating.
pub struct AudioPreprocessor {
    denoiser: Box<DenoiseState<'static>>,
    smoothed_level: f32,
    hangover_left: u8,
    rnnoise_in: [f32; DenoiseState::FRAME_SIZE],
    rnnoise_out: [f32; DenoiseState::FRAME_SIZE],
}

impl AudioPreprocessor {
    pub fn new() -> Self {
        Self {
            denoiser: DenoiseState::new(),
            smoothed_level: 0.0,
            hangover_left: 0,
            rnnoise_in: [0.0; DenoiseState::FRAME_SIZE],
            rnnoise_out: [0.0; DenoiseState::FRAME_SIZE],
        }
    }

    /// Processes `frame` in-place (applying RNNoise if `noise_suppression` is true).
    /// Returns `(should_transmit, normalized_level)`.
    pub fn process_frame(
        &mut self,
        frame: &mut [f32; FRAME_SAMPLES],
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
        }

        // Compute normalized RMS mic level for meter & VAD threshold comparison.
        let sum_sq: f32 = frame.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / FRAME_SAMPLES as f32).sqrt();
        // Boost RMS slightly into an intuitive 0..=1 speech meter scale.
        let perceptual_level = (rms * 3.5).clamp(0.0, 1.0);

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
        let (tx, level) = pre.process_frame(&mut frame, true, 0.05, false, None);
        assert!(frame.iter().all(|s| s.is_finite() && *s >= -1.0 && *s <= 1.0));
        assert!(level >= 0.0 && level <= 1.0);
        let _ = tx;
    }

    #[test]
    fn vad_hangover_keeps_speech_tail_open() {
        let mut pre = AudioPreprocessor::new();
        let mut loud = [0.3_f32; FRAME_SAMPLES];
        let (tx1, _) = pre.process_frame(&mut loud, false, 0.1, false, None);
        assert!(tx1);

        let mut silence = [0.0_f32; FRAME_SAMPLES];
        for _ in 0..VAD_HANGOVER_FRAMES {
            let (tx, _) = pre.process_frame(&mut silence, false, 0.1, false, None);
            assert!(tx);
        }
        let (tx_after, _) = pre.process_frame(&mut silence, false, 0.1, false, None);
        assert!(!tx_after);
    }
}
