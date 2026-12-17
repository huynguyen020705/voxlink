//! Bottom control bar (Mute, Deafen, RNNoise, VAD/PTT, live Mic Meter) & Audio Settings popup.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

use crate::audio::AudioCommand;
use crate::audio::codec::active_codec_label;
use crate::audio::vad::PttKey;
use crate::ui::{Palette, VoxLinkApp};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new()
        .fill(Palette::BG_PANEL)
        .inner_margin(Margin::symmetric(14, 10))
        .stroke(Stroke::new(1.0, Palette::BORDER));

    egui::Panel::bottom("voxlink_bottom_bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Mute Mic toggle
                let mut muted = app.audio_shared.mic_muted.load(Ordering::Relaxed);
                let mute_btn = egui::Button::new(
                    RichText::new(if muted { "Mic Muted" } else { "Mic Live" })
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(if muted {
                    Palette::RED
                } else {
                    Palette::BG_WIDGET
                });
                if ui.add(mute_btn).clicked() {
                    muted = !muted;
                    app.audio_shared.mic_muted.store(muted, Ordering::Relaxed);
                }

                // Deafen toggle
                let mut deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
                let deaf_btn = egui::Button::new(
                    RichText::new(if deafened { "Deafened" } else { "Audio On" })
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(if deafened {
                    Palette::RED
                } else {
                    Palette::BG_WIDGET
                });
                if ui.add(deaf_btn).clicked() {
                    deafened = !deafened;
                    app.audio_shared.deafened.store(deafened, Ordering::Relaxed);
                }

                // RNNoise Noise Suppression toggle
                let mut rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
                let rn_btn = egui::Button::new(
                    RichText::new(if rnnoise {
                        "RNNoise: ON"
                    } else {
                        "RNNoise: OFF"
                    })
                    .color(Color32::WHITE),
                )
                .fill(if rnnoise {
                    Color32::from_rgb(30, 96, 62)
                } else {
                    Palette::BG_WIDGET
                });
                if ui.add(rn_btn).clicked() {
                    rnnoise = !rnnoise;
                    app.audio_shared
                        .noise_suppression
                        .store(rnnoise, Ordering::Relaxed);
                }

                // VAD / Push-to-Talk mode toggle
                let mut ptt = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
                let ptt_label = if ptt {
                    format!("PTT [{}]", app.selected_ptt_key.label())
                } else {
                    "Mode: VAD".to_string()
                };
                let ptt_btn = egui::Button::new(RichText::new(ptt_label).color(Color32::WHITE))
                    .fill(if ptt {
                        Palette::ACCENT
                    } else {
                        Palette::BG_WIDGET
                    });
                if ui.add(ptt_btn).clicked() {
                    ptt = !ptt;
                    app.audio_shared.ptt_enabled.store(ptt, Ordering::Relaxed);
                }

                ui.separator();

                // Compact live mic meter with VAD threshold line
                let level = app.audio_shared.local_level();
                let vad_thresh = app.audio_shared.vad_threshold();
                let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
                draw_mic_meter(ui, level, vad_thresh, speaking, !ptt, 125.0, 14.0);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings_btn = egui::Button::new(
                        RichText::new("Audio Settings").color(Color32::WHITE),
                    )
                    .fill(if app.show_audio_settings {
                        Palette::ACCENT
                    } else {
                        Palette::BG_WIDGET
                    });
                    if ui.add(settings_btn).clicked() {
                        app.show_audio_settings = !app.show_audio_settings;
                        if app.show_audio_settings {
                            let _ = app.audio_cmd_tx.send(AudioCommand::RefreshDevices);
                        }
                    }
                });
            });
        });
}

