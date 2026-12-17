//! Minimal shadcn/ui-styled egui user interface for VoxLink.

pub mod bottom_bar;
pub mod components;
pub mod icon;
pub mod peer_list;
pub mod settings_dialog;
pub mod theme;
pub mod top_bar;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::vad::PttKey;
use crate::audio::{AudioCommand, AudioEvent, AudioSharedState};
use crate::network::{NetCommand, NetEvent};
use crate::protocol::{ConnectionKind, PeerId};
use crate::tray::{TrayAction, TrayController};
use crate::ui::settings_dialog::SettingsTab;
use crate::ui::theme::{ShadcnTheme, ThemeMode};

#[derive(Debug, Clone)]
pub struct PeerUiState {
    pub id: PeerId,
    pub nickname: String,
    pub conn_kind: ConnectionKind,
    pub rtt_ms: Option<u32>,
    pub speaking: bool,
    pub volume: f32, // 0.0..=3.0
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
    pub settings_tab: SettingsTab,
    pub hide_to_tray_on_close: bool,
    pub selected_ptt_key: PttKey,
    pub status_banner: Option<(String, bool, Instant)>, // (message, is_error, created_at)
    pub copied_until: Option<Instant>,

    pub theme_mode: ThemeMode,
    pub theme: ShadcnTheme,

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
        theme::install_system_fonts(&cc.egui_ctx);
        let theme_mode = ThemeMode::Dark;
        let shadcn_theme = theme::apply_shadcn_theme(&cc.egui_ctx, theme_mode);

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
            settings_tab: SettingsTab::Audio,
            hide_to_tray_on_close,
            selected_ptt_key,
            status_banner: None,
            copied_until: None,
            theme_mode,
            theme: shadcn_theme,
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

    pub fn set_theme_mode(&mut self, ctx: &egui::Context, mode: ThemeMode) {
        if self.theme_mode != mode {
            self.theme_mode = mode;
            self.theme = theme::apply_shadcn_theme(ctx, mode);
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
                        format!("Room {short_code} created — copy the Room Ticket to invite friends."),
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
                    self.set_banner("Disconnected from room.".to_string(), false);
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
            settings_dialog::render(self, ui.ctx());
        }

        // ~30 FPS refresh for live mic level meter and speaking rings with negligible CPU load.
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.net_tx.send(NetCommand::Shutdown);
        let _ = self.audio_cmd_tx.send(AudioCommand::Shutdown);
    }
}
