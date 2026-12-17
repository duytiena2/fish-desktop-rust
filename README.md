# ASCII Aquarium Desktop Overlay (Rust + Native Win32)

Ứng dụng bể cá desktop siêu nhẹ viết hoàn toàn bằng **Rust + Win32 API thuần** (`windows` crate), **không WebView, không Electron, không phụ thuộc crate ngoài**, dung lượng file `.exe` chỉ **~450 KB**, chạy mượt ngay cả trên máy cấu hình thấp.

## Tính năng chính

1. **Cửa sổ Layered Win32 & Tối ưu Máy Cấu Hình Thấp (Smooth 60 FPS / Eco 30 FPS):**
   - **Hồ cá hợp nhất xuyên đa màn hình (Unified Multi-Monitor Tank):** mặc định gộp tất cả màn hình thành 1 đại dương dùng chung — cá, đàn cá, cá mập và cá voi banner bơi xuyên mượt từ màn hình này sang màn hình kia; hoặc chọn riêng từng màn hình trong `Display`.
   - **Luôn ở tầng nền Desktop** (`Progman`-owned + `HWND_BOTTOM`, không dùng `WS_EX_TOPMOST`): bơi phía sau toàn bộ cửa sổ đang mở, click xuyên qua (`Ghost Mode`), không bị ẩn và không giật khi nhấn `Win + D` nhờ nhịp timer `15ms` ổn định + `smoothed_dt`.
   - **Tank Style (`Full Ecosystem` vs `Zen Minimal`):** chuyển nhanh từ System Tray giữa hệ sinh thái đầy đủ (bọt khí mỏng trong suốt, sứa, cá mập săn mồi, đàn cá đa loài) hoặc chế độ tối giản (`Zen Minimal`) giữ các đàn cá bơi lượn mềm mại thành dải lụa (`Minnow`, `StarTetra`) cùng `Betta` & `FancyKoi`, tắt cá mập/sứa để thật êm mắt.
   - **Eco Mode (30 FPS) vs Smooth Mode (60 FPS):** chuyển ngay từ System Tray hoặc cờ `--eco` / `--smooth`.
   - **Lưu cấu hình & Khởi động cùng Windows:** tự lưu thiết lập tại `%APPDATA%\AsciiAquarium\config.ini`, có tùy chọn `Start with Windows` (Registry `HKCU\...\Run`).

2. **Hệ sinh thái 7 Loài Cá Đa Sắc + Wildlife (`src/species/` + `src/wildlife.rs`):**
   - **Per-Character Multicolor Mask:** mỗi loài có màu riêng cho thân, vảy/mang, vây và mắt (Koi Kohaku trắng–đỏ cam, Blue Tang xanh dương–đuôi vàng, Betta xanh ngọc–đuôi voan tím hồng, Neon Tetra xanh–đỏ–vàng, Cá Mập xám thép chuyển mắt/thân đỏ khi săn mồi, cùng biến thể **Shiny** hiếm lấp lánh).
   - **Chiều sâu 3D thật (5 bậc phối cảnh + 3D Yaw & FABRIK Spine):** cá và cá mập có góc phương vị 3D `yaw` và chuỗi đốt sống 3D (`spine_x/y/z`) giúp thân cá cong vòng ra xa/lại gần đúng phối cảnh, thu nhỏ dần qua 5 bậc font (`10 / 13 / 16 / 19 / 23px`) kèm sương mù nước (`water_haze`) và sắp lớp Z từng ký tự.
   - **Tương tác chuột & Cho ăn:**
     - Click trực tiếp lên nền Desktop trống (hoặc `Ctrl + Alt + F`) để thả thức ăn; cá lao lên đớp mồi kèm chữ nổi `*chomp*`, `*crunch*`, `gulp`, `*snap*`, nuôi lớn (`*grown!*`) và thưởng cá `*shiny!*`.
     - Rê chuột qua nền Desktop trống: đàn `Minnow`/`StarTetra` rẽ đàn né nhẹ như gợn nước, còn `Classic`/`Koi`/`Betta` tò mò bơi lại gần.
   - **Sinh vật môi trường:** Bụi phù du trôi theo hải lưu và 4 biến thể Sứa 3D phát quang (`MoonJelly`, `SeaNettle`, `CrystalJelly`, `AbyssalComb`) với nhịp đẩy pulse-and-glide đa hướng & tua xúc tu uốn lượn 60 FPS.

