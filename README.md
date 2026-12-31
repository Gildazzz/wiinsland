# Wiinsland v5.0 — Native Windows

Dynamic Island native untuk Windows 10/11 yang dibangun **100% dengan Rust** (`windows` crate v0.59), **Win32**, **Direct2D**, **DirectWrite**, **WIC**, dan sistem animasi **spring physics** — **tanpa Tauri, JavaScript, maupun WebView2**.

## Arsitektur & Struktur Proyek

- `src/main.rs` — Event loop Win32, sinkronisasi visibilitas fullscreen, timer berbasis kebutuhan, input mouse/keyboard/drop files, `--autostart`, dan `--smoke-test`.
- `src/window.rs` — DPI awareness (`Per-Monitor v2`), named mutex single-instance (`Local\Wiinsland.SingleInstance.Mutex`), pemeriksaan DWM composition, fokus keyboard *on-demand* (`WS_EX_NOACTIVATE`), serta buffer 32-bit premultiplied ARGB DIB + `UpdateLayeredWindow`.
- `src/renderer.rs` — Rendering Direct2D/DirectWrite, ikon vektor Direct2D, bayangan bertingkat, decode thumbnail WIC, pencatatan `HitRegion` langsung saat menggambar agar tampilan dan area klik selalu sinkron.
- `src/animation.rs` — Spring physics (stiffness, damping, velocity, pembalikan arah mulus di tengah animasi) dengan penghormatan preferensi Windows *reduced motion* (`SPI_GETCLIENTAREAANIMATION`).
- `src/state.rs` — State machine mode (`Idle`, `Medium`, `Large`), tab, hit-testing, serta penentuan transisi tutup mode Besar (`Sedang` vs `Idle`).
- `src/settings.rs` — Penyimpanan atomik (`settings.json.tmp` + `.bak` recovery) dan kompatibilitas migrasi dari `%LOCALAPPDATA%\WindowsIsland\`. Default `auto_hide_fullscreen` adalah `false`.
- `src/fullscreen.rs` — Deteksi fullscreen aman saat startup (`GetShellWindow()` readiness, mengabaikan kelas shell/Wiinsland sendiri, `SHQueryUserNotificationState`, dan rect monitor).
- `src/autostart.rs` — Registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`Wiinsland` dengan `--autostart`), migrasi entri lama `WindowsIsland`.
- `src/media_session.rs` & `src/music.rs` & `src/lyrics.rs` — Integrasi SMTC, kontrol Previous/Play-Pause/Next/Seek, thumbnail 1:1 & 16:9, aksen warna dominan, serta lirik 1 baris tersinkronisasi (LRCLIB via WinHTTP).
- `src/audio.rs` — Kontrol volume/mute output, nama perangkat aktif, dan **Global Microphone Mute** via Core Audio (`eCapture`).
- `src/privacy.rs` — Indikator kamera aktif (titik hijau) dan mikrofon aktif (titik oranye) melalui Windows `CapabilityAccessManager\ConsentStore`.
- `src/display.rs` — Kecerahan layar real-time (`\\.\LCD` IOCTL panel internal + fallback DDC/CI monitor eksternal) dan kontrol Night Light (fallback `ms-settings:nightlight`).
- `src/bluetooth.rs` — Pemantauan status koneksi dan baterai perangkat Bluetooth (PnP battery property, deduplikasi notifikasi, peringatan baterai rendah).
- `src/transfers.rs` — Pemantau unduhan aktif di `%USERPROFILE%\Downloads` (`.crdownload`, `.part`, `.opdownload`) secara jujur tanpa persentase palsu.
- `src/extras.rs` — **Quick Notes** lokal (`notes.json`, tambah/edit/hapus) dan **Local Weather** (Open-Meteo WinHTTP + cache offline `weather.json`).
- `src/sysmon.rs` — CPU %, RAM %/GB, suhu CPU (PDH Thermal Zone), suhu GPU (NVML / `nvidia-smi`). Dimuat *lazy* hanya saat tab **Sistem** dibuka untuk menjaga RAM idle tetap rendah.
- `src/status_watch.rs` — Pop-up animasi Caps Lock, Num Lock, Wi-Fi, dan Bluetooth.
- `src/clipboard.rs` — Riwayat salinan teks (maks. 20, `GetClipboardSequenceNumber()`).
- `src/file_tray.rs` — Drop zone berkas (`WM_DROPFILES`), Buka, Salin (`CF_HDROP`), tampilkan di Explorer, dan drag-out native OLE (`IDataObject` + `IDropSource` `DoDragDrop`).
- `src/productivity.rs` — Pomodoro Timer, Stopwatch, Kalender/Quick Schedule (`calendar.json`), dan notifikasi Windows Toast asli.
- `src/power.rs` — Waktu lokal dan status baterai/pengisian daya.

## Alur Mode Dynamic Island

```text
Idle   → Hover               → Sedang
Sedang → Kursor keluar       → Idle (bila mode diam = Idle)
Sedang → Klik kiri           → Besar
Besar  → Tetap terbuka saat kursor keluar
Besar  → Klik kiri header / area kosong kapsul → Sedang (bila kursor di atas area Sedang) / Idle (bila di luar)
```

Klik pada tombol, slider (`SetCapture`), tab, dan kotak teks di dalam kartu **tidak** menutup mode Besar.

## Perbaikan Bug Penting v5.0

1. **Bug Mode Besar tidak bisa ditutup klik kiri kedua**: Di v4.5, panel `.panel` menumpuk di atas `#bar` dan menelan klik. Di v5.5 native, `HitRegion` dicatat langsung selama render dengan prioritas `SettingsGear` dan `HeaderBar` terpisah dari kontrol, `CapsuleBackground` berada pada prioritas paling rendah, dan penutupan memeriksa posisi kursor fisik Win32 (`GetCursorPos`) terhadap `medium_screen_rect()`.
2. **Bug Auto-hide Fullscreen saat Startup**: Pengaturan dimuat secara **sinkron** sebelum jendela dan layanan latar dibuat, default `auto_hide_fullscreen` adalah `false`, file rusak dipulihkan dari `.bak`, `fullscreen.rs` menunggu `GetShellWindow()` siap, serta satu fungsi `sync_visibility()` menjamin `fullscreen_active` tidak pernah menyembunyikan Island saat Auto-hide OFF (dan langsung menampilkannya kembali saat toggle dimatikan).

