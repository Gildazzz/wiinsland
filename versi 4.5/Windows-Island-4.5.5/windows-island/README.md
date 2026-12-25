# Windows Island (versi 4.5.5)

Dynamic Island untuk Windows yang dibangun dengan **Tauri 2**, backend **Rust**, dan frontend **JavaScript** murni tanpa bundler.

## Fitur Utama

### 1. Media Player & Audio
- Membaca metadata otomatis (judul, artis, sampul album/thumbnail lanskap `16:9` untuk video, durasi, posisi, status Play/Pause) dari Windows **SMTC** (Spotify, YouTube di browser, Media Player, VLC, dll.).
- Tombol **Previous, Play/Pause, dan Next** tepat di bawah progress bar.
- **Progress bar interaktif (*seek*)** langsung dari Dynamic Island (otomatis dinonaktifkan jika pemutar tidak mendukung seek/siaran langsung).
- **Volume cepat, tombol mute, dan indikator perangkat output audio aktif** (Speaker / Headphones / Bluetooth / HDMI / USB) via Windows Core Audio.
- **Lirik singkat 1 baris** tersinkronisasi (LRCLIB via WinHTTP) bergantian otomatis dengan judul lagu pada mode **Kecil** jika tersedia (bisa dimatikan di Settings).

### 2. System Monitor & Desktop Utilities
- Widget **CPU %, RAM (% & GB), suhu CPU, dan suhu GPU** real-time (NVML / `nvidia-smi` untuk NVIDIA GPU; PDH Thermal Zone untuk CPU jika diekspos perangkat/driver). Polling hanya berjalan saat kartu utama terbuka.
- **Pop-up animasi singkat** saat **Caps Lock, Num Lock, Wi-Fi, dan Bluetooth** berubah.
- **Clipboard History** (hingga 20 entri teks unik, pemantauan `GetClipboardSequenceNumber()` hemat CPU) dengan salin ulang, hapus item, hapus semua, dan toggle di Settings.
- **File Tray (Drop Zone)**: seret berkas/folder dari Explorer ke Dynamic Island untuk ditampung sementara, buka/tampilkan di Explorer, salin sebagai `CF_HDROP`, serta **seret keluar (drag-and-drop native Windows OLE)** ke folder atau aplikasi lain.

### 3. UI/UX & Animasi
- Tiga mode utama: **Idle** (`58 × 24` mepet kamera, atau `122 × 26` bila timer aktif), **Kecil** (`376 × 46`), dan **Sedang** (`456 × 352`).
- Interaksi otomatis: **hover** membuka mode Kecil, **klik kiri** membuka/menutup kartu utama Sedang, **Settings** berada di ikon gerigi kanan atas kartu (format `12/24 jam`, mode diam default, toggle fitur, **Start with Windows**, dan tombol **Keluar**).
- **Auto-hide fullscreen** saat aplikasi lain berjalan fullscreen.
- **Tema dinamis** berdasarkan warna dominan sampul album.
- **Dua mata ekspresif** pada mode Idle: berkedip alami, mengikuti arah kursor, tersenyum hijau saat mengisi daya, dan mengantuk/lemah merah saat baterai <= 15%. Saat lagu diputar berubah menjadi piringan hitam berputar.

### 4. Produktivitas
- **Pomodoro Timer** (Fokus / Istirahat / Panjang) akurat berbasis waktu nyata, dengan notifikasi pop-up, chime audio, dan Windows Toast.
- **Stopwatch** akurat dengan Mulai, Jeda, Lanjutkan, dan Reset.
- Sisa waktu Pomodoro / durasi Stopwatch tampil ringkas pada mode **Idle** maupun **Kecil**.
- **Kalender & Pengingat Jadwal** (`calendar.json`, tambah/hapus, impor `.ics`) dengan indikator jadwal terdekat dan pengingat singkat sebelum mulai.

### 5. Auto Start Windows & Single Instance
- Toggle **Start with Windows** di Settings (Registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` dengan flag `--autostart`).
- Saat dijalankan via autostart, selalu dimulai dalam mode **Idle** tanpa membuka kartu utama.
- Pencegahan instance ganda dengan named Win32 Mutex (`Local\WindowsIsland.SingleInstance.Mutex`).

## Penyimpanan Data
Semua data dan preferensi disimpan di `%LOCALAPPDATA%\WindowsIsland\`:
- `settings.json` (plus sinkronisasi `clock-mode.txt` & `idle-size.txt` untuk kompatibilitas lama)
- `clipboard.json`
- `file-tray.json`
- `calendar.json`

## Pengujian & Build

Dari `src-tauri`:
```powershell
cargo test --offline
cargo run --offline -- --smoke-test
cargo build --release --offline --features tauri/custom-protocol
```
Hasil build rilis berada di `src-tauri\target\release\windows-island.exe`.
