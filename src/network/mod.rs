//! P2P QUIC mesh networking powered by `iroh`.

pub mod peer;
pub mod ticket;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result};
use bytes::Bytes;
use iroh::Endpoint;
use iroh::endpoint::presets;
use tokio::sync::mpsc;

use crate::network::peer::{
    HandshakeConfig, PeerHandle, PeerSessionEvent, establish_peer_session, sanitize_nickname,
};
use crate::network::ticket::RoomTicket;
use crate::protocol::{
    ConnectionKind, ControlMessage, IncomingVoicePacket, PeerAdvertisement, PeerId, VOXLINK_ALPN,
};

/// Commands sent from the UI thread to the background `MeshManager` task.
#[derive(Debug, Clone)]
pub enum NetCommand {
    CreateRoom { nickname: String },
    JoinRoom { ticket: String, nickname: String },
    LeaveRoom,
    UpdateNickname(String),
    RefreshTicket,
    Shutdown,
}

/// Events emitted by `MeshManager` to the UI thread.
#[derive(Debug, Clone)]
pub enum NetEvent {
    RoomCreated {
        ticket: String,
        short_code: String,
        local_id: PeerId,
    },
    RoomJoined {
        ticket: String,
        short_code: String,
        local_id: PeerId,
    },
    TicketRefreshed {
        ticket: String,
    },
    RoomLeft,
    PeerConnected {
        id: PeerId,
        nickname: String,
        conn_kind: ConnectionKind,
        rtt_ms: Option<u32>,
    },
    PeerUpdated {
        id: PeerId,
        nickname: String,
        conn_kind: ConnectionKind,
        rtt_ms: Option<u32>,
    },
    PeerDisconnected {
        id: PeerId,
    },
    Status(String),
    Error(String),
}

struct ActiveRoom {
    room_id: [u8; 8],
    room_secret: [u8; 16],
}

enum InternalEvent {
    IncomingConnection(iroh::endpoint::Connection),
    DialSucceeded {
        peer_id: PeerId,
        conn: iroh::endpoint::Connection,
    },
    DialFailed {
        peer_id: PeerId,
        error: String,
    },
    SessionReady {
        initiator: bool,
        handle: PeerHandle,
        adv: PeerAdvertisement,
    },
    SessionFailed {
        peer_id: PeerId,
        error: String,
    },
}

/// Coordinates the local `iroh::Endpoint`, room credentials, full-mesh peer connections,
/// and outgoing voice datagram fan-out.
pub struct MeshManager {
    endpoint: Option<Endpoint>,
    active_room: Option<ActiveRoom>,
    local_nickname: String,
    peers: HashMap<PeerId, PeerHandle>,
    dialing: HashSet<PeerId>,

    cmd_rx: crossbeam_channel::Receiver<NetCommand>,
    evt_tx: crossbeam_channel::Sender<NetEvent>,
    voice_out_rx: mpsc::Receiver<Bytes>,
    voice_in_tx: crossbeam_channel::Sender<IncomingVoicePacket>,

    session_tx: mpsc::UnboundedSender<PeerSessionEvent>,
    session_rx: mpsc::UnboundedReceiver<PeerSessionEvent>,
    internal_tx: mpsc::UnboundedSender<InternalEvent>,
    internal_rx: mpsc::UnboundedReceiver<InternalEvent>,
}

impl MeshManager {
    pub fn new(
        cmd_rx: crossbeam_channel::Receiver<NetCommand>,
        evt_tx: crossbeam_channel::Sender<NetEvent>,
        voice_out_rx: mpsc::Receiver<Bytes>,
        voice_in_tx: crossbeam_channel::Sender<IncomingVoicePacket>,
    ) -> Self {
        let (session_tx, session_rx) = mpsc::unbounded_channel();
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        Self {
            endpoint: None,
            active_room: None,
            local_nickname: "Player".to_string(),
            peers: HashMap::new(),
            dialing: HashSet::new(),
            cmd_rx,
            evt_tx,
            voice_out_rx,
            voice_in_tx,
            session_tx,
            session_rx,
            internal_tx,
            internal_rx,
        }
    }

