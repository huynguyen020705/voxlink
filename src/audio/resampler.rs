//! Stateful streaming linear resampler and multi-channel mono downmix helpers.

/// Stateful linear interpolation resampler for real-time voice streams.
///
/// Uses a zero-allocation pass-through fast path when `src_rate == dst_rate`.
pub struct LinearResampler {
    src_rate: u32,
    dst_rate: u32,
    phase: f64,
    prev_sample: f32,
    has_prev: bool,
}

impl LinearResampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        Self {
            src_rate: src_rate.max(1),
            dst_rate: dst_rate.max(1),
            phase: 0.0,
            prev_sample: 0.0,
            has_prev: false,
        }
    }

    pub fn set_rates(&mut self, src_rate: u32, dst_rate: u32) {
        let src_rate = src_rate.max(1);
        let dst_rate = dst_rate.max(1);
        if self.src_rate != src_rate || self.dst_rate != dst_rate {
            self.src_rate = src_rate;
            self.dst_rate = dst_rate;
            self.phase = 0.0;
            self.prev_sample = 0.0;
            self.has_prev = false;
        }
    }

    /// Resamples mono `input` samples and appends them into `output`.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if self.src_rate == self.dst_rate {
            output.extend_from_slice(input);
            self.prev_sample = *input.last().unwrap_or(&0.0);
            self.has_prev = true;
            return;
        }

        if !self.has_prev {
            self.prev_sample = input[0];
            self.has_prev = true;
        }

        let step = self.src_rate as f64 / self.dst_rate as f64;
        let len = input.len() as f64;

        while self.phase < len {
            let idx = self.phase.floor() as isize;
            let frac = (self.phase - idx as f64) as f32;

            let s0 = if idx <= 0 {
                self.prev_sample
            } else {
                input[(idx - 1) as usize]
            };
            let s1 = input[idx.clamp(0, (input.len() - 1) as isize) as usize];
            output.push(s0 + (s1 - s0) * frac);

            self.phase += step;
        }

        self.phase -= len;
        self.prev_sample = *input.last().unwrap_or(&0.0);
    }
}

/// Downmixes interleaved multi-channel PCM samples into mono `dst`.
pub fn downmix_interleaved_to_mono(interleaved: &[f32], channels: usize, dst: &mut Vec<f32>) {
    let ch = channels.max(1);
    if ch == 1 {
        dst.extend_from_slice(interleaved);
        return;
    }
    let inv = 1.0 / ch as f32;
    for frame in interleaved.chunks_exact(ch) {
        let sum: f32 = frame.iter().copied().sum();
        dst.push(sum * inv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_44100_to_48000_produces_expected_sample_count() {
        let mut resampler = LinearResampler::new(44_100, 48_000);
        // 1 second of 440 Hz sine wave at 44.1 kHz
        let input: Vec<f32> = (0..44_100)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin())
            .collect();
        let mut out = Vec::new();
        for chunk in input.chunks(441) {
            resampler.process(chunk, &mut out);
        }
        let diff = (out.len() as isize - 48_000).abs();
        assert!(diff <= 4, "expected ~48000 samples, got {}", out.len());
    }

    #[test]
    fn resampler_passthrough_is_exact() {
        let mut resampler = LinearResampler::new(48_000, 48_000);
        let input = [0.1_f32, -0.5, 0.75, 0.0];
        let mut out = Vec::new();
        resampler.process(&input, &mut out);
        assert_eq!(out, input);
    }
}