3. **Chu kỳ Ngày / Đêm theo Giờ Thật (Real-Time Day/Night):**
   - Tự điều chỉnh ánh sáng và nhịp bơi theo đồng hồ Windows (Sáng trong trẻo → Hoàng hôn ấm → Đêm xanh dịu kèm phát quang sinh học ở mắt/vây/phù du), hoặc khóa `Always Day` / `Always Night` trong Tray.

4. **Dev Companion — CLI / Local Webhook Alert & Pomodoro (`src/ipc.rs`):**
   - Lắng nghe đồng thời **Windows Named Pipe** (`\\.\pipe\ascii_aquarium`) và **Local UDP** (`127.0.0.1:47291`).
   - Hỗ trợ cảm xúc tự động:
     - `--send "ok: cargo build done"` → Cá voi xanh ngọc kéo banner `[ OK | ... ]` + mưa bong bóng ăn mừng.
     - `--send "err: tests failed"` → Cá voi đỏ san hô kéo banner `[ ERR | ... ]` + Cá Mập nổi giận lao qua bể.
     - `--send "break: nghỉ mắt uống nước"` → Cá voi kéo banner `[ BREAK | ... ]` nhắc nghỉ dịu nhẹ.
   - Tích hợp **Pomodoro Break Reminder (45m)** ngay trong menu Tray `Dev Companion`.

## Cấu trúc dự án

```text
fish-desktop-rust/
├── Cargo.toml           # Tối ưu dung lượng (opt-level = "z", lto, strip)
├── src/
│   ├── main.rs          # Entrypoint GUI, CLI (--send / --theme / --eco / --snapshot)
│   ├── config.rs        # Lưu/đọc config.ini không cần crate ngoài + Windows Auto-Start
│   ├── window.rs        # Win32 layered overlay, GDI GlyphAtlas, dirty-rect renderer, auto-throttle, tray menu
│   ├── aquarium.rs      # Simulation engine thuần Rust, Z-depth, spine chain, Day/Night, Dev moods & unit tests
│   ├── jellyfish.rs     # 4 biến thể Sứa 3D phát quang & tua xúc tu vật lý 60 FPS
│   ├── sharks.rs        # 5 biến thể Cá Mập 5 dòng & hồ sơ săn mồi
│   ├── wildlife.rs      # Bụi phù du trôi theo dòng nước
│   ├── ipc.rs           # Listener Named Pipe & Local UDP
│   └── species/         # Kiến trúc module 1 file / loài (static enum dispatch)
│       ├── mod.rs       # SpeciesProfile, multicolor palettes & glyph color classifier
│       ├── classic.rs   # ><(((o> tinh ranh, háo ăn
│       ├── minnow.rs    # Cá lòng tong bơi đàn tầng mặt
│       ├── star_tetra.rs# Cá Neon Tetra bơi đàn dải lụa tầng giữa
│       ├── angelfish.rs # Cá Thần Tiên lơ lửng quan sát
│       ├── reef_tang.rs # Cá Dĩa / Blue Tang rạn san hô tầng thấp
│       ├── fancy_koi.rs # Cá Koi Kohaku đường cua rộng
│       └── betta.rs     # Cá Xiêm đuôi voan lụa tầng trên
└── README.md
```

## Build & Chạy

```powershell
cargo test
cargo build --release
.\target\release\ascii-aquarium.exe
```

### Tùy chọn dòng lệnh
```powershell
# Chế độ tiết kiệm cho máy cấu hình thấp (30 FPS)
.\target\release\ascii-aquarium.exe --eco

# Chạy với theme chọn sẵn (ocean | matrix | amber)
.\target\release\ascii-aquarium.exe --theme matrix

# Gửi thông báo Dev Companion qua IPC
.\target\release\ascii-aquarium.exe --send "ok: cargo build done"
.\target\release\ascii-aquarium.exe --send "err: clippy failed"
.\target\release\ascii-aquarium.exe --send "break: rest your eyes"

# Xuất ảnh snapshot kiểm chứng hình ảnh (day | night | zen | celebrate | error)
.\target\release\ascii-aquarium.exe --snapshot preview.bmp --mode zen --theme ocean
```
