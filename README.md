# VoxLink — Pure P2P Gaming Voice Chat

Lightweight, low-latency, serverless voice chat desktop app for Windows written in Rust (`iroh` + `cpal` WASAPI + `nnnoiseless` + `egui`), compiling into a single standalone `.exe`.

## Architecture

- **Zero Central Server (`iroh` QUIC Mesh):**
  - **Voice plane:** Unreliable QUIC datagrams (`send_datagram` / `read_datagram`) with an 8-byte binary header for minimal latency.
  - **Control plane:** Reliable bidirectional QUIC streams (`bincode` + `serde`) for authenticated room `Hello`, full-mesh peer discovery (`PeerList` / `PeerJoined`), nickname updates, and 2-second RTT `Ping`/`Pong`.
  - **Hostless Resilience:** Even if the original room creator leaves, existing peers stay directly connected and can still copy a valid ticket to invite additional players (2–6 player full mesh).
- **Real-Time Audio Engine (`cpal` WASAPI):**
  - Dedicated audio thread (`voxlink-audio`) communicating with WASAPI callbacks over lock-free SPSC `AtomicU32` ring buffers (zero mutexes, zero heap allocations inside audio callbacks).
  - Stateful resampling to/from **48 kHz mono (20 ms / 960-sample frames)**.
  - Optional **RNNoise** (`nnnoiseless`) noise suppression, **VAD** with 240 ms hangover, and global Windows **Push-to-Talk** (`GetAsyncKeyState`, works even while in fullscreen games).
  - Per-peer 40 ms jitter buffer + multi-peer mixer with 0%–200% per-friend volume sliders and soft clipping.
  - **Codec:** Pure-Rust 4:1 **IMA-ADPCM** by default (484 bytes/frame, zero external CMake/LLVM needed), with an optional `opus` Cargo feature (`audiopus` 48 kHz VoIP mode @ 40 kbps with inband FEC & PLC).

## Building & Running

### Default Standalone `.exe` (Zero C/CMake Dependencies)

```powershell
cargo test
cargo build --release
```

The standalone executable is output at `target\release\voxlink.exe` (`lto = true`, `codegen-units = 1`, `strip = true`, `windows_subsystem = "windows"`).

> Note for `x86_64-pc-windows-gnu` (MinGW): `.cargo/config.toml` configures `-C link-arg=-Wl,--exclude-all-symbols` so `iroh-relay`'s `cdylib` target links cleanly without hitting the Windows PE 65,535 export ordinal limit.

### Windows Installer (`VoxLink-Setup-0.1.0.exe`)

To package the standalone compressed GUI installer (with Desktop & Start Menu shortcuts and Windows Apps & Features uninstaller):

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
```

This outputs `installer\output\VoxLink-Setup-0.1.0.exe` (supporting both the interactive dark-mode GUI wizard and silent mode via `-Silent`). An optional Inno Setup 6 script is also provided at `installer\voxlink.iss`.

### Optional Opus Codec Build (`--features opus`)

If you want Opus VoIP encoding instead of IMA-ADPCM:
1. Install **CMake** (e.g., `winget install Kitware.CMake`) and ensure `cmake` is on `PATH`.
2. Build with:
   ```powershell
   cargo build --release --features opus
   ```

## Usage

1. Enter your **Nickname** at the top.
2. Click **Create Room**, then click **Copy Room Ticket** and send the `vox1:...` ticket to your friends.
3. Friends paste the ticket into **Paste Room Ticket** and click **Join Room**.
4. Use the bottom bar to toggle **Mic Live / Muted**, **Audio On / Deafened**, **RNNoise**, **VAD / PTT**, or open **Audio Settings** to choose input/output devices, tune your VAD threshold, or bind a global Push-to-Talk key (`V`, `Left Alt`, `Caps Lock`, `Mouse 4`, `Mouse 5`).
