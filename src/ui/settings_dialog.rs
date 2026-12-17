//! Tabbed shadcn/ui Dialog for Audio Devices, Gain/AGC, Mic Test ("Let's Check"), and App preferences.

use std::sync::atomic::Ordering;

use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use crate::audio::AudioCommand;
use crate::audio::codec::active_codec_label;
use crate::audio::vad::PttKey;
use crate::ui::VoxLinkApp;
use crate::ui::components::{
    ButtonSize, ButtonVariant, shadcn_button, shadcn_card, shadcn_mic_meter, shadcn_separator,
    shadcn_setting_row, shadcn_slider, shadcn_tabs,
};
use crate::ui::theme::ThemeMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Audio,
    VoiceAndApp,
}

pub fn render(app: &mut VoxLinkApp, ctx: &egui::Context) {
    let theme = app.theme;
    let mut open = app.show_audio_settings;

    let win_frame = egui::Frame::new()
        .fill(theme.popover)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16));

    egui::Window::new("Settings")
        .open(&mut open)
        .frame(win_frame)
        .resizable(false)
        .collapsible(false)
        .default_width(450.0)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            shadcn_tabs(
                ui,
                &theme,
                &mut app.settings_tab,
                &[
                    (SettingsTab::Audio, "Audio"),
                    (SettingsTab::VoiceAndApp, "Voice & App"),
                ],
            );

            shadcn_separator(ui, &theme);

            match app.settings_tab {
                SettingsTab::Audio => render_audio_tab(app, ui),
                SettingsTab::VoiceAndApp => render_voice_and_app_tab(app, ctx, ui),
            }
        });

    if !open {
        app.audio_shared
            .mic_test_enabled
            .store(false, Ordering::Relaxed);
    }
    app.show_audio_settings = open;
}

fn render_audio_tab(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let theme = app.theme;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Input Device").size(12.5).strong().color(theme.foreground));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let selected_in = app
                .current_input_device
                .as_deref()
                .unwrap_or("System Default");
            egui::ComboBox::from_id_salt("voxlink_input_dev")
                .width(275.0)
                .selected_text(selected_in)
                .show_ui(ui, |ui| {
                    for dev in &app.input_devices {
                        let is_sel = app.current_input_device.as_deref() == Some(dev.as_str());
                        if ui.selectable_label(is_sel, dev).clicked() {
                            let _ = app
                                .audio_cmd_tx
                                .send(AudioCommand::SelectInputDevice(Some(dev.clone())));
                        }
                    }
                });
        });
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Output Device").size(12.5).strong().color(theme.foreground));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let selected_out = app
                .current_output_device
                .as_deref()
                .unwrap_or("System Default");
            egui::ComboBox::from_id_salt("voxlink_output_dev")
                .width(275.0)
                .selected_text(selected_out)
                .show_ui(ui, |ui| {
                    for dev in &app.output_devices {
                        let is_sel = app.current_output_device.as_deref() == Some(dev.as_str());
                        if ui.selectable_label(is_sel, dev).clicked() {
                            let _ = app
                                .audio_cmd_tx
                                .send(AudioCommand::SelectOutputDevice(Some(dev.clone())));
                        }
                    }
                });
        });
    });

    ui.horizontal(|ui| {
        if shadcn_button(ui, &theme, "Refresh Devices", ButtonVariant::Outline, ButtonSize::Sm)
            .clicked()
        {
            let _ = app.audio_cmd_tx.send(AudioCommand::RefreshDevices);
        }
        ui.label(
            RichText::new("Double-click any slider to reset")
                .size(11.0)
                .color(theme.muted_foreground),
        );
    });

    shadcn_separator(ui, &theme);

    // Gain & Volume section
    let mut mic_gain_pct = (app.audio_shared.mic_gain() * 100.0).round();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Mic Input Gain").size(12.5).strong().color(theme.foreground));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{mic_gain_pct:>3.0}%"))
                    .monospace()
                    .size(12.0)
                    .color(theme.muted_foreground),
            );
            if shadcn_slider(ui, &theme, &mut mic_gain_pct, 0.0..=400.0, 5.0, 220.0, Some(150.0))
                .changed()
            {
                app.audio_shared.set_mic_gain(mic_gain_pct / 100.0);
            }
        });
    });

    let mut agc_enabled = app.audio_shared.agc_enabled.load(Ordering::Relaxed);
    if shadcn_setting_row(
        ui,
        &theme,
        "Auto Gain Control (AGC)",
        "Automatically boosts quiet microphones before denoising",
        &mut agc_enabled,
    )
    .changed()
    {
        app.audio_shared
            .agc_enabled
            .store(agc_enabled, Ordering::Relaxed);
    }

    let mut master_pct = (app.audio_shared.master_volume() * 100.0).round();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Master Output").size(12.5).strong().color(theme.foreground));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{master_pct:>3.0}%"))
                    .monospace()
                    .size(12.0)
                    .color(theme.muted_foreground),
            );
            if shadcn_slider(ui, &theme, &mut master_pct, 0.0..=200.0, 5.0, 220.0, Some(120.0))
                .changed()
            {
                app.audio_shared.set_master_volume(master_pct / 100.0);
            }
        });
    });

    shadcn_separator(ui, &theme);

    // Mic Test & VAD Gate Card
    shadcn_card(ui, &theme, None, Margin::same(12), |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        let mut vad_thresh = app.audio_shared.vad_threshold();
        let ptt = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
        let level = app.audio_shared.local_level();
        let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Mic Test & VAD Sensitivity")
                    .size(12.5)
                    .strong()
                    .color(theme.foreground),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(if ptt {
                        "PTT Active".to_string()
                    } else {
                        format!("Gate {:.0}%", vad_thresh * 100.0)
                    })
                    .monospace()
                    .size(11.5)
                    .color(theme.muted_foreground),
                );
            });
        });

        shadcn_mic_meter(ui, &theme, level, vad_thresh, speaking, !ptt, 396.0, 12.0);

        if !ptt {
            ui.horizontal(|ui| {
                ui.label(RichText::new("VAD Gate").size(12.0).color(theme.muted_foreground));
                if shadcn_slider(ui, &theme, &mut vad_thresh, 0.0..=0.50, 0.005, 325.0, Some(0.08))
                    .changed()
                {
                    app.audio_shared.set_vad_threshold(vad_thresh);
                }
            });
        }

        let mut mic_test = app.audio_shared.mic_test_enabled.load(Ordering::Relaxed);
        let deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
        ui.horizontal(|ui| {
            let (btn_label, btn_variant) = if mic_test {
                ("Stop Testing", ButtonVariant::Destructive)
            } else {
                ("Let's Check (Mic Test)", ButtonVariant::Default)
            };
            if shadcn_button(ui, &theme, btn_label, btn_variant, ButtonSize::Sm).clicked() {
                mic_test = !mic_test;
                app.audio_shared
                    .mic_test_enabled
                    .store(mic_test, Ordering::Relaxed);
            }

            if mic_test {
                if deafened {
                    ui.label(
                        RichText::new("Deafened — un-deafen to hear playback.")
                            .size(11.5)
                            .color(theme.warning),
                    );
                } else {
                    ui.label(
                        RichText::new("Local loopback active (friends cannot hear).")
                            .size(11.5)
                            .color(theme.success),
                    );
                }
            } else {
                ui.label(
                    RichText::new("Preview Gain + AGC + RNNoise + Codec locally.")
                        .size(11.5)
                        .color(theme.muted_foreground),
                );
            }
        });
    });
}

