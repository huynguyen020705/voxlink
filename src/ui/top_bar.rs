//! Top bar UI: Nickname input, Create Room, Join Room, and 1-click Copy Room Ticket.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Margin, RichText, Stroke};

use crate::network::NetCommand;
use crate::ui::{Palette, VoxLinkApp};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new()
        .fill(Palette::BG_PANEL)
        .inner_margin(Margin::symmetric(14, 10))
        .stroke(Stroke::new(1.0, Palette::BORDER));

    egui::Panel::top("voxlink_top_bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // App brand badge
                ui.label(
                    RichText::new("VOXLINK")
                        .strong()
                        .size(15.0)
                        .color(Palette::ACCENT),
                );
                ui.separator();

                // Nickname input
                ui.label(RichText::new("Nick:").color(Palette::TEXT_MUTED).size(12.5));
                let nick_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.nickname)
                        .desired_width(115.0)
                        .char_limit(24)
                        .hint_text("Nickname"),
                );
                if nick_resp.changed() && app.room.is_some() {
                    let _ = app
                        .net_tx
                        .send(NetCommand::UpdateNickname(app.nickname.clone()));
                }

                ui.separator();

                if let Some(room) = &app.room {
                    // Active room pill
                    let total_players = app.peers.len() + 1;
                    ui.label(
                        RichText::new(format!(
                            "Room {}  •  {} online",
                            room.short_code, total_players
                        ))
                        .strong()
                        .color(Palette::GREEN)
                        .size(13.0),
                    );

                    let just_copied = app
                        .copied_until
                        .is_some_and(|until| Instant::now() < until);
                    let copy_label = if just_copied {
                        "Copied!"
                    } else {
                        "Copy Room Ticket"
                    };
                    let copy_btn = egui::Button::new(
                        RichText::new(copy_label).color(Color32::WHITE).strong(),
                    )
                    .fill(if just_copied {
                        Palette::GREEN
                    } else {
                        Palette::ACCENT
                    });

                    if ui.add(copy_btn).clicked() {
                        let _ = app.net_tx.send(NetCommand::RefreshTicket);
                        ui.ctx().copy_text(room.ticket.clone());
                        app.copied_until = Some(Instant::now() + Duration::from_secs(2));
                    }

                    let leave_btn =
                        egui::Button::new(RichText::new("Leave").color(Color32::WHITE).strong())
                            .fill(Palette::RED);
                    if ui.add(leave_btn).clicked() {
                        let _ = app.net_tx.send(NetCommand::LeaveRoom);
                    }
                } else {
                    let create_btn = egui::Button::new(
                        RichText::new("Create Room").color(Color32::WHITE).strong(),
                    )
                    .fill(Palette::ACCENT);

                    if ui.add(create_btn).clicked() {
                        let _ = app.net_tx.send(NetCommand::CreateRoom {
                            nickname: app.nickname.clone(),
                        });
                    }

                    ui.separator();

                    let ticket_edit = ui.add(
                        egui::TextEdit::singleline(&mut app.join_ticket_input)
                            .desired_width(220.0)
                            .hint_text("Paste Room Ticket (vox1:...)"),
                    );

                    let can_join = !app.join_ticket_input.trim().is_empty();
                    let join_clicked = ui
                        .add_enabled(can_join, egui::Button::new("Join Room"))
                        .clicked();
                    let enter_pressed =
                        can_join && ticket_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    if join_clicked || enter_pressed {
                        let ticket = app.join_ticket_input.trim().to_string();
                        let _ = app.net_tx.send(NetCommand::JoinRoom {
                            ticket,
                            nickname: app.nickname.clone(),
                        });
                    }
                }
            });
        });
}
