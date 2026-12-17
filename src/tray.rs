//! Windows system tray icon and menu controller (`tray-icon`).

use std::sync::Arc;

use anyhow::{Context, Result};
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::ui::icon::build_icon_rgba;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ToggleMute,
    ToggleDeafen,
    Quit,
}

/// Owns the Windows notification-area tray icon for the lifetime of the app.
pub struct TrayController {
    _tray: TrayIcon,
}

impl TrayController {
    pub fn new(
        egui_ctx: egui::Context,
        tx: crossbeam_channel::Sender<TrayAction>,
    ) -> Result<Self> {
        let menu = Menu::new();
        let show_item = MenuItem::new("Show VoxLink", true, None);
        let mute_item = MenuItem::new("Mute / Unmute Mic", true, None);
        let deafen_item = MenuItem::new("Deafen / Undeafen", true, None);
        let quit_item = MenuItem::new("Quit VoxLink", true, None);

        let show_id = show_item.id().clone();
        let mute_id = mute_item.id().clone();
        let deafen_id = deafen_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append_items(&[
            &show_item,
            &mute_item,
            &deafen_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .context("failed to build tray menu")?;

        let rgba = build_icon_rgba(32);
        let icon = Icon::from_rgba(rgba, 32, 32).context("failed to create tray RGBA icon")?;

        let tray = TrayIconBuilder::new()
            .with_tooltip("VoxLink — P2P Gaming Voice")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .context("failed to create system tray icon")?;

        let click_tx = tx.clone();
        let click_ctx = egui_ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            let open_requested = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if open_requested {
                let _ = click_tx.send(TrayAction::Show);
                click_ctx.request_repaint();
            }
        }));

        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = if event.id == show_id {
                Some(TrayAction::Show)
            } else if event.id == mute_id {
                Some(TrayAction::ToggleMute)
            } else if event.id == deafen_id {
                Some(TrayAction::ToggleDeafen)
            } else if event.id == quit_id {
                Some(TrayAction::Quit)
            } else {
                None
            };
            if let Some(act) = action {
                let _ = tx.send(act);
                egui_ctx.request_repaint();
            }
        })));

        Ok(Self { _tray: tray })
    }
}
