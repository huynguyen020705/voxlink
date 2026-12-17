//! Bottom control dock styled after shadcn/ui: Mute, Deafen, RNNoise, VAD/PTT, Mic Meter, Settings.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Margin, Stroke};

use crate::audio::AudioCommand;
use crate::ui::VoxLinkApp;
use crate::ui::components::{ButtonSize, ButtonVariant, shadcn_button, shadcn_mic_meter};

pub fn render(app: &mut VoxLinkApp, ui: &mut egui::Ui) {
    let theme = app.theme;
    let frame = egui::Frame::new()
        .fill(theme.background)
        .inner_margin(Margin::symmetric(16, 10))
        .stroke(Stroke::new(1.0, theme.border));

    egui::Panel::bottom("voxlink_bottom_bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Mute Mic toggle
                let mut muted = app.audio_shared.mic_muted.load(Ordering::Relaxed);
                let (mute_label, mute_variant) = if muted {
                    ("Mic Muted", ButtonVariant::Destructive)
                } else {
                    ("Mic Live", ButtonVariant::Outline)
                };
                if shadcn_button(ui, &theme, mute_label, mute_variant, ButtonSize::Sm).clicked() {
                    muted = !muted;
                    app.audio_shared.mic_muted.store(muted, Ordering::Relaxed);
                }

                // Deafen toggle
                let mut deafened = app.audio_shared.deafened.load(Ordering::Relaxed);
                let (deaf_label, deaf_variant) = if deafened {
                    ("Deafened", ButtonVariant::Destructive)
                } else {
                    ("Audio On", ButtonVariant::Outline)
                };
                if shadcn_button(ui, &theme, deaf_label, deaf_variant, ButtonSize::Sm).clicked() {
                    deafened = !deafened;
                    app.audio_shared.deafened.store(deafened, Ordering::Relaxed);
                }

                // RNNoise toggle
                let mut rnnoise = app.audio_shared.noise_suppression.load(Ordering::Relaxed);
                let (rn_label, rn_variant) = if rnnoise {
                    ("RNNoise: ON", ButtonVariant::SuccessSoft)
                } else {
                    ("RNNoise: OFF", ButtonVariant::Outline)
                };
                if shadcn_button(ui, &theme, rn_label, rn_variant, ButtonSize::Sm).clicked() {
                    rnnoise = !rnnoise;
                    app.audio_shared
                        .noise_suppression
                        .store(rnnoise, Ordering::Relaxed);
                }

                // VAD / Push-to-Talk toggle
                let mut ptt = app.audio_shared.ptt_enabled.load(Ordering::Relaxed);
                let ptt_label = if ptt {
                    format!("PTT [{}]", app.selected_ptt_key.label())
                } else {
                    "Mode: VAD".to_string()
                };
                let ptt_variant = if ptt {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Outline
                };
                if shadcn_button(ui, &theme, &ptt_label, ptt_variant, ButtonSize::Sm).clicked() {
                    ptt = !ptt;
                    app.audio_shared.ptt_enabled.store(ptt, Ordering::Relaxed);
                }

                ui.add_space(4.0);

                // Slim live mic level meter
                let level = app.audio_shared.local_level();
                let vad_thresh = app.audio_shared.vad_threshold();
                let speaking = app.audio_shared.local_speaking.load(Ordering::Relaxed);
                shadcn_mic_meter(ui, &theme, level, vad_thresh, speaking, !ptt, 130.0, 8.0);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings_variant = if app.show_audio_settings {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Outline
                    };
                    if shadcn_button(ui, &theme, "Settings", settings_variant, ButtonSize::Sm)
                        .clicked()
                    {
                        app.show_audio_settings = !app.show_audio_settings;
                        if app.show_audio_settings {
                            let _ = app.audio_cmd_tx.send(AudioCommand::RefreshDevices);
                        }
                    }
                });
            });
        });
}
