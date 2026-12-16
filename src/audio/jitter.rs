//! Low-latency per-peer jitter buffer with sequence reordering and pre-buffering.

use std::collections::VecDeque;

use crate::protocol::VoicePacket;

const TARGET_PREBUFFER_FRAMES: usize = 2; // 40 ms
const MAX_BUFFER_FRAMES: usize = 8; // 160 ms cap

/// Wrapping `u16` sequence comparison (`a < b` in modular arithmetic).
fn seq_before(a: u16, b: u16) -> bool {
    let diff = b.wrapping_sub(a);
    diff > 0 && diff < 0x8000
}

/// Reorders incoming packets by `u16` sequence number and smooths network jitter.
pub struct JitterBuffer {
    queue: VecDeque<VoicePacket>,
    next_play_seq: Option<u16>,
    primed: bool,
    empty_ticks: u8,
}

impl JitterBuffer {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::with_capacity(MAX_BUFFER_FRAMES),
            next_play_seq: None,
            primed: false,
            empty_ticks: 0,
        }
    }

    /// Inserts an incoming voice packet in sequence order, discarding duplicates or stale packets.
    pub fn push(&mut self, packet: VoicePacket) {
        if let Some(expected) = self.next_play_seq {
            if self.primed && seq_before(packet.seq, expected) {
                // Too late; already played past this sequence number.
                return;
            }
            // If sender restarted or jumped far ahead (e.g. long silence > 2s), resync cleanly.
            if packet.seq.wrapping_sub(expected) > 100 && expected.wrapping_sub(packet.seq) > 100 {
                self.queue.clear();
                self.primed = false;
                self.next_play_seq = Some(packet.seq);
            }
        } else {
            self.next_play_seq = Some(packet.seq);
        }

        // Insert sorted by wrapping sequence number, ignoring duplicates.
        let pos = self
            .queue
            .iter()
            .position(|existing| !seq_before(existing.seq, packet.seq));
        match pos {
            Some(idx) if self.queue[idx].seq == packet.seq => return,
            Some(idx) => self.queue.insert(idx, packet),
            None => self.queue.push_back(packet),
        }

        // Bound latency under extreme burst conditions by dropping oldest queued frames.
        while self.queue.len() > MAX_BUFFER_FRAMES {
            if let Some(dropped) = self.queue.pop_front() {
                self.next_play_seq = Some(dropped.seq.wrapping_add(1));
            }
        }

        if !self.primed && self.queue.len() >= TARGET_PREBUFFER_FRAMES {
            self.primed = true;
            if let Some(front) = self.queue.front() {
                self.next_play_seq = Some(front.seq);
            }
        }
    }

    /// Pops the next frame to play out during this 20 ms audio tick.
    /// Returns `None` while pre-buffering or when a packet is lost/delayed.
    pub fn pop(&mut self) -> Option<VoicePacket> {
        if !self.primed {
            return None;
        }

        let Some(front_seq) = self.queue.front().map(|p| p.seq) else {
            self.empty_ticks = self.empty_ticks.saturating_add(1);
            if self.empty_ticks >= 6 {
                // End of talkspurt: require fresh 2-frame pre-buffer on next talkspurt.
                self.primed = false;
                self.next_play_seq = None;
                self.empty_ticks = 0;
            } else if let Some(seq) = self.next_play_seq {
                self.next_play_seq = Some(seq.wrapping_add(1));
            }
            return None;
        };

        self.empty_ticks = 0;
        let expected = self.next_play_seq.unwrap_or(front_seq);

        if front_seq == expected || seq_before(front_seq, expected) {
            let pkt = self.queue.pop_front()?;
            self.next_play_seq = Some(pkt.seq.wrapping_add(1));
            Some(pkt)
        } else {
            // Gap detected (packet lost or still in flight); advance expected seq for this tick.
            self.next_play_seq = Some(expected.wrapping_add(1));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;
    use crate::protocol::CodecId;

    fn pkt(seq: u16) -> VoicePacket {
        VoicePacket {
            codec: CodecId::ImaAdpcm,
            seq,
            timestamp: seq as u32 * 960,
            payload: Bytes::from_static(&[1, 2, 3, 4]),
        }
    }

    #[test]
    fn reorders_out_of_order_packets_and_drops_duplicates() {
        let mut jb = JitterBuffer::new();
        jb.push(pkt(12));
        // Still pre-buffering (only 1 frame)
        assert!(jb.pop().is_none());

        jb.push(pkt(10));
        jb.push(pkt(11));
        jb.push(pkt(11)); // duplicate

        assert_eq!(jb.pop().unwrap().seq, 10);
        assert_eq!(jb.pop().unwrap().seq, 11);
        assert_eq!(jb.pop().unwrap().seq, 12);
        assert!(jb.pop().is_none());
    }

    #[test]
    fn handles_wrapping_u16_sequence() {
        let mut jb = JitterBuffer::new();
        jb.push(pkt(u16::MAX));
        jb.push(pkt(0));
        jb.push(pkt(1));

        assert_eq!(jb.pop().unwrap().seq, u16::MAX);
        assert_eq!(jb.pop().unwrap().seq, 0);
        assert_eq!(jb.pop().unwrap().seq, 1);
    }
}
