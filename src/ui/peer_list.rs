//! Central panel styled after shadcn/ui: alerts, lobby card, local card, and peer cards.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Margin, RichText};

use crate::audio::AudioCommand;
use crate::audio::codec::active_codec_label;
use crate::network::NetCommand;
use crate::protocol::ConnectionKind;
use crate::ui::components::{
    BadgeVariant, ButtonSize, ButtonVariant, shadcn_alert, shadcn_avatar, shadcn_badge,
    shadcn_button, shadcn_button_enabled, shadcn_card, shadcn_input, shadcn_mic_meter,
    shadcn_separator, shadcn_slider,
};
use crate::ui::settings_dialog::SettingsTab;
use crate::ui::theme::ShadcnTheme;
use crate::ui::{PeerUiState, VoxLinkApp};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let theme = app.theme;
    let panel_frame = egui::Frame::new()
        .fill(theme.background)
        .inner_margin(Margin::same(18));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ui, |ui| {
            // Dismissible shadcn Alert banner
            let mut dismiss_banner = false;
            if let Some((msg, is_error, _)) = &app.status_banner {
                dismiss_banner = shadcn_alert(ui, &theme, msg, *is_error);
                ui.add_space(12.0);
            }
            if dismiss_banner {
                app.status_banner = None;
            }

            if app.room.is_none() {
                render_lobby(app, ui, &theme);
                return;
            }

            render_local_card(app, ui, &theme);
            ui.add_space(16.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Connected Peers")
                        .strong()
                        .size(13.0)
                        .color(theme.foreground),
                );
                shadcn_badge(
                    ui,
                    &theme,
                    &app.peers.len().to_string(),
                    false,
                    BadgeVariant::Secondary,
                );
            });
            ui.add_space(8.0);

            if app.peers.is_empty() {
                shadcn_card(ui, &theme, None, Margin::same(24), |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Waiting for friends to join")
                                .size(14.5)
                                .strong()
                                .color(theme.foreground),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Copy your Room Ticket and share it with up to 5 friends. All audio connects directly over P2P QUIC.",
                            )
                            .size(12.5)
                            .color(theme.muted_foreground),
                        );
                        ui.add_space(12.0);
                        if let Some(room) = &app.room {
                            if shadcn_button(
                                ui,
                                &theme,
                                "Copy Room Ticket",
                                ButtonVariant::Outline,
                                ButtonSize::Sm,
                            )
                            .clicked()
                            {
                                let _ = app.net_tx.send(NetCommand::RefreshTicket);
                                ui.ctx().copy_text(room.ticket.clone());
                                app.copied_until =
                                    Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                            }
                        }
                    });
                });
            } else {
                let mut volume_updates = Vec::new();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for peer in &mut app.peers {
                            if let Some(new_vol) = render_peer_card(ui, &theme, peer) {
                                volume_updates.push((peer.id, new_vol));
                            }
                            ui.add_space(8.0);
                        }
                    });
                for (peer_id, volume) in volume_updates {
                    let _ = app
                        .audio_cmd_tx
                        .send(AudioCommand::SetPeerVolume { peer_id, volume });
                }
            }
        });
}

fn render_lobby(app: &mut VoxLinkApp, ui: &mut egui::Ui, theme: &ShadcnTheme) {
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        ui.allocate_ui(egui::vec2(520.0, 0.0), |ui| {
            shadcn_card(ui, theme, None, Margin::same(24), |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;

                ui.label(
                    RichText::new("Voice Rooms")
                        .size(20.0)
                        .strong()
                        .color(theme.foreground),
                );
                ui.label(
                    RichText::new(
                        "Serverless P2P gaming voice chat over encrypted QUIC datagrams with automatic NAT traversal.",
                    )
                    .size(12.5)
                    .color(theme.muted_foreground),
                );

                ui.add_space(2.0);
                if shadcn_button(
                    ui,
                    theme,
                    "Create New Room",
                    ButtonVariant::Default,
                    ButtonSize::Md,
                )
                .clicked()
                {
                    let _ = app.net_tx.send(NetCommand::CreateRoom {
                        nickname: app.nickname.clone(),
                    });
                }

                ui.add_space(4.0);
                shadcn_separator(ui, theme);
                ui.add_space(2.0);

                ui.label(
                    RichText::new("Join with a Room Ticket")
                        .size(13.0)
                        .strong()
                        .color(theme.foreground),
                );

                let mut join_triggered = false;
                let can_join = !app.join_ticket_input.trim().is_empty();
                ui.horizontal(|ui| {
                    let ticket_edit = shadcn_input(
                        ui,
                        theme,
                        &mut app.join_ticket_input,
                        "Paste Room Ticket (vox1:...)",
                        356.0,
                        None,
                    );
                    if shadcn_button_enabled(
                        ui,
                        theme,
                        can_join,
                        "Join Room",
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                    )
                    .clicked()
                    {
                        join_triggered = true;
                    }
                    if can_join
                        && ticket_edit.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        join_triggered = true;
                    }
                });

                if join_triggered {
                    let ticket = app.join_ticket_input.trim().to_string();
                    let _ = app.net_tx.send(NetCommand::JoinRoom {
                        ticket,
                        nickname: app.nickname.clone(),
                    });
                }

                ui.add_space(4.0);
                shadcn_separator(ui, theme);
                ui.add_space(2.0);

                // Mic readiness check strip
                let level = app.audio_shared.local_level();
                let vad_thresh = app.audio_shared.vad_threshold();
                let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
                let ptt = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Mic Ready")
                            .size(12.0)
                            .color(theme.muted_foreground),
                    );
                    shadcn_mic_meter(ui, theme, level, vad_thresh, speaking, !ptt, 145.0, 8.0);
                    shadcn_badge(ui, theme, active_codec_label(), false, BadgeVariant::Outline);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if shadcn_button(ui, theme, "Test Mic", ButtonVariant::Outline, ButtonSize::Sm)
                            .clicked()
                        {
                            app.settings_tab = SettingsTab::Audio;
                            app.show_audio_settings = true;
                            let _ = app.audio_cmd_tx.send(AudioCommand::RefreshDevices);
                        }
                    });
                });
            });
        });
    });
}

