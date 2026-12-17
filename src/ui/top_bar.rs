//! Top header bar styled after shadcn/ui: brand mark, nickname, room status/actions, theme toggle.

use std::time::{Duration, Instant};

use eframe::egui::{self, Margin, RichText, Stroke};

use crate::network::NetCommand;
use crate::ui::VoxLinkApp;
use crate::ui::components::{
    BadgeVariant, ButtonSize, ButtonVariant, shadcn_badge, shadcn_brand_mark, shadcn_button,
    shadcn_input,
};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let theme = app.theme;
    let frame = egui::Frame::new()
        .fill(theme.background)
        .inner_margin(Margin::symmetric(16, 10))
        .stroke(Stroke::new(1.0, theme.border));

    egui::Panel::top("voxlink_top_bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                shadcn_brand_mark(ui, &theme, 26.0);
                ui.label(
                    RichText::new("VoxLink")
                        .strong()
                        .size(15.0)
                        .color(theme.foreground),
                );
                shadcn_badge(ui, &theme, "v0.2.0", false, BadgeVariant::Outline);

                ui.add_space(4.0);
                ui.label(RichText::new("Nick").size(12.0).color(theme.muted_foreground));
                let nick_resp = shadcn_input(
                    ui,
                    &theme,
                    &mut app.nickname,
                    "Nickname",
                    118.0,
                    Some(24),
                );
                if nick_resp.changed() && app.room.is_some() {
                    let _ = app
                        .net_tx
                        .send(NetCommand::UpdateNickname(app.nickname.clone()));
                }

                if let Some(room) = &app.room {
                    ui.add_space(4.0);
                    let total_players = app.peers.len() + 1;
                    let room_label = format!("{}  •  {} online", room.short_code, total_players);
                    shadcn_badge(ui, &theme, &room_label, true, BadgeVariant::Success);

                    let just_copied = app
                        .copied_until
                        .is_some_and(|until| Instant::now() < until);
                    let (copy_label, copy_variant) = if just_copied {
                        ("Copied!", ButtonVariant::SuccessSoft)
                    } else {
                        ("Copy Ticket", ButtonVariant::Default)
                    };

                    if shadcn_button(ui, &theme, copy_label, copy_variant, ButtonSize::Sm).clicked()
                    {
                        let _ = app.net_tx.send(NetCommand::RefreshTicket);
                        ui.ctx().copy_text(room.ticket.clone());
                        app.copied_until = Some(Instant::now() + Duration::from_secs(2));
                    }

                    if shadcn_button(
                        ui,
                        &theme,
                        "Leave",
                        ButtonVariant::DestructiveSoft,
                        ButtonSize::Sm,
                    )
                    .clicked()
                    {
                        let _ = app.net_tx.send(NetCommand::LeaveRoom);
                    }
                } else {
                    ui.add_space(4.0);
                    if shadcn_button(
                        ui,
                        &theme,
                        "Create Room",
                        ButtonVariant::Default,
                        ButtonSize::Sm,
                    )
                    .clicked()
                    {
                        let _ = app.net_tx.send(NetCommand::CreateRoom {
                            nickname: app.nickname.clone(),
                        });
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_label = app.theme_mode.toggled().label();
                    if shadcn_button(ui, &theme, toggle_label, ButtonVariant::Ghost, ButtonSize::Sm)
                        .clicked()
                    {
                        app.set_theme_mode(ui.ctx(), app.theme_mode.toggled());
                    }
                });
            });
        });
}
