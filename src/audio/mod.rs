//! Real-time audio engine: WASAPI (`cpal`) capture/playback, lock-free SPSC rings,
//! resampling, RNNoise + VAD/PTT, codec, jitter buffer, and multi-peer mixing.

pub mod codec;
pub mod jitter;
pub mod mixer;
pub mod resampler;
pub mod vad;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use tokio::sync::mpsc;

use crate::audio::codec::{VoiceDecoder, VoiceEncoder};
use crate::audio::mixer::AudioMixer;
use crate::audio::resampler::{LinearResampler, downmix_interleaved_to_mono};
use crate::audio::vad::{AudioPreprocessor, PttKey, is_vkey_pressed};
use crate::protocol::{FRAME_SAMPLES, IncomingVoicePacket, PeerId, SAMPLE_RATE, VoicePacket};

/// Commands sent from the UI thread to the dedicated audio worker thread.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    SelectInputDevice(Option<String>),
    SelectOutputDevice(Option<String>),
    RefreshDevices,
    SetPeerVolume { peer_id: PeerId, volume: f32 },
    RemovePeer(PeerId),
    Shutdown,
}

/// Events emitted by the audio worker thread to the UI thread.
#[derive(Debug, Clone)]
pub enum AudioEvent {
    Devices {
        inputs: Vec<String>,
        outputs: Vec<String>,
        current_input: Option<String>,
        current_output: Option<String>,
    },
    PeerSpeaking(Vec<(PeerId, bool)>),
    Error(String),
}

/// Lock-free atomic state shared across UI and audio threads with zero contention.
pub struct AudioSharedState {
    pub mic_muted: AtomicBool,
    pub deafened: AtomicBool,
    pub noise_suppression: AtomicBool,
    pub agc_enabled: AtomicBool,
    /// Local self-loopback mic test (like Discord "Let's Check").
    pub mic_test_enabled: AtomicBool,
    /// Manual mic input gain percentage (`0..=400`, default `150` = 1.5x).
    pub mic_gain_pct: AtomicU32,
    /// Master output speaker volume percentage (`0..=200`, default `120` = 1.2x).
    pub master_volume_pct: AtomicU32,
    /// VAD threshold stored as `0..=1000` (representing `0.0..=1.0`).
    pub vad_threshold_milli: AtomicU32,
    pub ptt_enabled: AtomicBool,
    pub ptt_vkey: AtomicI32,
    pub ptt_ui_held: AtomicBool,
    pub local_speaking: AtomicBool,
    /// `f32::to_bits` of the smoothed normalized mic level (`0.0..=1.0`).
    pub local_level_bits: AtomicU32,
}

impl AudioSharedState {
    pub fn new() -> Self {
        Self {
            mic_muted: AtomicBool::new(false),
            deafened: AtomicBool::new(false),
            noise_suppression: AtomicBool::new(true),
            agc_enabled: AtomicBool::new(true),
            mic_test_enabled: AtomicBool::new(false),
            mic_gain_pct: AtomicU32::new(150),
            master_volume_pct: AtomicU32::new(120),
            vad_threshold_milli: AtomicU32::new(80), // 0.08 default
            ptt_enabled: AtomicBool::new(false),
            ptt_vkey: AtomicI32::new(PttKey::V.vkey()),
            ptt_ui_held: AtomicBool::new(false),
            local_speaking: AtomicBool::new(false),
            local_level_bits: AtomicU32::new(0.0_f32.to_bits()),
        }
    }

    pub fn mic_gain(&self) -> f32 {
        (self.mic_gain_pct.load(Ordering::Relaxed) as f32 / 100.0).clamp(0.0, 4.0)
    }

    pub fn set_mic_gain(&self, gain: f32) {
        let pct = (gain.clamp(0.0, 4.0) * 100.0).round() as u32;
        self.mic_gain_pct.store(pct, Ordering::Relaxed);
    }

