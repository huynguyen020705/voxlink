//! Minimal gaming dark-mode egui user interface for VoxLink.

pub mod bottom_bar;
pub mod icon;
pub mod peer_list;
pub mod top_bar;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Stroke};

use crate::audio::vad::PttKey;
use crate::audio::{AudioCommand, AudioEvent, AudioSharedState};
use crate::network::{NetCommand, NetEvent};
use crate::protocol::{ConnectionKind, PeerId};
use crate::tray::{TrayAction, TrayController};

pub struct Palette;

impl Palette {
    pub const BG_CANVAS: Color32 = Color32::from_rgb(17, 19, 24); // #111318
    pub const BG_PANEL: Color32 = Color32::from_rgb(26, 29, 36); // #1A1D24
    pub const BG_CARD: Color32 = Color32::from_rgb(33, 37, 46);
    pub const BG_WIDGET: Color32 = Color32::from_rgb(42, 47, 58);
    pub const BORDER: Color32 = Color32::from_rgb(54, 60, 74);
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 238, 245);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 156, 174);
    pub const ACCENT: Color32 = Color32::from_rgb(88, 101, 242); // #5865F2
    pub const GREEN: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
    pub const AMBER: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
    pub const RED: Color32 = Color32::from_rgb(239, 68, 68); // #EF4444
}

#[derive(Debug, Clone)]
pub struct PeerUiState {
    pub id: PeerId,
    pub nickname: String,
    pub conn_kind: ConnectionKind,
    pub rtt_ms: Option<u32>,
    pub speaking: bool,
    pub volume: f32, // 0.0..=2.0
}

pub struct RoomUiState {
    pub ticket: String,
    pub short_code: String,
    pub local_id: PeerId,
}

pub struct VoxLinkApp {
    pub nickname: String,
    pub join_ticket_input: String,
    pub room: Option<RoomUiState>,
    pub peers: Vec<PeerUiState>,

    pub input_devices: Vec<String>,
    pub output_devices: Vec<String>,
    pub current_input_device: Option<String>,
    pub current_output_device: Option<String>,

    pub show_audio_settings: bool,
    pub hide_to_tray_on_close: bool,
    pub selected_ptt_key: PttKey,
    pub status_banner: Option<(String, bool, Instant)>, // (message, is_error, created_at)
    pub copied_until: Option<Instant>,

    allow_close: bool,
    hidden_to_tray: bool,
    tray_rx: crossbeam_channel::Receiver<TrayAction>,
    _tray: Option<TrayController>,

    pub net_tx: crossbeam_channel::Sender<NetCommand>,
    pub net_rx: crossbeam_channel::Receiver<NetEvent>,
    pub audio_cmd_tx: crossbeam_channel::Sender<AudioCommand>,
    pub audio_evt_rx: crossbeam_channel::Receiver<AudioEvent>,
    pub audio_shared: Arc<AudioSharedState>,
}