fn render_local_card(app: &VoxLinkApp, ui: &mut egui::Ui, theme: &ShadcnTheme) {
    let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
    let muted = app.audio_shared.mic_muted.load(Ordering::Relaxed);
    let deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
    let rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
    let agc = app.audio_shared.agc_enabled.load(Ordering::Relaxed);
    let short_id = app
        .room
        .as_ref()
        .map(|r| r.local_id.to_string().chars().take(12).collect::<String>())
        .unwrap_or_default();

    let stroke_override = if speaking { Some(theme.success) } else { None };
    shadcn_card(ui, theme, stroke_override, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            shadcn_avatar(ui, theme, &app.nickname, speaking, muted || deafened);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} (You)", app.nickname))
                            .strong()
                            .size(14.0)
                            .color(theme.foreground),
                    );
                    shadcn_badge(ui, theme, "Host / Mesh", false, BadgeVariant::Secondary);
                    if muted {
                        shadcn_badge(ui, theme, "Muted", false, BadgeVariant::Destructive);
                    }
                    if deafened {
                        shadcn_badge(ui, theme, "Deafened", false, BadgeVariant::Destructive);
                    }
                    if agc {
                        shadcn_badge(ui, theme, "AGC", false, BadgeVariant::Success);
                    }
                    if rnnoise {
                        shadcn_badge(ui, theme, "RNNoise", false, BadgeVariant::Success);
                    }
                });
                ui.label(
                    RichText::new(format!("node:{short_id}...  •  {}", active_codec_label()))
                        .monospace()
                        .size(11.5)
                        .color(theme.muted_foreground),
                );
            });
        });
    });
}

fn render_peer_card(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    peer: &mut PeerUiState,
) -> Option<f32> {
    let mut updated_volume = None;
    let stroke_override = if peer.speaking {
        Some(theme.success)
    } else {
        None
    };

    shadcn_card(ui, theme, stroke_override, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            shadcn_avatar(ui, theme, &peer.nickname, peer.speaking, false);
            ui.add_space(8.0);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&peer.nickname)
                            .strong()
                            .size(14.0)
                            .color(theme.foreground),
                    );

                    let kind_variant = match peer.conn_kind {
                        ConnectionKind::Direct => BadgeVariant::Success,
                        ConnectionKind::Relay => BadgeVariant::Warning,
                        ConnectionKind::Connecting => BadgeVariant::Secondary,
                    };
                    shadcn_badge(ui, theme, peer.conn_kind.label(), true, kind_variant);

                    let ping_text = match peer.rtt_ms {
                        Some(ms) => format!("{ms} ms"),
                        None => "-- ms".to_string(),
                    };
                    let ping_color = match peer.rtt_ms {
                        Some(ms) if ms < 60 => theme.success,
                        Some(ms) if ms < 140 => theme.warning,
                        Some(_) => theme.destructive,
                        None => theme.muted_foreground,
                    };
                    ui.label(
                        RichText::new(ping_text)
                            .monospace()
                            .size(11.5)
                            .color(ping_color),
                    );
                });

                let short_id: String = peer.id.to_string().chars().take(12).collect();
                ui.label(
                    RichText::new(format!("peer:{short_id}..."))
                        .monospace()
                        .size(11.0)
                        .color(theme.muted_foreground),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut pct = (peer.volume * 100.0).round();
                ui.label(
                    RichText::new(format!("{pct:>3.0}%"))
                        .monospace()
                        .size(12.0)
                        .color(theme.muted_foreground),
                );
                if shadcn_slider(ui, theme, &mut pct, 0.0..=300.0, 5.0, 128.0, Some(100.0))
                    .changed()
                {
                    peer.volume = (pct / 100.0).clamp(0.0, 3.0);
                    updated_volume = Some(peer.volume);
                }
                ui.label(RichText::new("Vol").size(12.0).color(theme.muted_foreground));
            });
        });
    });

    updated_volume
}