fn render_voice_and_app_tab(
    app: &mut VoxLinkApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
) {
    let theme = app.theme;

    let mut rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
    if shadcn_setting_row(
        ui,
        &theme,
        "RNNoise Suppression",
        "Pure-Rust nnnoiseless denoiser removes keyboard & fan noise",
        &mut rnnoise,
    )
    .changed()
    {
        app.audio_shared
            .noise_suppression
            .store(rnnoise, Ordering::Relaxed);
    }

    shadcn_separator(ui, &theme);

    let mut ptt_enabled = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
    if shadcn_setting_row(
        ui,
        &theme,
        "Push-to-Talk Mode",
        "Hold key to transmit (works globally in fullscreen games)",
        &mut ptt_enabled,
    )
    .changed()
    {
        app.audio_shared
            .ptt_enabled
            .store(ptt_enabled, Ordering::Relaxed);
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("Push-to-Talk Key").size(12.5).color(theme.foreground));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("voxlink_ptt_key")
                .width(180.0)
                .selected_text(app.selected_ptt_key.label())
                .show_ui(ui, |ui| {
                    for key in PttKey::ALL {
                        if ui
                            .selectable_label(app.selected_ptt_key == key, key.label())
                            .clicked()
                        {
                            app.selected_ptt_key = key;
                            app.audio_shared
                                .ptt_vkey
                                .store(key.vkey(), Ordering::Relaxed);
                        }
                    }
                });
        });
    });

    shadcn_separator(ui, &theme);

    shadcn_setting_row(
        ui,
        &theme,
        "Minimize to System Tray",
        "Hide to Windows notification area instead of exiting on X",
        &mut app.hide_to_tray_on_close,
    );

    shadcn_separator(ui, &theme);

    let mut next_mode = app.theme_mode;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new("Appearance").size(13.0).strong().color(theme.foreground));
            ui.label(
                RichText::new("shadcn/ui Zinc theme mode")
                    .size(11.5)
                    .color(theme.muted_foreground),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            shadcn_tabs(
                ui,
                &theme,
                &mut next_mode,
                &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
            );
        });
    });
    if next_mode != app.theme_mode {
        app.set_theme_mode(ctx, next_mode);
    }

    ui.add_space(4.0);
    shadcn_card(ui, &theme, None, Margin::symmetric(12, 8), |ui| {
        ui.label(
            RichText::new(format!(
                "Codec: {}  •  48 kHz mono, 20 ms frames  •  VoxLink v0.2.0",
                active_codec_label()
            ))
            .monospace()
            .size(11.0)
            .color(theme.muted_foreground),
        );
    });
}