    pub fn master_volume(&self) -> f32 {
        (self.master_volume_pct.load(Ordering::Relaxed) as f32 / 100.0).clamp(0.0, 2.0)
    }

    pub fn set_master_volume(&self, vol: f32) {
        let pct = (vol.clamp(0.0, 2.0) * 100.0).round() as u32;
        self.master_volume_pct.store(pct, Ordering::Relaxed);
    }

    pub fn vad_threshold(&self) -> f32 {
        (self.vad_threshold_milli.load(Ordering::Relaxed) as f32 / 1000.0).clamp(0.0, 1.0)
    }

    pub fn set_vad_threshold(&self, v: f32) {
        let milli = (v.clamp(0.0, 1.0) * 1000.0).round() as u32;
        self.vad_threshold_milli.store(milli, Ordering::Relaxed);
    }

    pub fn local_level(&self) -> f32 {
        f32::from_bits(self.local_level_bits.load(Ordering::Relaxed))
    }
}

/// 100% safe lock-free Single-Producer Single-Consumer ring buffer for `f32` audio samples.
///
/// Backed by `Box<[AtomicU32]>` storing `f32::to_bits`, ensuring zero mutexes and zero
/// heap allocations inside real-time WASAPI audio callbacks.
pub struct SpscFloatRing {
    buf: Box<[AtomicU32]>,
    cap: usize,
    head: AtomicUsize, // read index (owned by consumer)
    tail: AtomicUsize, // write index (owned by producer)
}

impl SpscFloatRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(2);
        let buf = (0..cap).map(|_| AtomicU32::new(0)).collect::<Vec<_>>().into_boxed_slice();
        Self {
            buf,
            cap,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    pub fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        if tail >= head {
            tail - head
        } else {
            self.cap - head + tail
        }
    }

    /// Producer-only: pushes as many samples as fit, dropping overflow rather than blocking.
    pub fn push_slice(&self, samples: &[f32]) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let mut tail = self.tail.load(Ordering::Relaxed);
        let free = if head > tail {
            head - tail - 1
        } else {
            self.cap - tail + head - 1
        };
        let to_write = samples.len().min(free);
        for &s in &samples[..to_write] {
            self.buf[tail].store(s.to_bits(), Ordering::Relaxed);
            tail += 1;
            if tail == self.cap {
                tail = 0;
            }
        }
        self.tail.store(tail, Ordering::Release);
        to_write
    }

    /// Consumer-only: pops up to `dst.len()` samples, returning the number popped.
    pub fn pop_slice(&self, dst: &mut [f32]) -> usize {
        let mut head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        let avail = if tail >= head {
            tail - head
        } else {
            self.cap - head + tail
        };
        let to_read = dst.len().min(avail);
        for out in &mut dst[..to_read] {
            *out = f32::from_bits(self.buf[head].load(Ordering::Relaxed));
            head += 1;
            if head == self.cap {
                head = 0;
            }
        }
        self.head.store(head, Ordering::Release);
        to_read
    }
}

