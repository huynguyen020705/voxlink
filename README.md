# VoxLink — Pure P2P Gaming Voice Chat

> [!IMPORTANT]
> **Đây là sản phẩm vibecode dùng để phục vụ nhu cầu cá nhân** (tạo phòng voice nhẹ, độ trễ thấp, không phụ thuộc server trung tâm để chơi game cùng bạn bè). Mã nguồn được xây dựng nhanh bằng Rust theo nhu cầu sử dụng thực tế cá nhân và chia sẻ lại công khai để tham khảo hoặc dùng thử.

---

## Tính năng chính

- **Pure P2P, không cần server 24/7 (`iroh` QUIC):**
  - **Voice plane:** Truyền gói âm thanh qua QUIC unreliable datagrams (`send_datagram` / `read_datagram`) với header nhị phân 8 byte để tối ưu độ trễ.
  - **Control plane:** Kênh stream hai chiều (`bincode` + `serde`) phục vụ xác thực phòng (`Hello`), tự động kết nối **Full Mesh** 2–6 người (`PeerList` / `PeerJoined`), đồng bộ nickname và đo ping RTT mỗi 2 giây.
  - **Tự xuyên NAT & Relay fallback:** Tự động đục lỗ UDP (`Direct`) hoặc chuyển qua relay (`Relay`) khi mạng chặn NAT; người tạo phòng rời đi thì những người còn lại vẫn giữ kết nối trực tiếp với nhau.
- **Xử lý âm thanh thời gian thực (`cpal` WASAPI):**
  - Luồng audio riêng biệt dùng ring buffer lock-free SPSC (`AtomicU32`), không khóa mutex và không cấp phát bộ nhớ trong callback WASAPI.
  - Tự động downmix stereo thông minh (giữ nguyên mức âm lượng khi mic mono chỉ xuất hiện trên 1 kênh) và resample về **48 kHz mono (frame 20 ms / 960 mẫu)**.
  - **Auto Gain Control (AGC)** tự khuếch đại mic thu nhỏ lên mức thoại chuẩn trước khi lọc nhiễu, kèm thanh chỉnh **Mic Input Gain (0%–400%)** và **Master Output (0%–200%)**.
  - Lọc ồn **RNNoise** thuần Rust (`nnnoiseless`) bật/tắt trực tiếp.
  - Hỗ trợ **VAD** (có hangover 240 ms tránh cụt đuôi chữ) và **Push-to-Talk toàn cục** trên Windows (`GetAsyncKeyState`, bấm giữ phím `V`, `Left Alt`, `Caps Lock`, `Mouse 4`, `Mouse 5` ngay cả khi đang chơi game fullscreen).
  - **Mic Test ("Let's Check"):** Nghe thử trực tiếp giọng của chính mình sau khi đi qua Gain + AGC + RNNoise + Codec ngay trong phần **Audio Settings** (chỉ phát nội bộ, bạn bè không nghe thấy).
  - Jitter buffer 40 ms + mixer hỗ trợ chỉnh âm lượng riêng từng người (**0%–300%**) và soft-clipping chống rè.
  - **Codec:** Thuần Rust 4:1 **IMA-ADPCM** mặc định (484 bytes/frame, không cần CMake/LLVM), có sẵn feature flag `--features opus` nếu muốn biên dịch kèm Opus VoIP 40 kbps.
- **Giao diện tối giản nhẹ máy (`eframe` / `egui`) & System Tray:**
  - Giao diện dark-mode tối giản, ít tốn RAM/CPU khi vừa mở vừa chơi game.
  - **Bấm `X` để ẩn xuống System Tray** tiếp tục chạy nền (chuột phải vào icon dưới khay hệ thống để **Show**, **Mute/Unmute**, **Deafen/Undeafen** hoặc **Quit VoxLink**).

---

## Tải về & Cài đặt (Windows)

Vào mục **[Releases](https://github.com/huynguyen020705/voxlink/releases/latest)** để tải một trong 2 bản build sẵn:

1. **`VoxLink-Setup-0.2.0.exe` (~7.7 MiB — Khuyên dùng):** Bộ cài đặt Windows tự giải nén có giao diện dark-mode, cài vào `%LOCALAPPDATA%\Programs\VoxLink` (không cần quyền Admin), tự tạo shortcut Desktop/Start Menu và có mục gỡ cài đặt trong Windows Settings.
2. **`voxlink.exe` (~16 MiB — Portable):** Chạy thẳng không cần cài đặt.

> **Lưu ý Windows SmartScreen:** Vì file phát hành cá nhân chưa ký chữ ký số (Code Signing), lần đầu mở Windows có thể hiện cảnh báo *Windows protected your PC* — bấm **More info → Run anyway** để chạy.

---

## Hướng dẫn sử dụng nhanh

1. Nhập **Nick** ở thanh trên cùng.
2. Bấm **Create Room**, sau đó bấm **Copy Room Ticket** (`vox1:...`) gửi cho bạn bè.
3. Bạn bè dán ticket vào ô **Paste Room Ticket** và bấm **Join Room**.
4. Mở **Audio Settings** ở góc dưới bên phải để chọn Mic/Loa, chỉnh **Mic Input Gain / Master Output**, bật tắt **AGC / RNNoise**, đổi phím **Push-to-Talk**, bật/tắt ẩn xuống **System Tray**, hoặc bấm **Let's Check (Mic Test)** để tự kiểm tra micro trước khi vào game.

---

## Tự build từ mã nguồn

Yêu cầu: **Rust toolchain** (khuyên dùng bản mới nhất; kiểm thử với `rustc 1.100.1` trên `x86_64-pc-windows-gnu`).

```powershell
# Chạy toàn bộ unit & loopback tests
cargo test

# Build file .exe tối ưu (LTO + strip, không hiện cửa sổ console)
cargo build --release

# Đóng gói bộ cài đặt Windows (output: installer\output\VoxLink-Setup-0.2.0.exe)
powershell -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
```

> **Ghi chú build trên `x86_64-pc-windows-gnu` (MinGW):** File `.cargo/config.toml` đã cấu hình sẵn `-C link-arg=-Wl,--exclude-all-symbols` để `iroh-relay` (`cdylib`) link sạch trên MinGW mà không vượt giới hạn 65.535 export ordinal của Windows PE.

### Build kèm Opus codec (`--features opus`, tùy chọn)

1. Cài đặt **CMake** (ví dụ `winget install Kitware.CMake`) và đảm bảo `cmake` nằm trong `PATH`.
2. Build với flag `opus`:
   ```powershell
   cargo build --release --features opus
   ```
