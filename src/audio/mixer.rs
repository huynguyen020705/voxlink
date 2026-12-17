//! Multi-peer audio mixer with per-peer volume control (0%..=300%), master volume, and soft clipping.

use std::collections::HashMap;

use crate::audio::codec::VoiceDecoder;
use crate::audio::jitter::JitterBuffer;
use crate::protocol::{CodecId, FRAME_SAMPLES, PeerId, VoicePacket};

const SPEAKING_HANGOVER_FRAMES: u8 = 10; // ~200 ms

struct PeerMixState {
    jitter: JitterBuffer,
    decoder: VoiceDecoder,
    last_codec: CodecId,
    volume: f32,
    speaking: bool,
    hangover: u8,
}

impl PeerMixState {
    fn new(volume: f32) -> Self {
        Self {
            jitter: JitterBuffer::new(),
            decoder: VoiceDecoder::new(),
            last_codec: CodecId::ImaAdpcm,
            volume: volume.clamp(0.0, 3.0),
            speaking: false,
            hangover: 0,
        }
    }
}

/// Mixes decoded voice streams from all active peers into a single 48 kHz mono output frame.
pub struct AudioMixer {
    peers: HashMap<PeerId, PeerMixState>,
    volumes: HashMap<PeerId, f32>,
    scratch: [f32; FRAME_SAMPLES],
}

impl AudioMixer {
    pub fn new() -> Self {
        Self {
            peers: HashMap::new(),
            volumes: HashMap::new(),
            scratch: [0.0; FRAME_SAMPLES],
        }
    }

    pub fn push_packet(&mut self, peer_id: PeerId, packet: VoicePacket) {
        let vol = self.volumes.get(&peer_id).copied().unwrap_or(1.0);
        let state = self
            .peers
            .entry(peer_id)
            .or_insert_with(|| PeerMixState::new(vol));
        state.last_codec = packet.codec;
        state.jitter.push(packet);
    }

    pub fn set_peer_volume(&mut self, peer_id: PeerId, volume: f32) {
        let clamped = volume.clamp(0.0, 3.0);
        self.volumes.insert(peer_id, clamped);
        if let Some(state) = self.peers.get_mut(&peer_id) {
            state.volume = clamped;
        }
    }

    pub fn remove_peer(&mut self, peer_id: &PeerId) {
        self.peers.remove(peer_id);
        self.volumes.remove(peer_id);
    }

    /// Produces one 20 ms mixed output frame and reports peers whose speaking state changed.
    pub fn mix_frame(
        &mut self,
        deafened: bool,
        master_volume: f32,
    ) -> ([f32; FRAME_SAMPLES], Vec<(PeerId, bool)>) {
        let mut mix = [0.0_f32; FRAME_SAMPLES];
        let mut speaking_changes = Vec::new();
        let master = master_volume.clamp(0.0, 2.0);

        for (&peer_id, state) in &mut self.peers {
            let active_audio = if let Some(pkt) = state.jitter.pop() {
                state.decoder.decode(pkt.codec, &pkt.payload, &mut self.scratch);
                true
            } else {
                state.decoder.decode_plc(state.last_codec, &mut self.scratch);
                false
            };

            let rms = if active_audio {
                let sum_sq: f32 = self.scratch.iter().map(|&s| s * s).sum();
                (sum_sq / FRAME_SAMPLES as f32).sqrt()
            } else {
                0.0
            };

            let now_speaking = if active_audio && rms > 0.005 {
                state.hangover = SPEAKING_HANGOVER_FRAMES;
                true
            } else if state.hangover > 0 {
                state.hangover -= 1;
                true
            } else {
                false
            };

            if now_speaking != state.speaking {
                state.speaking = now_speaking;
                speaking_changes.push((peer_id, now_speaking));
            }

            if !deafened && active_audio && state.volume > 0.0 {
                let gain = state.volume;
                for (dst, &src) in mix.iter_mut().zip(self.scratch.iter()) {
                    *dst += src * gain;
                }
            }
        }

        if deafened || master <= 0.0 {
            mix.fill(0.0);
        } else {
            // Apply master gain then smooth soft-clipper above 0.85 to prevent harsh clipping.
            for sample in &mut mix {
                *sample *= master;
                let abs = sample.abs();
                if abs > 0.85 {
                    let sign = sample.signum();
                    let excess = (abs - 0.85) / 0.15;
                    *sample = sign * (0.85 + 0.15 * excess.tanh());
                }
            }
        }

        (mix, speaking_changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::codec::VoiceEncoder;

    fn peer_id(seed: u8) -> PeerId {
        let mut bytes = [0u8; 32];
        bytes[0] = seed;
        iroh::SecretKey::from_bytes(&bytes).public()
    }

    #[test]
    fn mixer_sums_peers_applies_gain_and_soft_clips() {
        let mut enc = VoiceEncoder::ImaAdpcm;
        let frame = [0.6_f32; FRAME_SAMPLES];
        let payload = enc.encode(&frame);

        let p1 = peer_id(1);
        let p2 = peer_id(2);
        let mut mixer = AudioMixer::new();
        mixer.set_peer_volume(p1, 3.0);
        mixer.set_peer_volume(p2, 1.5);

        for seq in 0..2 {
            mixer.push_packet(
                p1,
                VoicePacket {
                    codec: CodecId::ImaAdpcm,
                    seq,
                    timestamp: seq as u32 * 960,
                    payload: payload.clone(),
                },
            );
            mixer.push_packet(
                p2,
                VoicePacket {
                    codec: CodecId::ImaAdpcm,
                    seq,
                    timestamp: seq as u32 * 960,
                    payload: payload.clone(),
                },
            );
        }

        let (mixed, changes) = mixer.mix_frame(false, 1.2);
        assert!(mixed.iter().all(|&s| s <= 1.0 && s >= -1.0));
        assert!(mixed.iter().any(|&s| s > 0.85));
        assert_eq!(changes.len(), 2);

        let (deaf_mixed, _) = mixer.mix_frame(true, 1.2);
        assert!(deaf_mixed.iter().all(|&s| s == 0.0));
    }
}