## Penyimpanan Data (Kompatibel dengan v4.5)

Seluruh preferensi dan data tetap berada di `%LOCALAPPDATA%\WindowsIsland\`:
`settings.json`, `settings.json.bak`, `clock-mode.txt`, `idle-size.txt`, `clipboard.json`, `file-tray.json`, `calendar.json`, `notes.json`, dan `weather.json`.

## Build & Pengujian

```powershell
cargo test --offline
cargo run --offline -- --smoke-test
cargo build --release --offline
```

Output rilis: `Wiinsland.exe` (`~0.60 MB`, tanpa runtime WebView2).

## Keterbatasan API Windows yang Diketahui

- **Acrylic / Mica blur di belakang kapsul**: Win32 tidak mendukung penggabungan `DWMWA_SYSTEMBACKDROP_TYPE` blur real-time pada HWND yang menggunakan `UpdateLayeredWindow` (`ULW_ALPHA`). Wiinsland memeriksa `DwmIsCompositionEnabled()` dan merender kapsul kaca semi-transparan dengan bayangan bertingkat serta fallback solid semi-transparan saat komposisi DWM mati.
- **Progres transfer Windows Explorer & persentase unduhan browser**: Windows tidak menyediakan API publik untuk membaca progres jendela salin Explorer, dan file sementara peramban (`.crdownload`/`.part`) tidak selalu menyertakan ukuran total. Wiinsland menampilkan byte terunduh, kecepatan, dan animasi selesai secara jujur tanpa persentase palsu.
- **Night Light CloudStore**: Pada instalasi Windows yang belum pernah mengaktifkan Night Light sama sekali, blob CloudStore hanya berukuran 13 byte (belum diinisialisasi). Wiinsland mendeteksi kondisi ini dengan aman (`Night Set`) dan membuka `ms-settings:nightlight` tanpa memodifikasi biner Registry yang tidak dikenal.
- **Baterai perangkat Bluetooth**: Bergantung pada dukungan driver/perangkat mengekspos properti PnP `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`. Jika tidak tersedia, hanya status koneksi yang ditampilkan.
