# ASCII Aquarium Desktop Overlay (Rust + Native Win32)

Ứng dụng bể cá desktop siêu nhẹ viết hoàn toàn bằng **Rust + Win32 API thuần** (`windows` crate), **không WebView, không Electron, không phụ thuộc crate ngoài**, dung lượng file `.exe` chỉ **~450 KB**, chạy mượt ngay cả trên máy cấu hình thấp.

## Tính năng chính

1. **Cửa sổ Layered Win32 & Auto-Throttle Tiết Kiệm CPU/Pin (Smooth 60 FPS / Eco 30 FPS):**
   - **Hồ cá hợp nhất xuyên đa màn hình (Unified Multi-Monitor Tank):** mặc định gộp tất cả màn hình thành 1 đại dương dùng chung — cá, đàn cá, cá mập và cá voi banner bơi xuyên mượt từ màn hình này sang màn hình kia; hoặc chọn riêng từng màn hình trong `Display`.
   - **Auto-Throttle theo độ che khuất từng màn hình (Per-Monitor Occlusion & Lock/Fullscreen Detection):** tự phát hiện khi màn hình desktop bị cửa sổ phóng to/game fullscreen che kín hoặc máy đang khóa (`SHQueryUserNotificationState` + `EnumWindows` + `DWMWA_CLOAKED`), tự động ngưng render surface bị che và đưa vòng lặp vào nhịp ngủ `500ms` (vẫn giữ Pomodoro & IPC); khi lộ lại desktop lập tức bơi tiếp 60 FPS.
   - **Luôn ở tầng nền Desktop** (`Progman`-owned + `HWND_BOTTOM`, không dùng `WS_EX_TOPMOST`): bơi phía sau toàn bộ cửa sổ đang mở, click xuyên qua (`Ghost Mode`), chống mất cửa sổ khi Explorer.exe khởi động lại (`TaskbarCreated`), và có nút **Pause & Hide Overlay (`Ctrl + Alt + P`)** để ẩn sạch khi thuyết trình/share màn hình.
   - **Tùy chỉnh trực quan ngay từ System Tray:**
     - **Tank Style:** `Full Ecosystem` vs `Zen Minimal`.
     - **Fish Density:** `Calm (Low)` / `Normal (Balanced)` / `Lively (Dense)`.
     - **Opacity (0% CPU qua DWM Hardware Compositing):** `50%` / `75%` / `100%`.
     - **Daylight Water Caustics:** bật/tắt vệt tia nắng mặt nước dịu nhẹ vào ban ngày.
     - **Performance Mode:** `Smooth (60 FPS + Auto-Throttle)` vs `Eco (30 FPS)`.
     - **Thống kê trực tiếp trên menu:** số bữa cho ăn, số lần cá mập săn mồi và đếm ngược Pomodoro.
   - **Lưu cấu hình nguyên tử & Khởi động cùng Windows:** tự lưu an toàn (atomic tmp + rename) tại `%APPDATA%\AsciiAquarium\config.ini`, hỗ trợ lưu khi tắt máy (`WM_ENDSESSION`) và tùy chọn `Start with Windows` (Registry `HKCU\...\Run`).