/// Handle to the dedicated audio worker thread.
pub struct AudioEngine {
    pub shared: Arc<AudioSharedState>,
    cmd_tx: crossbeam_channel::Sender<AudioCommand>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl AudioEngine {
    pub fn spawn(
        voice_in_rx: crossbeam_channel::Receiver<IncomingVoicePacket>,
        voice_out_tx: mpsc::Sender<bytes::Bytes>,
        evt_tx: crossbeam_channel::Sender<AudioEvent>,
    ) -> Self {
        let shared = Arc::new(AudioSharedState::new());
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let worker_shared = Arc::clone(&shared);

        let thread = std::thread::Builder::new()
            .name("voxlink-audio".to_string())
            .spawn(move || {
                run_audio_worker(worker_shared, cmd_rx, evt_tx, voice_in_rx, voice_out_tx);
            })
            .expect("failed to spawn voxlink-audio thread");

        Self {
            shared,
            cmd_tx,
            thread: Some(thread),
        }
    }

    pub fn cmd_sender(&self) -> crossbeam_channel::Sender<AudioCommand> {
        self.cmd_tx.clone()
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(AudioCommand::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct ActiveStreams {
    _in_stream: Option<Stream>,
    _out_stream: Option<Stream>,
    in_ring: Arc<SpscFloatRing>,
    out_ring: Arc<SpscFloatRing>,
    in_sample_rate: u32,
    out_sample_rate: u32,
    current_input: Option<String>,
    current_output: Option<String>,
}

fn device_name(device: &Device) -> String {
    device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "Unknown Audio Device".to_string())
}

fn list_devices(host: &cpal::Host) -> (Vec<String>, Vec<String>) {
    let inputs = host
        .input_devices()
        .map(|devs| devs.map(|d| device_name(&d)).collect())
        .unwrap_or_default();
    let outputs = host
        .output_devices()
        .map(|devs| devs.map(|d| device_name(&d)).collect())
        .unwrap_or_default();
    (inputs, outputs)
}

fn open_input_stream(
    host: &cpal::Host,
    preferred: Option<&str>,
    ring: Arc<SpscFloatRing>,
    evt_tx: &crossbeam_channel::Sender<AudioEvent>,
) -> Option<(Stream, u32, String)> {
    let device = preferred
        .and_then(|name| {
            host.input_devices()
                .ok()
                .and_then(|mut devs| devs.find(|d| device_name(d) == name))
        })
        .or_else(|| host.default_input_device());

    let Some(device) = device else {
        let _ = evt_tx.send(AudioEvent::Error("No microphone input device found".to_string()));
        return None;
    };

    let dev_name = device_name(&device);
    let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(err) => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Failed to query input config for '{dev_name}': {err}"
            )));
            return None;
        }
    };

    let sample_rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.config();

    let err_tx = evt_tx.clone();
    let err_fn = move |err: cpal::Error| {
        if err.kind() == cpal::ErrorKind::Xrun {
            tracing::debug!(?err, "transient mic buffer xrun");
            return;
        }
        tracing::warn!(?err, "cpal input stream error");
        let _ = err_tx.send(AudioEvent::Error(format!("Mic stream error: {err}")));
    };

    let stream_res = match sample_format {
        SampleFormat::F32 => {
            let mut mono_buf = Vec::with_capacity(2048);
            device.build_input_stream(
                config,
                move |data: &[f32], _| {
                    mono_buf.clear();
                    downmix_interleaved_to_mono(data, channels, &mut mono_buf);
                    ring.push_slice(&mono_buf);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let mut float_buf = Vec::with_capacity(4096);
            let mut mono_buf = Vec::with_capacity(2048);
            device.build_input_stream(
                config,
                move |data: &[i16], _| {
                    float_buf.clear();
                    float_buf.extend(data.iter().map(|&s| s as f32 / 32768.0));
                    mono_buf.clear();
                    downmix_interleaved_to_mono(&float_buf, channels, &mut mono_buf);
                    ring.push_slice(&mono_buf);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let mut float_buf = Vec::with_capacity(4096);
            let mut mono_buf = Vec::with_capacity(2048);
            device.build_input_stream(
                config,
                move |data: &[u16], _| {
                    float_buf.clear();
                    float_buf.extend(data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0));
                    mono_buf.clear();
                    downmix_interleaved_to_mono(&float_buf, channels, &mut mono_buf);
                    ring.push_slice(&mono_buf);
                },
                err_fn,
                None,
            )
        }
        other => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Unsupported input sample format: {other:?}"
            )));
            return None;
        }
    };

    match stream_res {
        Ok(stream) => {
            if let Err(err) = stream.play() {
                let _ = evt_tx.send(AudioEvent::Error(format!(
                    "Failed to start mic stream: {err}"
                )));
                return None;
            }
            Some((stream, sample_rate, dev_name))
        }
        Err(err) => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Failed to open mic '{dev_name}': {err}"
            )));
            None
        }
    }
}