    /// Runs the network actor loop until `NetCommand::Shutdown` is received.
    pub async fn run(mut self) {
        let (bridge_tx, mut bridge_rx) = mpsc::unbounded_channel::<NetCommand>();
        let cmd_rx = self.cmd_rx.clone();
        std::thread::Builder::new()
            .name("voxlink-net-cmd".to_string())
            .spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    let is_shutdown = matches!(cmd, NetCommand::Shutdown);
                    if bridge_tx.send(cmd).is_err() || is_shutdown {
                        break;
                    }
                }
            })
            .expect("spawn net cmd bridge thread");

        loop {
            tokio::select! {
                biased;

                // Prioritize real-time outgoing voice datagrams!
                maybe_frame = self.voice_out_rx.recv() => {
                    if let Some(frame) = maybe_frame {
                        for peer in self.peers.values() {
                            peer.send_voice_datagram(frame.clone());
                        }
                    }
                }

                maybe_cmd = bridge_rx.recv() => {
                    match maybe_cmd {
                        Some(NetCommand::Shutdown) | None => {
                            self.leave_room_internal(false);
                            if let Some(ep) = self.endpoint.take() {
                                ep.close().await;
                            }
                            break;
                        }
                        Some(cmd) => {
                            self.handle_command(cmd).await;
                        }
                    }
                }

                maybe_internal = self.internal_rx.recv() => {
                    if let Some(ev) = maybe_internal {
                        self.handle_internal_event(ev);
                    }
                }

                maybe_session = self.session_rx.recv() => {
                    if let Some(ev) = maybe_session {
                        self.handle_session_event(ev);
                    }
                }
            }
        }
    }

    async fn ensure_endpoint(&mut self) -> Result<Endpoint> {
        if let Some(ep) = &self.endpoint {
            return Ok(ep.clone());
        }
        let _ = self
            .evt_tx
            .send(NetEvent::Status("Initializing P2P endpoint...".to_string()));

        let ep = Endpoint::builder(presets::N0)
            .alpns(vec![VOXLINK_ALPN.to_vec()])
            .bind()
            .await
            .context("failed to bind iroh QUIC endpoint")?;

        // Give iroh up to 4s to discover relay & public addresses for reliable ticket generation.
        let _ = tokio::time::timeout(Duration::from_secs(4), ep.online()).await;

        let accept_ep = ep.clone();
        let internal_tx = self.internal_tx.clone();
        tokio::spawn(async move {
            while let Some(incoming) = accept_ep.accept().await {
                let tx = internal_tx.clone();
                tokio::spawn(async move {
                    match incoming.await {
                        Ok(conn) => {
                            let _ = tx.send(InternalEvent::IncomingConnection(conn));
                        }
                        Err(err) => {
                            tracing::debug!(?err, "incoming QUIC connection failed");
                        }
                    }
                });
            }
        });

        self.endpoint = Some(ep.clone());
        Ok(ep)
    }

    async fn handle_command(&mut self, cmd: NetCommand) {
        match cmd {
            NetCommand::CreateRoom { nickname } => {
                self.leave_room_internal(false);
                self.local_nickname = sanitize_nickname(&nickname);
                match self.ensure_endpoint().await {
                    Ok(ep) => {
                        let ticket = RoomTicket::new(ep.addr());
                        let short_code = ticket.short_code();
                        match ticket.encode() {
                            Ok(encoded) => {
                                self.active_room = Some(ActiveRoom {
                                    room_id: ticket.room_id,
                                    room_secret: ticket.room_secret,
                                });
                                let _ = self.evt_tx.send(NetEvent::RoomCreated {
                                    ticket: encoded,
                                    short_code,
                                    local_id: ep.id(),
                                });
                            }
                            Err(err) => {
                                let _ = self.evt_tx.send(NetEvent::Error(err.to_string()));
                            }
                        }
                    }
                    Err(err) => {
                        let _ = self.evt_tx.send(NetEvent::Error(format!("{err:#}")));
                    }
                }
            }
            NetCommand::JoinRoom { ticket, nickname } => {
                let parsed = match RoomTicket::decode(&ticket) {
                    Ok(t) => t,
                    Err(err) => {
                        let _ = self.evt_tx.send(NetEvent::Error(format!("{err:#}")));
                        return;
                    }
                };
                self.leave_room_internal(false);
                self.local_nickname = sanitize_nickname(&nickname);
                match self.ensure_endpoint().await {
                    Ok(ep) => {
                        if parsed.host_addr.id == ep.id() {
                            let _ = self.evt_tx.send(NetEvent::Error(
                                "Cannot join your own room ticket".to_string(),
                            ));
                            return;
                        }
                        self.active_room = Some(ActiveRoom {
                            room_id: parsed.room_id,
                            room_secret: parsed.room_secret,
                        });
                        // Generate a fresh ticket using our own addr so even if creator leaves,
                        // remaining participants can still invite others.
                        let shareable = RoomTicket {
                            room_id: parsed.room_id,
                            room_secret: parsed.room_secret,
                            host_addr: ep.addr(),
                        };
                        let short_code = shareable.short_code();
                        let encoded = shareable.encode().unwrap_or_else(|_| ticket.clone());
                        let _ = self.evt_tx.send(NetEvent::RoomJoined {
                            ticket: encoded,
                            short_code,
                            local_id: ep.id(),
                        });
                        let _ = self
                            .evt_tx
                            .send(NetEvent::Status("Connecting to room host...".to_string()));
                        self.dial_peer(parsed.host_addr);
                    }
                    Err(err) => {
                        let _ = self.evt_tx.send(NetEvent::Error(format!("{err:#}")));
                    }
                }
            }
            NetCommand::LeaveRoom => {
                self.leave_room_internal(true);
            }
            NetCommand::UpdateNickname(nickname) => {
                let clean = sanitize_nickname(&nickname);
                if clean != self.local_nickname {
                    self.local_nickname = clean.clone();
                    for peer in self.peers.values() {
                        peer.send_control(ControlMessage::NicknameUpdate {
                            nickname: clean.clone(),
                        });
                    }
                }
            }
            NetCommand::RefreshTicket => {
                if let (Some(ep), Some(room)) = (&self.endpoint, &self.active_room) {
                    let ticket = RoomTicket {
                        room_id: room.room_id,
                        room_secret: room.room_secret,
                        host_addr: ep.addr(),
                    };
                    if let Ok(encoded) = ticket.encode() {
                        let _ = self.evt_tx.send(NetEvent::TicketRefreshed { ticket: encoded });
                    }
                }
            }
            NetCommand::Shutdown => {}
        }
    }

    fn leave_room_internal(&mut self, notify_ui: bool) {
        self.active_room = None;
        self.dialing.clear();
        for (peer_id, handle) in self.peers.drain() {
            handle.close();
            if notify_ui {
                let _ = self.evt_tx.send(NetEvent::PeerDisconnected { id: peer_id });
            }
        }
        if notify_ui {
            let _ = self.evt_tx.send(NetEvent::RoomLeft);
        }
    }

    fn dial_peer(&mut self, addr: iroh::EndpointAddr) {
        let Some(ep) = &self.endpoint else { return };
        if addr.id == ep.id() {
            return;
        }
        if self.peers.contains_key(&addr.id) || self.dialing.contains(&addr.id) {
            return;
        }
        self.dialing.insert(addr.id);

        let ep = ep.clone();
        let peer_id = addr.id;
        let internal_tx = self.internal_tx.clone();
        tokio::spawn(async move {
            match tokio::time::timeout(
                Duration::from_secs(12),
                ep.connect(addr, VOXLINK_ALPN),
            )
            .await
            {
                Ok(Ok(conn)) => {
                    let _ = internal_tx.send(InternalEvent::DialSucceeded { peer_id, conn });
                }
                Ok(Err(err)) => {
                    let _ = internal_tx.send(InternalEvent::DialFailed {
                        peer_id,
                        error: err.to_string(),
                    });
                }
                Err(_) => {
                    let _ = internal_tx.send(InternalEvent::DialFailed {
                        peer_id,
                        error: "connection attempt timed out".to_string(),
                    });
                }
            }
        });
    }

    fn start_handshake(&self, conn: iroh::endpoint::Connection, initiator: bool) {
        let (Some(ep), Some(room)) = (&self.endpoint, &self.active_room) else {
            conn.close(0u32.into(), b"no active room");
            return;
        };
        let cfg = HandshakeConfig {
            room_id: room.room_id,
            room_secret: room.room_secret,
            local_nickname: self.local_nickname.clone(),
            local_addr: ep.addr(),
        };
        let peer_id = conn.remote_id();
        let session_tx = self.session_tx.clone();
        let voice_in_tx = self.voice_in_tx.clone();
        let internal_tx = self.internal_tx.clone();

        tokio::spawn(async move {
            match establish_peer_session(conn, initiator, cfg, session_tx, voice_in_tx).await {
                Ok((handle, adv)) => {
                    let _ = internal_tx.send(InternalEvent::SessionReady {
                        initiator,
                        handle,
                        adv,
                    });
                }
                Err(err) => {
                    let _ = internal_tx.send(InternalEvent::SessionFailed {
                        peer_id,
                        error: err.to_string(),
                    });
                }
            }
        });
    }

    fn handle_internal_event(&mut self, ev: InternalEvent) {
        match ev {
            InternalEvent::IncomingConnection(conn) => {
                let remote_id = conn.remote_id();
                let Some(ep) = &self.endpoint else { return };
                if self.active_room.is_none() {
                    conn.close(0u32.into(), b"not in room");
                    return;
                }
                // Deterministic tie-breaker if both peers dialed simultaneously:
                // keep the connection initiated by the smaller EndpointId.
                if self.peers.contains_key(&remote_id) && ep.id() < remote_id {
                    conn.close(0u32.into(), b"duplicate connection");
                    return;
                }
                self.start_handshake(conn, false);
            }
            InternalEvent::DialSucceeded { peer_id, conn } => {
                self.dialing.remove(&peer_id);
                if self.active_room.is_none() {
                    conn.close(0u32.into(), b"room left");
                    return;
                }
                if self.peers.contains_key(&peer_id) {
                    conn.close(0u32.into(), b"already connected");
                    return;
                }
                self.start_handshake(conn, true);
            }
            InternalEvent::DialFailed { peer_id, error } => {
                self.dialing.remove(&peer_id);
                tracing::warn!(%peer_id, %error, "failed to dial peer");
                if self.peers.is_empty() && self.active_room.is_some() {
                    let _ = self
                        .evt_tx
                        .send(NetEvent::Error(format!("Failed to connect: {error}")));
                }
            }
            InternalEvent::SessionReady {
                initiator,
                handle,
                adv,
            } => {
                let peer_id = handle.id;
                if self.active_room.is_none() {
                    handle.close();
                    return;
                }

                // If an existing handle exists due to simultaneous connection, replace cleanly.
                if let Some(old) = self.peers.remove(&peer_id) {
                    old.close();
                }

                // Full mesh gossip:
                // When accepting an incoming peer, share the current room's peer list with them
                // and announce the new peer to existing peers.
                if !initiator {
                    let existing_peers: Vec<PeerAdvertisement> = self
                        .peers
                        .values()
                        .map(|p| PeerAdvertisement {
                            id: p.id,
                            addr: p.addr.clone(),
                            nickname: p.nickname.clone(),
                        })
                        .collect();

                    if !existing_peers.is_empty() {
                        handle.send_control(ControlMessage::PeerList {
                            peers: existing_peers,
                        });
                    }

                    for other in self.peers.values() {
                        other.send_control(ControlMessage::PeerJoined { peer: adv.clone() });
                    }
                }

                let _ = self.evt_tx.send(NetEvent::PeerConnected {
                    id: peer_id,
                    nickname: handle.nickname.clone(),
                    conn_kind: handle.conn_kind,
                    rtt_ms: handle.rtt_ms,
                });
                self.peers.insert(peer_id, handle);
            }
            InternalEvent::SessionFailed { peer_id, error } => {
                self.dialing.remove(&peer_id);
                tracing::warn!(%peer_id, %error, "peer session handshake failed");
                let _ = self
                    .evt_tx
                    .send(NetEvent::Error(format!("Handshake failed: {error}")));
            }
        }
    }

    fn handle_session_event(&mut self, ev: PeerSessionEvent) {
        match ev {
            PeerSessionEvent::Control { peer_id, msg } => match msg {
                ControlMessage::PeerList { peers } => {
                    for peer in peers {
                        self.dial_peer(peer.addr);
                    }
                }
                ControlMessage::PeerJoined { peer } => {
                    self.dial_peer(peer.addr);
                }
                ControlMessage::NicknameUpdate { nickname } => {
                    let clean = sanitize_nickname(&nickname);
                    if let Some(p) = self.peers.get_mut(&peer_id) {
                        p.nickname = clean.clone();
                        let _ = self.evt_tx.send(NetEvent::PeerUpdated {
                            id: peer_id,
                            nickname: clean,
                            conn_kind: p.conn_kind,
                            rtt_ms: p.rtt_ms,
                        });
                    }
                }
                ControlMessage::Leave => {
                    if let Some(handle) = self.peers.remove(&peer_id) {
                        handle.close();
                        let _ = self.evt_tx.send(NetEvent::PeerDisconnected { id: peer_id });
                    }
                }
                ControlMessage::Hello { .. }
                | ControlMessage::Ping { .. }
                | ControlMessage::Pong { .. } => {}
            },
            PeerSessionEvent::Stats {
                peer_id,
                conn_kind,
                rtt_ms,
            } => {
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    if conn_kind != ConnectionKind::Connecting {
                        p.conn_kind = conn_kind;
                    }
                    if let Some(rtt) = rtt_ms {
                        p.rtt_ms = Some(rtt);
                    }
                    let _ = self.evt_tx.send(NetEvent::PeerUpdated {
                        id: peer_id,
                        nickname: p.nickname.clone(),
                        conn_kind: p.conn_kind,
                        rtt_ms: p.rtt_ms,
                    });
                }
            }
            PeerSessionEvent::Disconnected { peer_id, reason } => {
                tracing::info!(%peer_id, %reason, "peer disconnected");
                if let Some(handle) = self.peers.remove(&peer_id) {
                    handle.close();
                    let _ = self.evt_tx.send(NetEvent::PeerDisconnected { id: peer_id });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CodecId, VoicePacket};

    #[tokio::test]
    async fn two_endpoints_create_join_and_exchange_datagrams() {
        let ep1 = Endpoint::builder(presets::N0DisableRelay)
            .alpns(vec![VOXLINK_ALPN.to_vec()])
            .bind()
            .await
            .expect("bind ep1");
        let ep2 = Endpoint::builder(presets::N0DisableRelay)
            .alpns(vec![VOXLINK_ALPN.to_vec()])
            .bind()
            .await
            .expect("bind ep2");

        let ticket = RoomTicket::new(ep1.addr());
        let encoded = ticket.encode().unwrap();
        let decoded = RoomTicket::decode(&encoded).unwrap();

        let (s_tx1, _s_rx1) = mpsc::unbounded_channel();
        let (v_tx1, v_rx1) = crossbeam_channel::bounded(16);
        let (s_tx2, _s_rx2) = mpsc::unbounded_channel();
        let (v_tx2, _v_rx2) = crossbeam_channel::bounded(16);

        let hs1 = HandshakeConfig {
            room_id: ticket.room_id,
            room_secret: ticket.room_secret,
            local_nickname: "Host".to_string(),
            local_addr: ep1.addr(),
        };
        let hs2 = HandshakeConfig {
            room_id: decoded.room_id,
            room_secret: decoded.room_secret,
            local_nickname: "Friend".to_string(),
            local_addr: ep2.addr(),
        };

        let accept_fut = async {
            let incoming = ep1.accept().await.expect("incoming conn");
            let conn = incoming.await.expect("accept conn");
            establish_peer_session(conn, false, hs1, s_tx1, v_tx1)
                .await
                .expect("host session")
        };

        let dial_fut = async {
            let conn = ep2
                .connect(decoded.host_addr, VOXLINK_ALPN)
                .await
                .expect("dial host");
            establish_peer_session(conn, true, hs2, s_tx2, v_tx2)
                .await
                .expect("client session")
        };

        let ((host_handle, host_peer_adv), (client_handle, client_peer_adv)) =
            tokio::join!(accept_fut, dial_fut);

        assert_eq!(host_peer_adv.nickname, "Friend");
        assert_eq!(client_peer_adv.nickname, "Host");

        let test_pkt = VoicePacket {
            codec: CodecId::ImaAdpcm,
            seq: 7,
            timestamp: 6720,
            payload: Bytes::from_static(&[0xAA, 0xBB, 0xCC, 0xDD]),
        };
        client_handle.send_voice_datagram(test_pkt.encode());

        let received = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(pkt) = v_rx1.try_recv() {
                    return pkt;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("host should receive voice datagram");

        assert_eq!(received.peer_id, ep2.id());
        assert_eq!(received.packet, test_pkt);

        host_handle.close();
        client_handle.close();
        ep1.close().await;
        ep2.close().await;
    }
}