2. **Hệ sinh thái 7 Loài Cá Đa Sắc + 5 Biến Thể Cá Mập + 4 Loài Sứa 3D:**
   - **Per-Character Multicolor Mask:** mỗi loài có màu riêng cho thân, vảy/mang, vây và mắt (Koi Kohaku trắng–đỏ cam, Blue Tang xanh dương–đuôi vàng, Betta xanh ngọc–đuôi voan tím hồng, Neon Tetra xanh–đỏ–vàng, cùng biến thể **Shiny** hiếm lấp lánh).
   - **Chiều sâu 3D thật (5 bậc phối cảnh + 3D Yaw, FABRIK Spine & 3D Boids):** cá và cá mập có góc phương vị 3D `yaw`, chuỗi đốt sống 3D (`spine_x/y/z`), tránh va chạm và phản xạ né cá mập theo khoảng cách 3D, thu nhỏ dần qua 5 bậc font (`10 / 13 / 16 / 19 / 23px`) kèm sương mù nước (`water_haze`) và sắp lớp Z từng ký tự.
   - **5 Biến thể Cá Mập săn mồi tự nhiên (`src/sharks.rs`):** `GreatWhite`, `Hammerhead`, `TigerShark`, `BlueMako`, `AbyssalNeon` với AI 4 pha (`Patrol` → `Stalk` rình rập → `Chase` há hàm đuổi cắt mặt → `Cooldown`), săn ăn cá thật kèm hiệu ứng tia nước, vảy cá, xương cá chìm (`>x<`) và tự hồi sinh hệ sinh thái (bảo vệ cá Shiny). Hỗ trợ chọn `Mixed` / từng loài / thêm tối đa 3 cá mập ngay trong Tray.
   - **4 Biến thể Sứa 3D phát quang (`src/jellyfish.rs`):** `MoonJelly`, `SeaNettle`, `CrystalJelly`, `AbyssalComb` với nhịp đẩy pulse-and-glide đa hướng, tua xúc tu 6 đốt vật lý 60 FPS và phản xạ né cá lớn/cá lao nhanh.
   - **Tương tác chuột & Cho ăn:**
     - Click trực tiếp lên nền Desktop trống (hook `WH_MOUSE_LL` bật/tắt động khi cần) hoặc nhấn `Ctrl + Alt + F` để thả thức ăn kèm **gợn sóng nước lan tỏa (`WaterRipple`)**; cá lao lên đớp mồi kèm chữ nổi `*chomp*`, `*crunch*`, `gulp`, `*snap*`, nuôi lớn (`*grown!*`) và thưởng cá `*shiny!*`.
     - Rê chuột qua nền Desktop trống: đàn `Minnow`/`StarTetra` rẽ đàn né nhẹ như gợn nước, còn `Classic`/`Koi`/`Betta` tò mò bơi lại gần.

3. **Chu kỳ Ngày / Đêm theo Giờ Thật (Real-Time Day/Night):**
   - Tự điều chỉnh ánh sáng, tia nắng caustics và nhịp bơi theo đồng hồ Windows (Sáng trong trẻo → Hoàng hôn ấm → Đêm xanh dịu kèm phát quang sinh học ở mắt/vây/sứa/phù du), hoặc khóa `Always Day` / `Always Night` trong Tray.

4. **Dev Companion — CLI / Local Webhook Alert, Remote Command & Pomodoro (`src/ipc.rs`):**
   - Lắng nghe đồng thời **Windows Named Pipe** (`\\.\pipe\ascii_aquarium`) và **Local UDP** (`127.0.0.1:47291`).
   - Hỗ trợ thông báo cá voi cảm xúc tự động:
     - `--send "ok: cargo build done"` → Cá voi xanh ngọc kéo banner `[ OK | ... ]` + mưa bong bóng ăn mừng.
     - `--send "err: tests failed"` → Cá voi đỏ san hô kéo banner `[ ERR | ... ]` + Cá Mập nổi giận tăng tốc.
     - `--send "break: nghỉ mắt uống nước"` → Cá voi kéo banner `[ BREAK | ... ]` nhắc nghỉ dịu nhẹ.
   - Hỗ trợ **điều khiển từ xa qua CLI (`--cmd`)**: `feed`, `pause`, `resume`, `toggle-pause`, `spawn`, `shiny`, `shark`, `theme:<ocean|matrix|amber>`, `style:<full|zen>`, `opacity:<50|75|100>`, `density:<low|medium|high>`, `pomodoro:<on|off|reset>`.
   - Tích hợp **Pomodoro Break Reminder tùy chỉnh (25m / 45m / 60m + Reset)** ngay trong menu Tray `Dev Companion`.

## Cấu trúc dự án