impl VoxLinkApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        net_tx: crossbeam_channel::Sender<NetCommand>,
        net_rx: crossbeam_channel::Receiver<NetEvent>,
        audio_cmd_tx: crossbeam_channel::Sender<AudioCommand>,
        audio_evt_rx: crossbeam_channel::Receiver<AudioEvent>,
        audio_shared: Arc<AudioSharedState>,
    ) -> Self {
        apply_gaming_dark_theme(&cc.egui_ctx);

        let default_nick = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Player".to_string());

        let selected_ptt_key = PttKey::from_vkey(audio_shared.ptt_vkey.load(Ordering::Relaxed));
        let (tray_tx, tray_rx) = crossbeam_channel::unbounded();
        let tray = match TrayController::new(cc.egui_ctx.clone(), tray_tx) {
            Ok(ctrl) => Some(ctrl),
            Err(err) => {
                tracing::warn!(?err, "failed to initialize system tray icon");
                None
            }
        };
        let hide_to_tray_on_close = tray.is_some();

        Self {
            nickname: default_nick,
            join_ticket_input: String::new(),
            room: None,
            peers: Vec::new(),
            input_devices: Vec::new(),
            output_devices: Vec::new(),
            current_input_device: None,
            current_output_device: None,
            show_audio_settings: false,
            hide_to_tray_on_close,
            selected_ptt_key,
            status_banner: None,
            copied_until: None,
            allow_close: false,
            hidden_to_tray: false,
            tray_rx,
            _tray: tray,
            net_tx,
            net_rx,
            audio_cmd_tx,
            audio_evt_rx,
            audio_shared,
        }
    }

    fn poll_events(&mut self) {
        while let Ok(ev) = self.net_rx.try_recv() {
            match ev {
                NetEvent::RoomCreated {
                    ticket,
                    short_code,
                    local_id,
                } => {
                    self.room = Some(RoomUiState {
                        ticket,
                        short_code: short_code.clone(),
                        local_id,
                    });
                    self.peers.clear();
                    self.set_banner(
                        format!("Room {short_code} created — copy the Room Ticket to invite friends!"),
                        false,
                    );
                }
                NetEvent::RoomJoined {
                    ticket,
                    short_code,
                    local_id,
                } => {
                    self.room = Some(RoomUiState {
                        ticket,
                        short_code,
                        local_id,
                    });
                    self.peers.clear();
                }
                NetEvent::TicketRefreshed { ticket } => {
                    if let Some(room) = &mut self.room {
                        room.ticket = ticket;
                    }
                }
                NetEvent::RoomLeft => {
                    for p in &self.peers {
                        let _ = self.audio_cmd_tx.send(AudioCommand::RemovePeer(p.id));
                    }
                    self.room = None;
                    self.peers.clear();
                    self.set_banner("Disconnected from room".to_string(), false);
                }
                NetEvent::PeerConnected {
                    id,
                    nickname,
                    conn_kind,
                    rtt_ms,
                } => {
                    if let Some(existing) = self.peers.iter_mut().find(|p| p.id == id) {
                        existing.nickname = nickname;
                        existing.conn_kind = conn_kind;
                        existing.rtt_ms = rtt_ms;
                    } else {
                        self.peers.push(PeerUiState {
                            id,
                            nickname,
                            conn_kind,
                            rtt_ms,
                            speaking: false,
                            volume: 1.0,
                        });
                    }
                }
                NetEvent::PeerUpdated {
                    id,
                    nickname,
                    conn_kind,
                    rtt_ms,
                } => {
                    if let Some(peer) = self.peers.iter_mut().find(|p| p.id == id) {
                        peer.nickname = nickname;
                        peer.conn_kind = conn_kind;
                        peer.rtt_ms = rtt_ms;
                    }
                }
                NetEvent::PeerDisconnected { id } => {
                    self.peers.retain(|p| p.id != id);
                    let _ = self.audio_cmd_tx.send(AudioCommand::RemovePeer(id));
                }
                NetEvent::Status(msg) => {
                    self.set_banner(msg, false);
                }
                NetEvent::Error(err) => {
                    self.set_banner(err, true);
                }
            }
        }

        while let Ok(ev) = self.audio_evt_rx.try_recv() {
            match ev {
                AudioEvent::Devices {
                    inputs,
                    outputs,
                    current_input,
                    current_output,
                } => {
                    self.input_devices = inputs;
                    self.output_devices = outputs;
                    self.current_input_device = current_input;
                    self.current_output_device = current_output;
                }
                AudioEvent::PeerSpeaking(changes) => {
                    for (peer_id, speaking) in changes {
                        if let Some(peer) = self.peers.iter_mut().find(|p| p.id == peer_id) {
                            peer.speaking = speaking;
                        }
                    }
                }
                AudioEvent::Error(err) => {
                    self.set_banner(err, true);
                }
            }
        }

        // Auto-expire non-error status banners after 6 seconds.
        if let Some((_, is_err, created)) = &self.status_banner {
            if !*is_err && created.elapsed() > Duration::from_secs(6) {
                self.status_banner = None;
            }
        }
    }

    pub fn set_banner(&mut self, msg: String, is_error: bool) {
        self.status_banner = Some((msg, is_error, Instant::now()));
    }
}

impl eframe::App for VoxLinkApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();

        while let Ok(action) = self.tray_rx.try_recv() {
            match action {
                TrayAction::Show => {
                    self.hidden_to_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::ToggleMute => {
                    let prev = self.audio_shared.mic_muted.load(Ordering::Relaxed);
                    self.audio_shared.mic_muted.store(!prev, Ordering::Relaxed);
                }
                TrayAction::ToggleDeafen => {
                    let prev = self.audio_shared.deafened.load(Ordering::Relaxed);
                    self.audio_shared.deafened.store(!prev, Ordering::Relaxed);
                }
                TrayAction::Quit => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.hide_to_tray_on_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden_to_tray = true;
        }

        if self.hidden_to_tray {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Support holding UI-focused PTT key even while window is focused
        let ptt_enabled = self.audio_shared.ptt_enabled.load(Ordering::Relaxed);
        if ptt_enabled {
            let ui_held = match self.selected_ptt_key {
                PttKey::V => ui.input(|i| i.key_down(egui::Key::V)),
                _ => false,
            };
            self.audio_shared
                .ptt_ui_held
                .store(ui_held, Ordering::Relaxed);
        } else {
            self.audio_shared.ptt_ui_held.store(false, Ordering::Relaxed);
        }

        top_bar::render(self, ui);
        bottom_bar::render(self, ui);
        peer_list::render(self, ui);

        if self.show_audio_settings {
            bottom_bar::render_audio_settings_window(self, ui.ctx());
        }

        // ~30 FPS refresh for live mic level meter and speaking rings with negligible CPU load.
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.net_tx.send(NetCommand::Shutdown);
        let _ = self.audio_cmd_tx.send(AudioCommand::Shutdown);
    }
}

fn apply_gaming_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Palette::BG_CANVAS;
    visuals.window_fill = Palette::BG_PANEL;
    visuals.extreme_bg_color = Color32::from_rgb(12, 14, 18);
    visuals.faint_bg_color = Palette::BG_CARD;

    visuals.widgets.noninteractive.bg_fill = Palette::BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Palette::TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Palette::BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = Palette::BG_WIDGET;
    visuals.widgets.inactive.weak_bg_fill = Palette::BG_WIDGET;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Palette::TEXT_PRIMARY);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Palette::BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(54, 60, 74);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 60, 74);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Palette::ACCENT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = Palette::ACCENT;
    visuals.widgets.active.weak_bg_fill = Palette::ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = Palette::ACCENT.linear_multiply(0.5);
    visuals.selection.stroke = Stroke::new(1.0, Palette::ACCENT);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0, Palette::BORDER);

    ctx.set_visuals(visuals);
}
