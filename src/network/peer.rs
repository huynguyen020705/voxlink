//! Per-peer QUIC session tasks (bidirectional control stream, voice datagrams, path/RTT stats).

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tokio::sync::mpsc;

use crate::protocol::{
    ConnectionKind, ControlMessage, IncomingVoicePacket, PeerAdvertisement, PeerId, VoicePacket,
    read_control_msg, write_control_msg,
};

/// Internal events emitted by individual peer session tasks back to `MeshManager`.
#[derive(Debug)]
pub enum PeerSessionEvent {
    Control {
        peer_id: PeerId,
        msg: ControlMessage,
    },
    Stats {
        peer_id: PeerId,
        conn_kind: ConnectionKind,
        rtt_ms: Option<u32>,
    },
    Disconnected {
        peer_id: PeerId,
        reason: String,
    },
}

/// Active peer handle stored by `MeshManager`.
pub struct PeerHandle {
    pub id: PeerId,
    pub addr: iroh::EndpointAddr,
    pub nickname: String,
    pub conn: iroh::endpoint::Connection,
    pub ctrl_tx: mpsc::UnboundedSender<ControlMessage>,
    pub conn_kind: ConnectionKind,
    pub rtt_ms: Option<u32>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl PeerHandle {
    /// Sends a control message asynchronously over the peer's reliable bidirectional stream.
    pub fn send_control(&self, msg: ControlMessage) {
        let _ = self.ctrl_tx.send(msg);
    }

    /// Sends a compressed voice frame over an unreliable QUIC datagram.
    pub fn send_voice_datagram(&self, packet: bytes::Bytes) {
        if let Err(err) = self.conn.send_datagram(packet) {
            tracing::trace!(peer = %self.id, ?err, "datagram drop/send error");
        }
    }

    /// Gracefully notifies the peer (if possible) and aborts background session tasks.
    pub fn close(self) {
        let _ = self.ctrl_tx.send(ControlMessage::Leave);
        for task in self.tasks {
            task.abort();
        }
        self.conn.close(0u32.into(), b"room left");
    }
}

/// Expected room credentials and local identity used during the control handshake.
#[derive(Clone)]
pub struct HandshakeConfig {
    pub room_id: [u8; 8],
    pub room_secret: [u8; 16],
    pub local_nickname: String,
    pub local_addr: iroh::EndpointAddr,
}

/// Performs the authenticated room `Hello` exchange and spawns control, datagram, and stats tasks.
pub async fn establish_peer_session(
    conn: iroh::endpoint::Connection,
    initiator: bool,
    handshake: HandshakeConfig,
    session_tx: mpsc::UnboundedSender<PeerSessionEvent>,
    voice_in_tx: crossbeam_channel::Sender<IncomingVoicePacket>,
) -> Result<(PeerHandle, PeerAdvertisement)> {
    let remote_id = conn.remote_id();

    let (mut send_stream, mut recv_stream) = if initiator {
        conn.open_bi()
            .await
            .context("failed to open control bi-stream")?
    } else {
        tokio::time::timeout(Duration::from_secs(8), conn.accept_bi())
            .await
            .context("timed out waiting for peer control bi-stream")?
            .context("failed to accept control bi-stream")?
    };

    let hello = ControlMessage::Hello {
        room_id: handshake.room_id,
        room_secret: handshake.room_secret,
        nickname: handshake.local_nickname.clone(),
        addr: handshake.local_addr.clone(),
    };

    let peer_hello = if initiator {
        write_control_msg(&mut send_stream, &hello).await?;
        tokio::time::timeout(Duration::from_secs(8), read_control_msg(&mut recv_stream))
            .await
            .context("timed out waiting for peer Hello")??
            .context("peer closed stream before Hello")?
    } else {
        let incoming =
            tokio::time::timeout(Duration::from_secs(8), read_control_msg(&mut recv_stream))
                .await
                .context("timed out waiting for peer Hello")??
                .context("peer closed stream before Hello")?;
        write_control_msg(&mut send_stream, &hello).await?;
        incoming
    };

    let (peer_nickname, peer_addr) = match peer_hello {
        ControlMessage::Hello {
            room_id,
            room_secret,
            nickname,
            addr,
        } => {
            if room_id != handshake.room_id || room_secret != handshake.room_secret {
                conn.close(1u32.into(), b"invalid room secret");
                bail!("peer {remote_id} presented invalid room credentials");
            }
            if addr.id != remote_id {
                conn.close(2u32.into(), b"mismatched endpoint id");
                bail!("peer {remote_id} advertised mismatched EndpointAddr id");
            }
            let sanitized = sanitize_nickname(&nickname);
            (sanitized, addr)
        }
        other => {
            bail!("expected ControlMessage::Hello, got {other:?}");
        }
    };

    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<ControlMessage>();
    let epoch = Instant::now();

    // 1. Control writer task (outgoing control messages + periodic keepalive ping)
    let mut ping_seq: u64 = 0;
    let write_session_tx = session_tx.clone();
    let write_task = tokio::spawn(async move {
        let mut ping_interval = tokio::time::interval(Duration::from_secs(2));
        ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                maybe_msg = ctrl_rx.recv() => {
                    match maybe_msg {
                        Some(msg) => {
                            let is_leave = matches!(msg, ControlMessage::Leave);
                            if let Err(err) = write_control_msg(&mut send_stream, &msg).await {
                                let _ = write_session_tx.send(PeerSessionEvent::Disconnected {
                                    peer_id: remote_id,
                                    reason: format!("control write error: {err}"),
                                });
                                break;
                            }
                            if is_leave {
                                let _ = send_stream.finish();
                                break;
                            }
                        }
                        None => break,
                    }
                }
                _ = ping_interval.tick() => {
                    ping_seq = ping_seq.wrapping_add(1);
                    let sent_ms = epoch.elapsed().as_millis() as u64;
                    if let Err(err) = write_control_msg(
                        &mut send_stream,
                        &ControlMessage::Ping { seq: ping_seq, sent_ms },
                    ).await {
                        let _ = write_session_tx.send(PeerSessionEvent::Disconnected {
                            peer_id: remote_id,
                            reason: format!("ping write error: {err}"),
                        });
                        break;
                    }
                }
            }
        }
    });

    // 2. Control reader task
    let read_ctrl_tx = ctrl_tx.clone();
    let read_session_tx = session_tx.clone();
    let read_task = tokio::spawn(async move {
        loop {
            match read_control_msg(&mut recv_stream).await {
                Ok(Some(ControlMessage::Ping { seq, sent_ms })) => {
                    let _ = read_ctrl_tx.send(ControlMessage::Pong { seq, sent_ms });
                }
                Ok(Some(ControlMessage::Pong { sent_ms, .. })) => {
                    let now_ms = epoch.elapsed().as_millis() as u64;
                    let rtt = now_ms.saturating_sub(sent_ms).min(9_999) as u32;
                    let _ = read_session_tx.send(PeerSessionEvent::Stats {
                        peer_id: remote_id,
                        conn_kind: ConnectionKind::Connecting, // sentinel: preserved by manager
                        rtt_ms: Some(rtt),
                    });
                }
                Ok(Some(msg)) => {
                    let is_leave = matches!(msg, ControlMessage::Leave);
                    let _ = read_session_tx.send(PeerSessionEvent::Control {
                        peer_id: remote_id,
                        msg,
                    });
                    if is_leave {
                        break;
                    }
                }
                Ok(None) => {
                    let _ = read_session_tx.send(PeerSessionEvent::Disconnected {
                        peer_id: remote_id,
                        reason: "peer closed control stream".to_string(),
                    });
                    break;
                }
                Err(err) => {
                    let _ = read_session_tx.send(PeerSessionEvent::Disconnected {
                        peer_id: remote_id,
                        reason: format!("control read error: {err}"),
                    });
                    break;
                }
            }
        }
    });

    // 3. Unreliable QUIC datagram reader task -> feeds audio jitter buffers without blocking
    let dgram_conn = conn.clone();
    let dgram_session_tx = session_tx.clone();
    let dgram_task = tokio::spawn(async move {
        loop {
            match dgram_conn.read_datagram().await {
                Ok(bytes) => {
                    if let Some(packet) = VoicePacket::decode(bytes) {
                        // Drop rather than block if audio thread is momentarily saturated.
                        let _ = voice_in_tx.try_send(IncomingVoicePacket {
                            peer_id: remote_id,
                            packet,
                        });
                    }
                }
                Err(err) => {
                    let _ = dgram_session_tx.send(PeerSessionEvent::Disconnected {
                        peer_id: remote_id,
                        reason: format!("connection closed: {err}"),
                    });
                    break;
                }
            }
        }
    });

    // 4. Connection path (Direct vs Relay) & QUIC RTT poller task
    let stats_conn = conn.clone();
    let stats_session_tx = session_tx;
    let stats_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            interval.tick().await;
            let (conn_kind, rtt_ms) = inspect_connection_path(&stats_conn);
            if stats_session_tx
                .send(PeerSessionEvent::Stats {
                    peer_id: remote_id,
                    conn_kind,
                    rtt_ms,
                })
                .is_err()
            {
                break;
            }
        }
    });

    let (initial_kind, initial_rtt) = inspect_connection_path(&conn);
    let adv = PeerAdvertisement {
        id: remote_id,
        addr: peer_addr.clone(),
        nickname: peer_nickname.clone(),
    };
    let handle = PeerHandle {
        id: remote_id,
        addr: peer_addr,
        nickname: peer_nickname,
        conn,
        ctrl_tx,
        conn_kind: initial_kind,
        rtt_ms: initial_rtt,
        tasks: vec![write_task, read_task, dgram_task, stats_task],
    };

    Ok((handle, adv))
}

/// Inspects `iroh`'s active QUIC paths to determine Direct vs Relay and smoothed RTT.
pub fn inspect_connection_path(conn: &iroh::endpoint::Connection) -> (ConnectionKind, Option<u32>) {
    let paths = conn.paths();
    let mut selected_kind = None;
    let mut selected_rtt = None;
    let mut fallback_kind = ConnectionKind::Connecting;
    let mut fallback_rtt = None;

    for path in paths.iter() {
        let kind = if path.is_ip() {
            ConnectionKind::Direct
        } else if path.is_relay() {
            ConnectionKind::Relay
        } else {
            ConnectionKind::Connecting
        };
        let rtt = path.rtt().as_millis().min(9_999) as u32;

        if path.is_selected() {
            selected_kind = Some(kind);
            selected_rtt = Some(rtt);
            break;
        } else if fallback_kind == ConnectionKind::Connecting {
            fallback_kind = kind;
            fallback_rtt = Some(rtt);
        }
    }

    (selected_kind.unwrap_or(fallback_kind), selected_rtt.or(fallback_rtt))
}

pub fn sanitize_nickname(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Player".to_string()
    } else {
        trimmed.chars().take(24).collect()
    }
}