pub fn render_audio_settings_window(app: &mut VoxLinkApp, ctx: &egui::Context) {
    let mut open = app.show_audio_settings;
    egui::Window::new("Audio Settings")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_width(410.0)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            // Input device dropdown
            ui.horizontal(|ui| {
                ui.label(RichText::new("Input Device:").strong());
                let selected_in = app
                    .current_input_device
                    .as_deref()
                    .unwrap_or("System Default");
                egui::ComboBox::from_id_salt("voxlink_input_dev")
                    .width(240.0)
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

            // Output device dropdown
            ui.horizontal(|ui| {
                ui.label(RichText::new("Output Device:").strong());
                let selected_out = app
                    .current_output_device
                    .as_deref()
                    .unwrap_or("System Default");
                egui::ComboBox::from_id_salt("voxlink_output_dev")
                    .width(240.0)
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

            if ui.button("Refresh Audio Devices").clicked() {
                let _ = app.audio_cmd_tx.send(AudioCommand::RefreshDevices);
            }

            ui.separator();

            // Mic input gain, AGC, and Master speaker output volume
            let mut mic_gain_pct = (app.audio_shared.mic_gain() * 100.0).round();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mic Input Gain:").strong());
                if ui
                    .add(
                        egui::Slider::new(&mut mic_gain_pct, 0.0..=400.0)
                            .step_by(5.0)
                            .suffix("%"),
                    )
                    .changed()
                {
                    app.audio_shared.set_mic_gain(mic_gain_pct / 100.0);
                }
            });

            let mut agc_enabled = app.audio_shared.agc_enabled.load(Ordering::Relaxed);
            if ui
                .checkbox(
                    &mut agc_enabled,
                    "Auto Gain Control (AGC — boost quiet mics automatically)",
                )
                .changed()
            {
                app.audio_shared
                    .agc_enabled
                    .store(agc_enabled, Ordering::Relaxed);
            }

            let mut master_pct = (app.audio_shared.master_volume() * 100.0).round();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Master Output:").strong());
                if ui
                    .add(
                        egui::Slider::new(&mut master_pct, 0.0..=200.0)
                            .step_by(5.0)
                            .suffix("%"),
                    )
                    .changed()
                {
                    app.audio_shared.set_master_volume(master_pct / 100.0);
                }
            });

            ui.separator();

            // VAD Threshold slider + live mic level meter
            let mut vad_thresh = app.audio_shared.vad_threshold();
            let ptt = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
            ui.label(
                RichText::new("Voice Activity Detection (VAD) Threshold").strong(),
            );
            let level = app.audio_shared.local_level();
            let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
            draw_mic_meter(ui, level, vad_thresh, speaking, !ptt, 370.0, 18.0);

            ui.horizontal(|ui| {
                let slider = egui::Slider::new(&mut vad_thresh, 0.0..=0.50)
                    .step_by(0.005)
                    .text("Gate");
                if ui.add_enabled(!ptt, slider).changed() {
                    app.audio_shared.set_vad_threshold(vad_thresh);
                }
            });

            // Discord-style Mic Test (self-loopback)
            let mut mic_test = app.audio_shared.mic_test_enabled.load(Ordering::Relaxed);
            let deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                let test_btn = egui::Button::new(
                    RichText::new(if mic_test {
                        "Stop Testing"
                    } else {
                        "Let's Check (Mic Test)"
                    })
                    .color(Color32::WHITE)
                    .strong(),
                )
                .fill(if mic_test {
                    Palette::RED
                } else {
                    Palette::ACCENT
                });
                if ui.add(test_btn).clicked() {
                    mic_test = !mic_test;
                    app.audio_shared
                        .mic_test_enabled
                        .store(mic_test, Ordering::Relaxed);
                }
                if mic_test {
                    if deafened {
                        ui.label(
                            RichText::new("Audio is Deafened — un-deafen to hear yourself.")
                                .size(11.5)
                                .color(Palette::AMBER),
                        );
                    } else {
                        ui.label(
                            RichText::new("Loopback active (local only — friends cannot hear).")
                                .size(11.5)
                                .color(Palette::GREEN),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new("Hear how your mic sounds after AGC + RNNoise + Codec.")
                            .size(11.5)
                            .color(Palette::TEXT_MUTED),
                    );
                }
            });

            ui.separator();

            // RNNoise & Push-to-Talk settings
            let mut rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
            if ui
                .checkbox(&mut rnnoise, "Enable RNNoise Suppression (nnnoiseless)")
                .changed()
            {
                app.audio_shared
                    .noise_suppression
                    .store(rnnoise, Ordering::Relaxed);
            }

            let mut ptt_enabled = ptt;
            if ui
                .checkbox(&mut ptt_enabled, "Use Push-to-Talk (works globally in games)")
                .changed()
            {
                app.audio_shared
                    .ptt_enabled
                    .store(ptt_enabled, Ordering::Relaxed);
            }

            ui.horizontal(|ui| {
                ui.label("Push-to-Talk Key:");
                egui::ComboBox::from_id_salt("voxlink_ptt_key")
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

            ui.checkbox(
                &mut app.hide_to_tray_on_close,
                "Minimize to System Tray when clicking X",
            );

            ui.separator();
            ui.label(
                RichText::new(format!("Codec: {}  •  48 kHz mono, 20 ms frames", active_codec_label()))
                    .size(11.5)
                    .color(Palette::TEXT_MUTED),
            );
        });
    if !open {
        app.audio_shared
            .mic_test_enabled
            .store(false, Ordering::Relaxed);
    }
    app.show_audio_settings = open;
}

fn draw_mic_meter(
    ui: &mut egui::Ui,
    level: f32,
    vad_threshold: f32,
    speaking: bool,
    show_threshold: bool,
    width: f32,
    height: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(14, 16, 21));
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Palette::BORDER),
        egui::StrokeKind::Inside,
    );

    let fill_frac = level.clamp(0.0, 1.0);
    if fill_frac > 0.005 {
        let mut fill_rect = rect.shrink(2.0);
        fill_rect.max.x = fill_rect.min.x + fill_rect.width() * fill_frac;
        let bar_color = if speaking {
            Palette::GREEN
        } else {
            Palette::ACCENT
        };
        painter.rect_filled(fill_rect, CornerRadius::same(2), bar_color);
    }

    if show_threshold {
        // Note: threshold slider spans 0.0..=0.50 on settings, while meter spans 0.0..=1.0
        let tx = rect.min.x + rect.width() * vad_threshold.clamp(0.0, 1.0);
        painter.line_segment(
            [egui::pos2(tx, rect.min.y + 1.0), egui::pos2(tx, rect.max.y - 1.0)],
            Stroke::new(2.0, Palette::AMBER),
        );
    }
}
