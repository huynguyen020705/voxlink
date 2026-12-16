//! Room ticket generation and parsing (no central server required).

use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

const TICKET_PREFIX: &str = "vox1:";

/// Shareable room invitation containing a room identity, secret, and bootstrap peer address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoomTicket {
    pub room_id: [u8; 8],
    pub room_secret: [u8; 16],
    pub host_addr: iroh::EndpointAddr,
}

impl RoomTicket {
    /// Generates a new room ID and 128-bit room secret bound to `host_addr`.
    pub fn new(host_addr: iroh::EndpointAddr) -> Self {
        let mut room_id = [0u8; 8];
        let mut room_secret = [0u8; 16];
        rand::fill(&mut room_id);
        rand::fill(&mut room_secret);
        Self {
            room_id,
            room_secret,
            host_addr,
        }
    }

    /// Encodes the ticket into a compact copy-pasteable `vox1:...` string.
    pub fn encode(&self) -> Result<String> {
        let bytes = bincode::serde::encode_to_vec(self, bincode::config::standard())
            .context("failed to serialize room ticket")?;
        Ok(format!("{TICKET_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
    }

    /// Decodes a `vox1:...` room ticket pasted by the user.
    pub fn decode(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let encoded = trimmed
            .strip_prefix(TICKET_PREFIX)
            .context("invalid room ticket: expected 'vox1:' prefix")?;
        if encoded.is_empty() {
            bail!("empty room ticket");
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .context("invalid base64 in room ticket")?;
        let (ticket, _) = bincode::serde::decode_from_slice(&bytes, bincode::config::standard())
            .context("corrupted room ticket payload")?;
        Ok(ticket)
    }

    /// Short human-friendly room code derived from `room_id` (first 4 bytes hex).
    pub fn short_code(&self) -> String {
        format!(
            "{:02X}{:02X}-{:02X}{:02X}",
            self.room_id[0], self.room_id[1], self.room_id[2], self.room_id[3]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_roundtrip() {
        let secret = iroh::SecretKey::generate();
        let addr = iroh::EndpointAddr::new(secret.public());
        let ticket = RoomTicket::new(addr);
        let encoded = ticket.encode().expect("ticket encode");
        assert!(encoded.starts_with("vox1:"));

        let decoded = RoomTicket::decode(&format!("  {encoded}\n")).expect("ticket decode");
        assert_eq!(decoded, ticket);
        assert_eq!(decoded.short_code().len(), 9);
    }

    #[test]
    fn ticket_rejects_bad_prefix() {
        assert!(RoomTicket::decode("bad:1234").is_err());
        assert!(RoomTicket::decode("vox1:").is_err());
    }
}
