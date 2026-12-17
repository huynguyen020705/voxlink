//! Central panel: status banner, local user status card, and connected peers list
//! with green speaking rings, Direct vs Relay badges, live RTT ping, and per-peer volume sliders.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

use crate::audio::AudioCommand;
use crate::audio::codec::active_codec_label;
use crate::protocol::ConnectionKind;
use crate::ui::{Palette, PeerUiState, VoxLinkApp};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let panel_frame = egui::Frame::new()
        .fill(Palette::BG_CANVAS)
        .inner_margin(Margin::same(16));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ui, |ui| {
            // Dismissible error / info banner
            let mut dismiss_banner = false;
            if let Some((msg, is_error, _)) = &app.status_banner {
                let bg = if *is_error {
                    Color32::from_rgb(68, 28, 34)
                } else {
                    Color32::from_rgb(28, 42, 64)
                };
                let border = if *is_error {
                    Palette::RED
                } else {
                    Palette::ACCENT
                };

                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(msg).color(Color32::WHITE).size(12.5));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("X").clicked() {
                                        dismiss_banner = true;
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(10.0);
            }
            if dismiss_banner {
                app.status_banner = None;
            }

            if app.room.is_none() {
                render_welcome(ui);
                return;
            }

            render_local_card(app, ui);
            ui.add_space(14.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("CONNECTED PEERS ({})", app.peers.len()))
                        .strong()
                        .size(11.5)
                        .color(Palette::TEXT_MUTED),
                );
            });
            ui.add_space(6.0);

            if app.peers.is_empty() {
                egui::Frame::new()
                    .fill(Palette::BG_PANEL)
                    .stroke(Stroke::new(1.0, Palette::BORDER))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Waiting for friends to join...")
                                    .size(15.0)
                                    .strong()
                                    .color(Palette::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(
                                    "Click \"Copy Room Ticket\" above and send it to up to 5 friends.",
                                )
                                .size(12.5)
                                .color(Palette::TEXT_MUTED),
                            );
                        });
                    });
            } else {
                let mut volume_updates = Vec::new();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for peer in &mut app.peers {
                            if let Some(new_vol) = render_peer_card(ui, peer) {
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

fn render_welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(44.0);
        egui::Frame::new()
            .fill(Palette::BG_PANEL)
            .stroke(Stroke::new(1.0, Palette::BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.set_max_width(480.0);
                ui.label(
                    RichText::new("Pure P2P Gaming Voice Chat")
                        .size(20.0)
                        .strong()
                        .color(Palette::TEXT_PRIMARY),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Zero central servers. Direct encrypted QUIC voice datagrams with automatic NAT hole-punching and relay fallback.",
                    )
                    .size(13.0)
                    .color(Palette::TEXT_MUTED),
                );
                ui.add_space(16.0);
                ui.label(
                    RichText::new("1. Click Create Room to generate a shareable Room Ticket.")
                        .color(Palette::TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new("2. Or paste a friend's ticket at the top and click Join Room.")
                        .color(Palette::TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new("3. Adjust mic, RNNoise, VAD/PTT, and per-friend volume below.")
                        .color(Palette::TEXT_PRIMARY),
                );
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("Active Codec: {}", active_codec_label()))
                        .size(11.5)
                        .color(Palette::ACCENT),
                );
            });
    });
}

fn render_local_card(app: &VoxLinkApp, ui: &mut egui::Ui) {
    let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
    let muted = app.audio_shared.mic_muted.load(Ordering::Relaxed);
    let deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
    let rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
    let short_id = app
        .room
        .as_ref()
        .map(|r| {
            let s = r.local_id.to_string();
            s.chars().take(10).collect::<String>()
        })
        .unwrap_or_default();

    egui::Frame::new()
        .fill(Palette::BG_PANEL)
        .stroke(Stroke::new(
            if speaking { 1.5 } else { 1.0 },
            if speaking {
                Palette::GREEN
            } else {
                Palette::BORDER
            },
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_avatar_ring(ui, &app.nickname, speaking, muted || deafened);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} (You)", app.nickname))
                                .strong()
                                .size(14.5)
                                .color(Palette::TEXT_PRIMARY),
                        );
                        draw_pill(ui, "HOST/MESH", Palette::ACCENT);
                        if muted {
                            draw_pill(ui, "MUTED", Palette::RED);
                        }
                        if deafened {
                            draw_pill(ui, "DEAFENED", Palette::RED);
                        }
                        if rnnoise {
                            draw_pill(ui, "RNNoise ON", Color32::from_rgb(38, 92, 68));
                        }
                    });
                    ui.label(
                        RichText::new(format!("Node {short_id}…  •  {}", active_codec_label()))
                            .size(11.5)
                            .color(Palette::TEXT_MUTED),
                    );
                });
            });
        });
}

