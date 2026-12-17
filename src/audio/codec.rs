//! Voice codec abstraction: pure-Rust IMA-ADPCM (default) and optional Opus (`--features opus`).

use bytes::Bytes;

use crate::protocol::{CodecId, FRAME_SAMPLES};

/// Human-readable label of the active transmit codec shown in the UI.
pub fn active_codec_label() -> &'static str {
    #[cfg(feature = "opus")]
    {
        "Opus 48kHz VoIP (40 kbps)"
    }
    #[cfg(not(feature = "opus"))]
    {
        "IMA-ADPCM 48kHz (Pure Rust)"
    }
}

/// Encodes 960-sample (20 ms @ 48 kHz) mono `f32` frames into compact payloads.
pub enum VoiceEncoder {
    ImaAdpcm,
    #[cfg(feature = "opus")]
    Opus(audiopus::coder::Encoder),
}

impl VoiceEncoder {
    /// Creates the default encoder (`Opus` when compiled with `--features opus`, else `ImaAdpcm`).
    pub fn new() -> Self {
        #[cfg(feature = "opus")]
        {
            match Self::try_new_opus() {
                Ok(enc) => return enc,
                Err(err) => {
                    tracing::warn!(?err, "failed to initialize Opus encoder, falling back to IMA-ADPCM");
                }
            }
        }
        Self::ImaAdpcm
    }

    #[cfg(feature = "opus")]
    fn try_new_opus() -> anyhow::Result<Self> {
        use audiopus::{Application, Bitrate, Channels, SampleRate, coder::Encoder};
        let mut enc = Encoder::new(SampleRate::Hz48000, Channels::Mono, Application::Voip)?;
        enc.set_bitrate(Bitrate::BitsPerSecond(40_000))?;
        let _ = enc.set_inband_fec(true);
        let _ = enc.set_packet_loss_perc(5);
        Ok(Self::Opus(enc))
    }

    pub fn codec_id(&self) -> CodecId {
        match self {
            Self::ImaAdpcm => CodecId::ImaAdpcm,
            #[cfg(feature = "opus")]
            Self::Opus(_) => CodecId::Opus,
        }
    }

    /// Encodes exactly `FRAME_SAMPLES` (`960`) mono samples into compressed bytes.
    pub fn encode(&mut self, samples: &[f32; FRAME_SAMPLES]) -> Bytes {
        match self {
            Self::ImaAdpcm => encode_ima_adpcm(samples),
            #[cfg(feature = "opus")]
            Self::Opus(enc) => {
                let mut out = vec![0u8; 512];
                match enc.encode_float(samples, &mut out) {
                    Ok(len) => Bytes::copy_from_slice(&out[..len]),
                    Err(err) => {
                        tracing::warn!(?err, "opus encode failed");
                        Bytes::new()
                    }
                }
            }
        }
    }
}

/// Per-peer decoder supporting IMA-ADPCM and (when enabled) Opus with PLC.
pub struct VoiceDecoder {
    #[cfg(feature = "opus")]
    opus: Option<audiopus::coder::Decoder>,
}

impl VoiceDecoder {
    pub fn new() -> Self {
        #[cfg(feature = "opus")]
        let opus = audiopus::coder::Decoder::new(
            audiopus::SampleRate::Hz48000,
            audiopus::Channels::Mono,
        )
        .ok();
        Self {
            #[cfg(feature = "opus")]
            opus,
        }
    }

    /// Decodes an incoming packet payload into `FRAME_SAMPLES` mono `f32` samples.
    pub fn decode(&mut self, codec: CodecId, payload: &[u8], out: &mut [f32; FRAME_SAMPLES]) {
        match codec {
            CodecId::ImaAdpcm => decode_ima_adpcm(payload, out),
            CodecId::Opus => {
                #[cfg(feature = "opus")]
                if let Some(dec) = &mut self.opus {
                    if let Ok(len) = dec.decode_float(Some(payload), out, false) {
                        for s in &mut out[len..] {
                            *s = 0.0;
                        }
                        return;
                    }
                }
                #[cfg(not(feature = "opus"))]
                {
                    tracing::debug!(
                        "received Opus packet from peer, but this build uses IMA-ADPCM only (compile with --features opus)"
                    );
                }
                out.fill(0.0);
            }
        }
    }

    /// Generates comfort/PLC audio when a packet is lost (`None` from jitter buffer).
    pub fn decode_plc(&mut self, last_codec: CodecId, out: &mut [f32; FRAME_SAMPLES]) {
        #[cfg(feature = "opus")]
        if last_codec == CodecId::Opus {
            if let Some(dec) = &mut self.opus {
                if dec.decode_float(None, out, false).is_ok() {
                    return;
                }
            }
        }
        let _ = last_codec;
        out.fill(0.0);
    }
}

// ============================================================================
// Pure-Rust IMA-ADPCM 4:1 Codec
// Payload format for 960 samples:
//   [predictor_le: i16 (2B), step_index: u8 (1B), reserved: u8 (1B), nibbles: 480B] = 484 bytes
// ============================================================================

const IMA_INDEX_TABLE: [i8; 16] = [
    -1, -1, -1, -1, 2, 4, 6, 8, //
    -1, -1, -1, -1, 2, 4, 6, 8,
];

const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

fn float_to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn i16_to_float(s: i16) -> f32 {
    s as f32 / 32768.0
}