fn open_output_stream(
    host: &cpal::Host,
    preferred: Option<&str>,
    ring: Arc<SpscFloatRing>,
    evt_tx: &crossbeam_channel::Sender<AudioEvent>,
) -> Option<(Stream, u32, String)> {
    let device = preferred
        .and_then(|name| {
            host.output_devices()
                .ok()
                .and_then(|mut devs| devs.find(|d| device_name(d) == name))
        })
        .or_else(|| host.default_output_device());

    let Some(device) = device else {
        let _ = evt_tx.send(AudioEvent::Error("No speaker output device found".to_string()));
        return None;
    };

    let dev_name = device_name(&device);
    let supported = match device.default_output_config() {
        Ok(c) => c,
        Err(err) => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Failed to query output config for '{dev_name}': {err}"
            )));
            return None;
        }
    };

    let sample_rate = supported.sample_rate();
    let channels = (supported.channels() as usize).max(1);
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.config();

    let err_tx = evt_tx.clone();
    let err_fn = move |err: cpal::Error| {
        if err.kind() == cpal::ErrorKind::Xrun {
            tracing::debug!(?err, "transient speaker buffer xrun");
            return;
        }
        tracing::warn!(?err, "cpal output stream error");
        let _ = err_tx.send(AudioEvent::Error(format!("Speaker stream error: {err}")));
    };

    let stream_res = match sample_format {
        SampleFormat::F32 => {
            let mut mono_tmp = Vec::with_capacity(2048);
            device.build_output_stream(
                config,
                move |out: &mut [f32], _| {
                    let frames = out.len() / channels;
                    mono_tmp.resize(frames, 0.0);
                    let got = ring.pop_slice(&mut mono_tmp[..frames]);
                    mono_tmp[got..].fill(0.0);
                    for (frame_out, &s) in out.chunks_exact_mut(channels).zip(mono_tmp.iter()) {
                        frame_out.fill(s);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let mut mono_tmp = Vec::with_capacity(2048);
            device.build_output_stream(
                config,
                move |out: &mut [i16], _| {
                    let frames = out.len() / channels;
                    mono_tmp.resize(frames, 0.0);
                    let got = ring.pop_slice(&mut mono_tmp[..frames]);
                    mono_tmp[got..].fill(0.0);
                    for (frame_out, &s) in out.chunks_exact_mut(channels).zip(mono_tmp.iter()) {
                        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        frame_out.fill(v);
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let mut mono_tmp = Vec::with_capacity(2048);
            device.build_output_stream(
                config,
                move |out: &mut [u16], _| {
                    let frames = out.len() / channels;
                    mono_tmp.resize(frames, 0.0);
                    let got = ring.pop_slice(&mut mono_tmp[..frames]);
                    mono_tmp[got..].fill(0.0);
                    for (frame_out, &s) in out.chunks_exact_mut(channels).zip(mono_tmp.iter()) {
                        let v = ((s.clamp(-1.0, 1.0) * 32767.0) + 32768.0).round() as u16;
                        frame_out.fill(v);
                    }
                },
                err_fn,
                None,
            )
        }
        other => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Unsupported output sample format: {other:?}"
            )));
            return None;
        }
    };

    match stream_res {
        Ok(stream) => {
            if let Err(err) = stream.play() {
                let _ = evt_tx.send(AudioEvent::Error(format!(
                    "Failed to start speaker stream: {err}"
                )));
                return None;
            }
            Some((stream, sample_rate, dev_name))
        }
        Err(err) => {
            let _ = evt_tx.send(AudioEvent::Error(format!(
                "Failed to open speaker '{dev_name}': {err}"
            )));
            None
        }
    }
}

fn setup_streams(
    host: &cpal::Host,
    in_pref: Option<&str>,
    out_pref: Option<&str>,
    evt_tx: &crossbeam_channel::Sender<AudioEvent>,
) -> ActiveStreams {
    let in_ring = Arc::new(SpscFloatRing::new(SAMPLE_RATE as usize)); // 1s buffer
    let out_ring = Arc::new(SpscFloatRing::new(SAMPLE_RATE as usize));

    let (in_stream, in_rate, in_name) =
        match open_input_stream(host, in_pref, Arc::clone(&in_ring), evt_tx) {
            Some((s, r, n)) => (Some(s), r, Some(n)),
            None => (None, SAMPLE_RATE, None),
        };
    let (out_stream, out_rate, out_name) =
        match open_output_stream(host, out_pref, Arc::clone(&out_ring), evt_tx) {
            Some((s, r, n)) => (Some(s), r, Some(n)),
            None => (None, SAMPLE_RATE, None),
        };

    let (inputs, outputs) = list_devices(host);
    let _ = evt_tx.send(AudioEvent::Devices {
        inputs,
        outputs,
        current_input: in_name.clone(),
        current_output: out_name.clone(),
    });

    ActiveStreams {
        _in_stream: in_stream,
        _out_stream: out_stream,
        in_ring,
        out_ring,
        in_sample_rate: in_rate,
        out_sample_rate: out_rate,
        current_input: in_name,
        current_output: out_name,
    }
}

fn run_audio_worker(
    shared: Arc<AudioSharedState>,
    cmd_rx: crossbeam_channel::Receiver<AudioCommand>,
    evt_tx: crossbeam_channel::Sender<AudioEvent>,
    voice_in_rx: crossbeam_channel::Receiver<IncomingVoicePacket>,
    voice_out_tx: mpsc::Sender<bytes::Bytes>,
) {
    let host = cpal::default_host();
    let mut selected_in: Option<String> = None;
    let mut selected_out: Option<String> = None;
    let mut streams = setup_streams(
        &host,
        selected_in.as_deref(),
        selected_out.as_deref(),
        &evt_tx,
    );

    let mut in_resampler = LinearResampler::new(streams.in_sample_rate, SAMPLE_RATE);
    let mut out_resampler = LinearResampler::new(SAMPLE_RATE, streams.out_sample_rate);
    let mut preprocessor = AudioPreprocessor::new();
    let mut encoder = VoiceEncoder::new();
    let mut mixer = AudioMixer::new();
    let mut mic_test_decoder = VoiceDecoder::new();
    let mut mic_test_queue: VecDeque<[f32; FRAME_SAMPLES]> = VecDeque::with_capacity(12);
    let mut mic_test_primed = false;

    let mut raw_in = vec![0.0_f32; 4096];
    let mut resampled_48k: Vec<f32> = Vec::with_capacity(4096);
    let mut out_resampled: Vec<f32> = Vec::with_capacity(4096);

    let mut seq: u16 = 0;
    let mut timestamp: u32 = 0;
    let frame_period = Duration::from_millis(20);
    let mut next_tick = Instant::now() + frame_period;

    loop {
        // 1. Drain control commands
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                AudioCommand::SelectInputDevice(name) => {
                    selected_in = name;
                    streams = setup_streams(
                        &host,
                        selected_in.as_deref(),
                        selected_out.as_deref(),
                        &evt_tx,
                    );
                    in_resampler.set_rates(streams.in_sample_rate, SAMPLE_RATE);
                    out_resampler.set_rates(SAMPLE_RATE, streams.out_sample_rate);
                    resampled_48k.clear();
                }
                AudioCommand::SelectOutputDevice(name) => {
                    selected_out = name;
                    streams = setup_streams(
                        &host,
                        selected_in.as_deref(),
                        selected_out.as_deref(),
                        &evt_tx,
                    );
                    in_resampler.set_rates(streams.in_sample_rate, SAMPLE_RATE);
                    out_resampler.set_rates(SAMPLE_RATE, streams.out_sample_rate);
                    resampled_48k.clear();
                }
                AudioCommand::RefreshDevices => {
                    let (inputs, outputs) = list_devices(&host);
                    let _ = evt_tx.send(AudioEvent::Devices {
                        inputs,
                        outputs,
                        current_input: streams.current_input.clone(),
                        current_output: streams.current_output.clone(),
                    });
                }
                AudioCommand::SetPeerVolume { peer_id, volume } => {
                    mixer.set_peer_volume(peer_id, volume);
                }
                AudioCommand::RemovePeer(peer_id) => {
                    mixer.remove_peer(&peer_id);
                }
                AudioCommand::Shutdown => return,
            }
        }

        // 2. Drain incoming QUIC voice datagrams into per-peer jitter buffers
        while let Ok(incoming) = voice_in_rx.try_recv() {
            mixer.push_packet(incoming.peer_id, incoming.packet);
        }

        // 3. Process captured mic samples -> resample -> RNNoise + VAD/PTT -> encode -> QUIC datagram
        let got_in = streams.in_ring.pop_slice(&mut raw_in);
        if got_in > 0 {
            in_resampler.process(&raw_in[..got_in], &mut resampled_48k);
        }

        let mic_muted = shared.mic_muted.load(Ordering::Relaxed);
        let deafened = shared.deafened.load(Ordering::Relaxed);
        let noise_suppression = shared.noise_suppression.load(Ordering::Relaxed);
        let agc_enabled = shared.agc_enabled.load(Ordering::Relaxed);
        let mic_test = shared.mic_test_enabled.load(Ordering::Relaxed);
        let mic_gain = shared.mic_gain();
        let master_volume = shared.master_volume();
        let vad_threshold = shared.vad_threshold();
        let ptt_active = if shared.ptt_enabled.load(Ordering::Relaxed) {
            let vkey = shared.ptt_vkey.load(Ordering::Relaxed);
            Some(shared.ptt_ui_held.load(Ordering::Relaxed) || is_vkey_pressed(vkey))
        } else {
            None
        };

        if !mic_test {
            mic_test_queue.clear();
            mic_test_primed = false;
        }

        while resampled_48k.len() >= FRAME_SAMPLES {
            let mut frame = [0.0_f32; FRAME_SAMPLES];
            frame.copy_from_slice(&resampled_48k[..FRAME_SAMPLES]);
            resampled_48k.drain(..FRAME_SAMPLES);

            let (transmit, level) = preprocessor.process_frame(
                &mut frame,
                mic_gain,
                agc_enabled,
                noise_suppression,
                vad_threshold,
                mic_muted || deafened,
                ptt_active,
            );
            shared
                .local_level_bits
                .store(level.to_bits(), Ordering::Relaxed);
            shared.local_speaking.store(transmit, Ordering::Relaxed);

            if transmit {
                let payload = encoder.encode(&frame);
                if !payload.is_empty() {
                    if mic_test {
                        let mut decoded = [0.0_f32; FRAME_SAMPLES];
                        mic_test_decoder.decode(encoder.codec_id(), &payload, &mut decoded);
                        if mic_test_queue.len() >= 12 {
                            mic_test_queue.pop_front();
                        }
                        mic_test_queue.push_back(decoded);
                    } else {
                        let pkt = VoicePacket {
                            codec: encoder.codec_id(),
                            seq,
                            timestamp,
                            payload,
                        };
                        let _ = voice_out_tx.try_send(pkt.encode());
                    }
                }
                seq = seq.wrapping_add(1);
                timestamp = timestamp.wrapping_add(FRAME_SAMPLES as u32);
            } else if mic_test {
                if mic_test_queue.len() >= 12 {
                    mic_test_queue.pop_front();
                }
                mic_test_queue.push_back([0.0_f32; FRAME_SAMPLES]);
            }
        }

        if mic_test && mic_test_queue.len() >= 6 {
            mic_test_primed = true;
        }

        if streams._in_stream.is_none() || mic_muted || deafened {
            shared
                .local_level_bits
                .store(0.0_f32.to_bits(), Ordering::Relaxed);
            shared.local_speaking.store(false, Ordering::Relaxed);
        }

        // 4. Mix peer jitter buffers (+ optional local Mic Test) into speaker output ring
        let target_out_samples = ((streams.out_sample_rate as usize * 40) / 1000).max(FRAME_SAMPLES * 2);
        if streams._out_stream.is_some() {
            for _ in 0..2 {
                if streams.out_ring.len() >= target_out_samples {
                    break;
                }
                let (mut mixed, speaking_changes) = mixer.mix_frame(deafened, master_volume);
                if !speaking_changes.is_empty() {
                    let _ = evt_tx.send(AudioEvent::PeerSpeaking(speaking_changes));
                }
                if mic_test && !deafened && mic_test_primed {
                    if let Some(test_frame) = mic_test_queue.pop_front() {
                        let gain = master_volume.clamp(0.0, 2.0);
                        for (dst, &src) in mixed.iter_mut().zip(test_frame.iter()) {
                            let s = *dst + src * gain;
                            let abs = s.abs();
                            *dst = if abs > 0.85 {
                                let sign = s.signum();
                                let excess = (abs - 0.85) / 0.15;
                                sign * (0.85 + 0.15 * excess.tanh())
                            } else {
                                s
                            };
                        }
                    } else {
                        mic_test_primed = false;
                    }
                }
                out_resampled.clear();
                out_resampler.process(&mixed, &mut out_resampled);
                streams.out_ring.push_slice(&out_resampled);
            }
        } else {
            // Still drain jitter buffers so speaking indicators stay accurate headless.
            let (_mixed, speaking_changes) = mixer.mix_frame(true, 0.0);
            if !speaking_changes.is_empty() {
                let _ = evt_tx.send(AudioEvent::PeerSpeaking(speaking_changes));
            }
        }

        // 5. Sleep cleanly until next 20 ms tick
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
            next_tick += frame_period;
        } else {
            next_tick = now + frame_period;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spsc_ring_preserves_order_and_wraparound() {
        let ring = SpscFloatRing::new(16);
        let a: Vec<f32> = (0..10).map(|i| i as f32).collect();
        assert_eq!(ring.push_slice(&a), 10);
        let mut out = vec![0.0_f32; 6];
        assert_eq!(ring.pop_slice(&mut out), 6);
        assert_eq!(out, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);

        let b: Vec<f32> = (10..19).map(|i| i as f32).collect();
        assert_eq!(ring.push_slice(&b), 9);
        let mut out2 = vec![0.0_f32; 13];
        assert_eq!(ring.pop_slice(&mut out2), 13);
        let expected: Vec<f32> = (6..19).map(|i| i as f32).collect();
        assert_eq!(out2, expected);
    }

    #[test]
    fn mic_test_encode_decode_loopback_preserves_audio() {
        let mut pre = AudioPreprocessor::new();
        let mut enc = VoiceEncoder::new();
        let mut dec = VoiceDecoder::new();

        let mut frame = [0.0_f32; FRAME_SAMPLES];
        for (i, s) in frame.iter_mut().enumerate() {
            *s = 0.08 * (2.0 * std::f32::consts::PI * 280.0 * i as f32 / 48_000.0).sin();
        }
        let (tx, _) = pre.process_frame(&mut frame, 1.5, true, false, 0.05, false, None);
        assert!(tx);

        let payload = enc.encode(&frame);
        let mut out = [0.0_f32; FRAME_SAMPLES];
        dec.decode(enc.codec_id(), &payload, &mut out);

        let rms = (out.iter().map(|&s| s * s).sum::<f32>() / FRAME_SAMPLES as f32).sqrt();
        assert!(rms > 0.05 && out.iter().all(|&s| s.is_finite() && s.abs() <= 1.0));
    }
}