fn render_peer_card(ui: &mut egui::Ui, peer: &mut PeerUiState) -> Option<f32> {
    let mut updated_volume = None;
    let border_color = if peer.speaking {
        Palette::GREEN
    } else {
        Palette::BORDER
    };

    egui::Frame::new()
        .fill(Palette::BG_CARD)
        .stroke(Stroke::new(if peer.speaking { 1.5 } else { 1.0 }, border_color))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_avatar_ring(ui, &peer.nickname, peer.speaking, false);
                ui.add_space(8.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&peer.nickname)
                                .strong()
                                .size(14.5)
                                .color(Palette::TEXT_PRIMARY),
                        );

                        let kind_color = match peer.conn_kind {
                            ConnectionKind::Direct => Palette::GREEN,
                            ConnectionKind::Relay => Palette::AMBER,
                            ConnectionKind::Connecting => Palette::TEXT_MUTED,
                        };
                        draw_pill(ui, peer.conn_kind.label(), kind_color);

                        let ping_text = match peer.rtt_ms {
                            Some(ms) => format!("{ms} ms"),
                            None => "-- ms".to_string(),
                        };
                        let ping_color = match peer.rtt_ms {
                            Some(ms) if ms < 60 => Palette::GREEN,
                            Some(ms) if ms < 140 => Palette::AMBER,
                            Some(_) => Palette::RED,
                            None => Palette::TEXT_MUTED,
                        };
                        ui.label(RichText::new(ping_text).size(12.0).color(ping_color));
                    });

                    let short_id: String = peer.id.to_string().chars().take(12).collect();
                    ui.label(
                        RichText::new(format!("Peer {short_id}…"))
                            .size(11.0)
                            .color(Palette::TEXT_MUTED),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut pct = (peer.volume * 100.0).round();
                    ui.label(
                        RichText::new(format!("{pct:.0}%"))
                            .size(12.0)
                            .color(Palette::TEXT_MUTED),
                    );
                    let slider = egui::Slider::new(&mut pct, 0.0..=300.0)
                        .show_value(false)
                        .step_by(5.0);
                    if ui.add_sized([120.0, 18.0], slider).changed() {
                        peer.volume = (pct / 100.0).clamp(0.0, 3.0);
                        updated_volume = Some(peer.volume);
                    }
                    ui.label(RichText::new("Vol").size(12.0).color(Palette::TEXT_MUTED));
                });
            });
        });

    updated_volume
}

fn draw_avatar_ring(ui: &mut egui::Ui, nickname: &str, speaking: bool, muted: bool) {
    let size = Vec2::splat(38.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let center = rect.center();
    let painter = ui.painter();

    let bg = if muted {
        Color32::from_rgb(72, 34, 40)
    } else {
        Palette::BG_WIDGET
    };
    painter.circle_filled(center, 16.0, bg);

    if speaking {
        painter.circle_stroke(center, 18.0, Stroke::new(3.0, Palette::GREEN));
    } else if muted {
        painter.circle_stroke(center, 17.5, Stroke::new(2.0, Palette::RED));
    } else {
        painter.circle_stroke(center, 17.0, Stroke::new(1.0, Palette::BORDER));
    }

    let initial = nickname
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(15.0),
        Color32::WHITE,
    );
}

fn draw_pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.linear_multiply(0.22))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.75)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(10.5).strong().color(color));
        });
}
