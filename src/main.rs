#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod network;
mod protocol;
mod tray;
mod ui;

use std::sync::Arc;

use eframe::egui;
use tokio::sync::mpsc;

use crate::audio::AudioEngine;
use crate::network::{MeshManager, NetCommand};
use crate::ui::VoxLinkApp;

fn main() -> eframe::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("voxlink=info,warn")),
        )
        .init();

    // Channels bridging UI <-> Network <-> Audio threads
    let (net_cmd_tx, net_cmd_rx) = crossbeam_channel::unbounded();
    let (net_evt_tx, net_evt_rx) = crossbeam_channel::unbounded();
    let (audio_evt_tx, audio_evt_rx) = crossbeam_channel::unbounded();

    // Real-time voice packet channels:
    // - incoming: iroh datagram readers -> audio jitter buffers (bounded, non-blocking)
    // - outgoing: audio capture DSP -> iroh mesh fan-out (bounded, non-blocking)
    let (voice_in_tx, voice_in_rx) = crossbeam_channel::bounded(128);
    let (voice_out_tx, voice_out_rx) = mpsc::channel(16);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("voxlink-tokio")
        .build()
        .expect("failed to initialize tokio runtime");

    let mesh = MeshManager::new(net_cmd_rx, net_evt_tx, voice_out_rx, voice_in_tx);
    let net_handle = rt.spawn(mesh.run());

    let mut audio_engine = AudioEngine::spawn(voice_in_rx, voice_out_tx, audio_evt_tx);
    let audio_shared = Arc::clone(&audio_engine.shared);
    let audio_cmd_tx = audio_engine.cmd_sender();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([840.0, 560.0])
            .with_min_inner_size([660.0, 440.0])
            .with_icon(Arc::new(egui::IconData {
                rgba: ui::icon::build_icon_rgba(32),
                width: 32,
                height: 32,
            }))
            .with_title("VoxLink — P2P Gaming Voice"),
        ..Default::default()
    };

    let shutdown_net_tx = net_cmd_tx.clone();
    let res = eframe::run_native(
        "VoxLink",
        options,
        Box::new(move |cc| {
            Ok(Box::new(VoxLinkApp::new(
                cc,
                net_cmd_tx,
                net_evt_rx,
                audio_cmd_tx,
                audio_evt_rx,
                audio_shared,
            )))
        }),
    );

    let _ = shutdown_net_tx.send(NetCommand::Shutdown);
    audio_engine.shutdown();
    rt.block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), net_handle).await;
    });
    rt.shutdown_timeout(std::time::Duration::from_secs(1));

    res
}
