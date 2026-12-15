# ASCII Aquarium Desktop Overlay (Rust + Native Win32)

Ứng dụng desktop overlay siêu nhẹ viết hoàn toàn bằng **Rust + Win32 API thuần** (`windows` crate), **không WebView, không Electron**, tiêu thụ **<12 MB RAM** và **<1% CPU**, hiển thị bể cá ASCII tương tác trực tiếp trên màn hình Windows.

## Tính năng chính

1. **Cửa sổ Layered Win32 & Rendering mượt mà (30–60 FPS):**
   - **Hồ cá hợp nhất xuyên đa màn hình (Unified Multi-Monitor Tank):** mặc định gộp **tất cả màn hình** thành 1 đại dương rộng dùng chung — càng nhiều màn hình hồ càng lớn (cá, đàn cá, cá mập săn mồi và cá voi banner bơi xuyên mượt từ màn hình này sang màn hình kia, rong biển bám sát taskbar từng màn hình), hoặc chọn riêng từng màn hình trong menu `Display`.
   - Cửa sổ không viền, trong suốt per-pixel alpha (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), Per-Monitor DPI-Aware V2.
   - **Luôn nằm ở tầng nền Desktop** (`Progman`-owned + `HWND_BOTTOM`, không bao giờ dùng `WS_EX_TOPMOST`): bơi phía sau toàn bộ cửa sổ đang mở, không bao giờ đè lên ứng dụng khác và không bị ẩn khi bấm `Win + D`.
   - Sử dụng **GDI Monospace Glyph Atlas** dùng chung (`Cascadia Mono` / `Consolas`, `ANTIALIASED_QUALITY`) kết hợp **32-bit premultiplied DIBSection** và **dirty-rect `UpdateLayeredWindowIndirect`** (chỉ cập nhật vùng thay đổi, giảm tối đa CPU & RAM, có bóng đổ nhẹ giúp chữ ASCII sắc nét trên cả nền sáng lẫn nền tối).
   - **System Tray Icon (`Shell_NotifyIconW`)** với biểu tượng cá vẽ trực tiếp trong bộ nhớ (không cần file `.ico` ngoài) và menu chuột phải:
     - `Toggle Click-Through (Ghost Mode)` *(hoặc double-click icon tray)*
     - `Click Desktop to Feed` *(mặc định bật — click thẳng lên nền Desktop trống để thả thức ăn)*
     - `Predator Shark` *(mặc định bật — bật/tắt cá mập ASCII săn mồi)*
     - `Feed Fish (Ctrl+Alt+F)`
     - `Spawn Fish`
     - `Switch Theme`: **Matrix Green**, **Amber Terminal**, **Ocean Cyan**
     - `Display`: **All Monitors** hoặc chọn riêng từng màn hình
     - `Test Whale Banner Alert`
     - `Exit`

2. **ASCII Aquarium Engine (`src/aquarium.rs`):**
   - 6 loài cá ASCII đơn dòng và đa dòng có khung chuyển động đuôi/vây/miệng trái-phải (`><(((º>`, `><(((*>`, `<°)))><`, Angelfish, Reef Tang, Fancy Koi), cùng **2 đàn cá bơi đồng bộ** (8 Minnow + 6 Star Tetra), **Cá Mập ASCII săn mồi**, **sứa bơi nhịp xung**, **rong biển đung đưa dưới đáy**, và **bong bóng nổi `· ° o O`**.
   - Vật lý lái mượt: vận tốc lang thang tự nhiên, quay đầu mềm ở biên màn hình, nhấp nhô hình sin theo trục dọc, hành vi bầy đàn mạnh (separation / alignment / cohesion), và **săn mồi – tản đàn (predator chase & scatter/flee)** khi cá mập lao qua đàn cá nhỏ.
   - **Cho cá ăn tương tác:**
     - **Click trực tiếp lên nền Desktop trống** (kể cả khi đang bật Ghost Mode — không làm ảnh hưởng click trong các ứng dụng khác) để thả ngay 3 hạt thức ăn chìm (`*`, `.`).
     - Hoặc nhấn phím tắt toàn cục **`Ctrl + Alt + F`** để thả thức ăn ngay tại vị trí con trỏ chuột, hoặc tắt Ghost Mode để vào Feeding Mode.

3. **Tích hợp CLI / Local Webhook Alert (`src/ipc.rs`):**
   - Lắng nghe đồng thời trên **Windows Named Pipe** (`\\.\pipe\ascii_aquarium`) và **Local UDP Socket** (`127.0.0.1:47291`, tùy chỉnh qua biến môi trường `ASCII_AQUARIUM_UDP_PORT`).
   - Khi có tin nhắn gửi đến, một chú **cá voi ASCII lớn** sẽ bơi ngang màn hình kéo theo banner:
     `[ ><====> | cargo build done ]`

## Cấu trúc dự án

```text
fish-desktop-rust/
├── Cargo.toml       # Cấu hình build tối ưu dung lượng (lto, strip, opt-level = "z")
├── src/
│   ├── main.rs      # Entrypoint GUI & CLI gửi cảnh báo (--send / --theme)
│   ├── window.rs    # Win32 layered window, GDI GlyphAtlas, dirty-rect renderer, tray menu
│   ├── aquarium.rs  # Simulation engine thuần Rust (không phụ thuộc Win32, có unit tests)
│   └── ipc.rs       # Listener Named Pipe (\\.\pipe\ascii_aquarium) & UDP (127.0.0.1:47291)
└── README.md
```

## Build & Chạy

### Build trực tiếp trên Windows (MSVC hoặc GNU toolchain)
```powershell
cargo build --release
.\target\release\ascii-aquarium.exe
```

### Tùy chọn dòng lệnh & Biến môi trường
```powershell
# Khởi chạy với theme chọn sẵn (matrix | amber | ocean)
.\ascii-aquarium.exe --theme matrix

# Chỉnh FPS (mặc định 30, hỗ trợ 24..60)
$env:ASCII_AQUARIUM_FPS = "60"
.\ascii-aquarium.exe
```

## Gửi thông báo cá voi (CLI / Webhook Alert)

```powershell
# Cách 1: Dùng chính binary với cờ --send (ưu tiên Named Pipe, tự fallback UDP)
.\ascii-aquarium.exe --send "cargo build done"

# Cách 2: Ghi trực tiếp vào Windows Named Pipe bằng PowerShell (.NET NamedPipeClientStream)
$pipe = New-Object System.IO.Pipes.NamedPipeClientStream(".", "ascii_aquarium", [System.IO.Pipes.PipeDirection]::Out)
$pipe.Connect(1000)
$writer = New-Object System.IO.StreamWriter($pipe); $writer.WriteLine("cargo build done"); $writer.Flush(); $pipe.Dispose()

# Cách 3: Ghi bằng CMD
cmd /c "echo cargo build done > \\.\pipe\ascii_aquarium"

# Cách 4: Gửi qua Local UDP (PowerShell)
$udp = New-Object System.Net.Sockets.UdpClient
$bytes = [Text.Encoding]::UTF8.GetBytes("deploy succeeded!")
[void]$udp.Send($bytes, $bytes.Length, "127.0.0.1", 47291)
$udp.Close()
```

### Ví dụ tích hợp sau lệnh `cargo build`
```powershell
cargo build --release; if ($LASTEXITCODE -eq 0) { .\ascii-aquarium.exe --send "cargo build done" }
```
