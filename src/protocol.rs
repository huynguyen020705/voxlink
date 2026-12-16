//! Wire protocol types, constants, and framing helpers for VoxLink.

use anyhow::{Context, Result, bail};
use bytes::{BufMut, Bytes, BytesMut};
use iroh::endpoint::{ReadExactError, RecvStream, SendStream};
use serde::{Deserialize, Serialize};

/// Application-Layer Protocol Negotiation identifier for VoxLink QUIC connections.
pub const VOXLINK_ALPN: &[u8] = b"/voxlink/voice/1";

/// Target internal sample rate (48 kHz mono).
pub const SAMPLE_RATE: u32 = 48_000;

/// Number of samples per 20 ms frame at 48 kHz.
pub const FRAME_SAMPLES: usize = 960;

/// Current binary voice packet header version.
pub const VOICE_PACKET_VERSION: u8 = 1;

/// Maximum serialized size of a control message (64 KiB).
const MAX_CONTROL_MSG_BYTES: usize = 64 * 1024;

/// Unique P2P peer identifier (iroh Ed25519 public key / EndpointId).
pub type PeerId = iroh::EndpointId;

/// Transport path classification for a connected peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionKind {
    /// Direct UDP hole-punched or LAN connection.
    Direct,
    /// Relayed through an iroh relay server.
    Relay,
    /// Handshake or path discovery still in progress.
    Connecting,
}

impl ConnectionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Relay => "Relay",
            Self::Connecting => "Connecting",
        }
    }
}

/// Audio payload codec identifier carried in the voice datagram header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CodecId {
    /// Pure-Rust 4:1 IMA-ADPCM (484 bytes per 20 ms frame).
    ImaAdpcm = 0,
    /// Opus VoIP codec (enabled via `--features opus`).
    Opus = 1,
}

impl CodecId {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ImaAdpcm),
            1 => Some(Self::Opus),
            _ => None,
        }
    }
}

/// Compact real-time voice datagram packet (8-byte fixed header + encoded audio payload).
///
/// Header layout (little-endian):
/// - byte 0: protocol version (`VOICE_PACKET_VERSION`)
/// - byte 1: `CodecId`
/// - bytes 2..4: wrapping sequence number (`u16`)
/// - bytes 4..8: sample timestamp (`u32`)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicePacket {
    pub codec: CodecId,
    pub seq: u16,
    pub timestamp: u32,
    pub payload: Bytes,
}

impl VoicePacket {
    pub const HEADER_LEN: usize = 8;

    /// Packs the 8-byte header and payload into a single `Bytes` buffer for `send_datagram`.
    pub fn encode(&self) -> Bytes {
        let mut buf = BytesMut::with_capacity(Self::HEADER_LEN + self.payload.len());
        buf.put_u8(VOICE_PACKET_VERSION);
        buf.put_u8(self.codec as u8);
        buf.put_u16_le(self.seq);
        buf.put_u32_le(self.timestamp);
        buf.extend_from_slice(&self.payload);
        buf.freeze()
    }

    /// Parses an incoming QUIC datagram without allocating or copying the payload.
    pub fn decode(bytes: Bytes) -> Option<Self> {
        if bytes.len() <= Self::HEADER_LEN {
            return None;
        }
        if bytes[0] != VOICE_PACKET_VERSION {
            return None;
        }
        let codec = CodecId::from_u8(bytes[1])?;
        let seq = u16::from_le_bytes([bytes[2], bytes[3]]);
        let timestamp = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let payload = bytes.slice(Self::HEADER_LEN..);
        Some(Self {
            codec,
            seq,
            timestamp,
            payload,
        })
    }
}

/// Incoming decoded datagram routed from the network layer to the audio engine.
#[derive(Debug, Clone)]
pub struct IncomingVoicePacket {
    pub peer_id: PeerId,
    pub packet: VoicePacket,
}

/// Peer descriptor exchanged over the control stream for full-mesh peer discovery.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeerAdvertisement {
    pub id: PeerId,
    pub addr: iroh::EndpointAddr,
    pub nickname: String,
}

/// Reliable control-plane messages exchanged over each peer's bidirectional QUIC stream.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ControlMessage {
    /// Initial handshake verifying room identity and advertising local address/nickname.
    Hello {
        room_id: [u8; 8],
        room_secret: [u8; 16],
        nickname: String,
        addr: iroh::EndpointAddr,
    },
    /// Snapshot of existing peers currently in the room (sent to newly joined peers).
    PeerList { peers: Vec<PeerAdvertisement> },
    /// Broadcast notification when another peer joins or updates its address.
    PeerJoined { peer: PeerAdvertisement },
    /// Broadcast when a user changes their display nickname.
    NicknameUpdate { nickname: String },
    /// Application-level RTT ping probe.
    Ping { seq: u64, sent_ms: u64 },
    /// Echo response to `Ping`.
    Pong { seq: u64, sent_ms: u64 },
    /// Graceful departure notification.
    Leave,
}

/// Writes a length-prefixed `bincode` control message to a QUIC `SendStream`.
pub async fn write_control_msg(stream: &mut SendStream, msg: &ControlMessage) -> Result<()> {
    let encoded = bincode::serde::encode_to_vec(msg, bincode::config::standard())
        .context("failed to encode control message")?;
    if encoded.len() > MAX_CONTROL_MSG_BYTES {
        bail!("control message exceeds max size ({} bytes)", encoded.len());
    }
    let len_bytes = (encoded.len() as u32).to_be_bytes();
    stream.write_all(&len_bytes).await?;
    stream.write_all(&encoded).await?;
    Ok(())
}

/// Reads a length-prefixed `bincode` control message from a QUIC `RecvStream`.
/// Returns `Ok(None)` on clean EOF.
pub async fn read_control_msg(stream: &mut RecvStream) -> Result<Option<ControlMessage>> {
    let mut len_buf = [0u8; 4];
    match stream.read_exact(&mut len_buf).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(err) => return Err(err.into()),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_CONTROL_MSG_BYTES {
        bail!("invalid control message length: {len}");
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await?;
    let (msg, _) = bincode::serde::decode_from_slice(&payload, bincode::config::standard())
        .context("failed to decode control message")?;
    Ok(Some(msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_packet_roundtrip() {
        let pkt = VoicePacket {
            codec: CodecId::ImaAdpcm,
            seq: 42_123,
            timestamp: 960 * 17,
            payload: Bytes::from_static(&[1, 2, 3, 4, 5]),
        };
        let raw = pkt.encode();
        assert_eq!(raw.len(), VoicePacket::HEADER_LEN + 5);

        let decoded = VoicePacket::decode(raw).expect("valid packet should decode");
        assert_eq!(decoded, pkt);
    }

    #[test]
    fn voice_packet_rejects_short_or_bad_version() {
        assert!(VoicePacket::decode(Bytes::from_static(&[1, 0, 0, 0, 0, 0, 0, 0])).is_none());
        assert!(VoicePacket::decode(Bytes::from_static(&[99, 0, 0, 0, 0, 0, 0, 0, 1])).is_none());
    }

    #[test]
    fn control_message_roundtrip() {
        let secret = iroh::SecretKey::generate();
        let addr = iroh::EndpointAddr::new(secret.public());
        let msg = ControlMessage::Hello {
            room_id: [1; 8],
            room_secret: [2; 16],
            nickname: "GamerOne".to_string(),
            addr,
        };
        let encoded = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (decoded, _): (ControlMessage, usize) =
            bincode::serde::decode_from_slice(&encoded, bincode::config::standard()).unwrap();
        assert_eq!(decoded, msg);
    }
}