fn adpcm_encode_sample(sample: i16, predictor: &mut i32, step_index: &mut usize) -> u8 {
    let step = IMA_STEP_TABLE[*step_index];
    let mut diff = sample as i32 - *predictor;
    let mut nibble = 0u8;

    if diff < 0 {
        nibble = 8;
        diff = -diff;
    }

    let mut delta = step >> 3;
    if diff >= step {
        nibble |= 4;
        diff -= step;
        delta += step;
    }
    let step2 = step >> 1;
    if diff >= step2 {
        nibble |= 2;
        diff -= step2;
        delta += step2;
    }
    let step4 = step >> 2;
    if diff >= step4 {
        nibble |= 1;
        delta += step4;
    }

    if (nibble & 8) != 0 {
        *predictor -= delta;
    } else {
        *predictor += delta;
    }
    *predictor = (*predictor).clamp(-32768, 32767);

    let next_idx = *step_index as isize + IMA_INDEX_TABLE[nibble as usize] as isize;
    *step_index = next_idx.clamp(0, 88) as usize;

    nibble
}

fn adpcm_decode_nibble(nibble: u8, predictor: &mut i32, step_index: &mut usize) -> i16 {
    let step = IMA_STEP_TABLE[*step_index];
    let mut delta = step >> 3;
    if (nibble & 4) != 0 {
        delta += step;
    }
    if (nibble & 2) != 0 {
        delta += step >> 1;
    }
    if (nibble & 1) != 0 {
        delta += step >> 2;
    }
    if (nibble & 8) != 0 {
        *predictor -= delta;
    } else {
        *predictor += delta;
    }
    *predictor = (*predictor).clamp(-32768, 32767);

    let next_idx = *step_index as isize + IMA_INDEX_TABLE[(nibble & 0x0F) as usize] as isize;
    *step_index = next_idx.clamp(0, 88) as usize;

    *predictor as i16
}

fn initial_step_index(samples: &[f32; FRAME_SAMPLES]) -> usize {
    let mut max_delta = 0i32;
    let window = samples.len().min(16);
    for i in 1..window {
        let d = (float_to_i16(samples[i]) as i32 - float_to_i16(samples[i - 1]) as i32).abs();
        if d > max_delta {
            max_delta = d;
        }
    }
    let target = (max_delta / 2).max(16);
    IMA_STEP_TABLE
        .iter()
        .position(|&s| s >= target)
        .unwrap_or(16)
        .clamp(2, 40)
}

fn encode_ima_adpcm(samples: &[f32; FRAME_SAMPLES]) -> Bytes {
    const HEADER_LEN: usize = 4;
    let payload_len = HEADER_LEN + FRAME_SAMPLES / 2;
    let mut out = Vec::with_capacity(payload_len);

    // Seed initial predictor and step index from the onset slope of the frame.
    let first = float_to_i16(samples[0]);
    let mut predictor = first as i32;
    let mut step_index = initial_step_index(samples);

    out.extend_from_slice(&(predictor as i16).to_le_bytes());
    out.push(step_index as u8);
    out.push(0);

    for pair in samples.chunks_exact(2) {
        let n0 = adpcm_encode_sample(float_to_i16(pair[0]), &mut predictor, &mut step_index);
        let n1 = adpcm_encode_sample(float_to_i16(pair[1]), &mut predictor, &mut step_index);
        out.push((n0 & 0x0F) | ((n1 & 0x0F) << 4));
    }

    Bytes::from(out)
}

fn decode_ima_adpcm(payload: &[u8], out: &mut [f32; FRAME_SAMPLES]) {
    if payload.len() < 4 {
        out.fill(0.0);
        return;
    }
    let mut predictor = i16::from_le_bytes([payload[0], payload[1]]) as i32;
    let mut step_index = (payload[2] as usize).min(88);

    let nibble_bytes = &payload[4..];
    let mut idx = 0usize;
    for &byte in nibble_bytes {
        if idx >= FRAME_SAMPLES {
            break;
        }
        let s0 = adpcm_decode_nibble(byte & 0x0F, &mut predictor, &mut step_index);
        out[idx] = i16_to_float(s0);
        idx += 1;

        if idx < FRAME_SAMPLES {
            let s1 = adpcm_decode_nibble((byte >> 4) & 0x0F, &mut predictor, &mut step_index);
            out[idx] = i16_to_float(s1);
            idx += 1;
        }
    }
    for s in &mut out[idx..] {
        *s = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ima_adpcm_roundtrip_and_size() {
        let mut enc = VoiceEncoder::ImaAdpcm;
        let mut dec = VoiceDecoder::new();

        let mut input = [0.0_f32; FRAME_SAMPLES];
        for (i, sample) in input.iter_mut().enumerate() {
            *sample = 0.5 * (2.0 * std::f32::consts::PI * 330.0 * i as f32 / 48_000.0).sin();
        }

        let encoded = enc.encode(&input);
        assert_eq!(encoded.len(), 484);

        let mut decoded = [0.0_f32; FRAME_SAMPLES];
        dec.decode(CodecId::ImaAdpcm, &encoded, &mut decoded);

        let mse: f32 = input
            .iter()
            .zip(decoded.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            / FRAME_SAMPLES as f32;
        assert!(mse < 0.002, "ADPCM MSE too high: {mse}");
    }
}