```text
fish-desktop-rust/
├── .github/workflows/ci.yml # CI Windows: rustfmt, clippy (-D warnings), test, release build & snapshot
├── Cargo.toml               # Tối ưu dung lượng (opt-level = "z", lto, strip)
├── src/
│   ├── main.rs              # Entrypoint GUI & CLI (--help/--version/--send/--cmd/--theme/--eco/--snapshot)
│   ├── config.rs            # Lưu/đọc config.ini nguyên tử không crate ngoài + Windows Auto-Start
│   ├── ipc.rs               # Listener & client Named Pipe / Local UDP (Alert + Remote Command)
│   ├── aquarium/            # Simulation engine thuần Rust (zero Win32 dependencies)
│   │   ├── mod.rs           # Aquarium lifecycle, viewports, Pomodoro, bubbles & ripples
│   │   ├── entities.rs      # Theme, DayLighting, DensityPreset, Fish, Predator, Jellyfish, AlertWhale
│   │   ├── spine.rs         # Chiếu độ sâu 5 bậc, water haze, 3D yaw U-turn & FABRIK spine solver
│   │   ├── fish_sim.rs      # 3D Boids schooling, né cá mập/sứa/chuột & săn thức ăn
│   │   ├── predator_sim.rs  # AI cá mập 4 pha, hiệu ứng cắn, xương cá & hồi sinh hệ sinh thái
│   │   ├── jellyfish_sim.rs # Vật lý sứa 3D pulse-and-glide, né cá lớn & tua xúc tu
│   │   ├── render.rs        # Renderer 1-pass plane bucketing, stack UTF-8 buffer, caustics & ripples
│   │   └── tests.rs         # 30+ unit tests kiểm chứng hành vi & chống hồi quy
│   ├── window/              # Lớp Win32 layered overlay & tối ưu hiệu năng
│   │   ├── mod.rs           # AppState, multi-monitor surfaces, hotkeys, WM_ENDSESSION & Explorer recovery
│   │   ├── atlas.rs         # 5-scale GDI GlyphAtlasSet với O(1) HashMap Unicode cache & DPI reload
│   │   ├── canvas.rs        # DIBSection 32-bit premultiplied, gộp DirtyRect & hardware opacity
│   │   ├── occlusion.rs     # Auto-Throttle phát hiện che màn hình từng monitor + lock/fullscreen
│   │   ├── hook.rs          # Hook chuột nền desktop WH_MOUSE_LL bật/tắt động
│   │   ├── tray.rs          # System Tray icon thủ công, tooltip động & menu cấu hình đầy đủ
│   │   └── snapshot.rs      # Render BMP 1280x720 offscreen kiểm chứng hình ảnh
│   ├── jellyfish.rs         # 4 biến thể Sứa 3D phát quang & hồ sơ di chuyển
│   ├── sharks.rs            # 5 biến thể Cá Mập 5 dòng & hồ sơ săn mồi
│   ├── wildlife.rs          # Bụi phù du trôi theo dòng nước
│   └── species/             # Kiến trúc module 1 file / loài (static enum dispatch)
│       ├── mod.rs           # SpeciesProfile, multicolor palettes & glyph color classifier
│       ├── classic.rs       # ><(((o> tinh ranh, háo ăn
│       ├── minnow.rs        # Cá lòng tong bơi đàn tầng mặt
│       ├── star_tetra.rs    # Cá Neon Tetra bơi đàn dải lụa tầng giữa
│       ├── angelfish.rs     # Cá Thần Tiên lơ lửng quan sát
│       ├── reef_tang.rs     # Cá Dĩa / Blue Tang rạn san hô tầng thấp
│       ├── fancy_koi.rs     # Cá Koi Kohaku đường cua rộng
│       └── betta.rs         # Cá Xiêm đuôi voan lụa tầng trên
└── README.md
```

## Build & Chạy

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
.\target\release\ascii-aquarium.exe
```

### Phím tắt toàn cục
- `Ctrl + Alt + F`: Thả thức ăn tại vị trí con trỏ chuột.
- `Ctrl + Alt + P`: Tạm dừng & ẩn/hiện nhanh lớp bể cá (khi thuyết trình / share màn hình).

### Tùy chọn dòng lệnh
```powershell
# Xem trợ giúp & phiên bản
.\target\release\ascii-aquarium.exe --help
.\target\release\ascii-aquarium.exe --version

# Chế độ tiết kiệm cho máy cấu hình thấp (30 FPS)
.\target\release\ascii-aquarium.exe --eco

# Chạy với theme chọn sẵn (ocean | matrix | amber)
.\target\release\ascii-aquarium.exe --theme matrix

# Gửi thông báo Dev Companion qua IPC
.\target\release\ascii-aquarium.exe --send "ok: cargo build done"
.\target\release\ascii-aquarium.exe --send "err: clippy failed"
.\target\release\ascii-aquarium.exe --send "break: rest your eyes"

# Gửi lệnh điều khiển từ xa tới bể cá đang chạy
.\target\release\ascii-aquarium.exe --cmd feed
.\target\release\ascii-aquarium.exe --cmd toggle-pause
.\target\release\ascii-aquarium.exe --cmd theme:matrix
.\target\release\ascii-aquarium.exe --cmd style:zen
.\target\release\ascii-aquarium.exe --cmd opacity:75
.\target\release\ascii-aquarium.exe --cmd density:low

# Xuất ảnh snapshot kiểm chứng hình ảnh (day | night | zen | celebrate | error)
.\target\release\ascii-aquarium.exe --snapshot preview.bmp --mode day --theme ocean
```
