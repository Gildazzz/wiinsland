# Windows Island (versi 3.5.5)

Aplikasi desktop Windows bergaya Dynamic Island yang menempel tepat di area kamera laptop (tengah atas layar), menampilkan animasi mata saat idle, piringan hitam berputar saat lagu diputar, jam, tanggal, status baterai, serta aktivitas musik lengkap dengan gambar album / thumbnail video.

Dibangun dengan **Tauri 2**:

| Bagian | Teknologi |
| --- | --- |
| Backend | Rust (`src-tauri/`): jam, baterai, pembaca sesi media Windows + artwork/thumbnail, penyimpanan pengaturan, ukuran & posisi jendela |
| Frontend | JavaScript, HTML, dan CSS murni (`src/`), tanpa bundler dan tanpa dependensi npm di sisi tampilan |
| Framework | Tauri 2 (WebView2 sebagai mesin tampilan) |

## Mode tampilan & interaksi

1. **Mode kecil (idle default, `58 × 24` px)**:
   - Menempel rapat di tepi atas tengah layar (lokasi kamera laptop).
   - Saat tidak ada lagu: menampilkan **animasi mata** (berkedip dan melirik halus).
   - Saat lagu sedang diputar: berubah menjadi **piringan hitam (vinyl) yang berputar** (dengan sampul mini di tengah bila pemutar menyediakan gambar). Saat dijeda, piringan berhenti dan meredup.
2. **Mode sedang (saat mouse diarahkan, atau jika idle disetel ke *Sedang*, `338 × 44` px)**:
   - Membesar halus menampilkan penanda musik, **jam**, **tanggal** (`dd/mm/yyyy`), dan **ikon + persentase baterai**.
   - Jika idle disetel ke *Kecil*, pulau otomatis mengecil lagi saat mouse menjauh.
3. **Mode besar (saat diklik kiri, `420 × 232` px)**:
   - Menampilkan kartu **Aktivitas musik** lengkap dengan **gambar album** (rasio kotak `1:1`) atau **thumbnail video** (rasio lanskap `16:9`, misalnya YouTube), nama pemutar, status, judul, artis, posisi/durasi, bilah kemajuan, dan efek latar blur halus dari warna artwork.
   - Pilihan **Format waktu**: **12 jam** atau **24 jam**.
   - Pilihan **Ukuran saat idle**: **Kecil** atau **Sedang**.
   - Tombol **Keluar** untuk menutup aplikasi.
   - Tombol panah di kanan atas mengembalikan pulau langsung ke titik idle.
   - Klik kiri baris atas lagi untuk menutup mode besar.

Pengaturan disimpan di:
- `%LOCALAPPDATA%\WindowsIsland\clock-mode.txt` (`12` atau `24`)
- `%LOCALAPPDATA%\WindowsIsland\idle-size.txt` (`small` atau `medium`)

## Aktivitas musik & gambar album / thumbnail

Windows Island membaca kontrol media bawaan Windows (**System Media Transport Controls / SMTC**), sehingga bisa membaca pemutar offline maupun browser (Spotify, Media Player, VLC, Chrome, Edge, Firefox, Brave, dll.) tanpa login dan tanpa merekam audio.

Gambar album / thumbnail video diambil langsung dari properti `Thumbnail` SMTC di thread terpisah dengan:
- Validasi tipe gambar raster aman (`PNG`, `JPEG`, `WebP`, `GIF`, `BMP`) berdasarkan *magic bytes* (SVG/HTML ditolak).
- Batas ukuran 2 MB dan cache per lagu (`app_id`, `title`, `artist`) dengan maksimal 5 percobaan ulang jika browser baru selesai mengunduh thumbnail beberapa saat setelah judul berubah.
- Event terpisah (`thumbnail-update`) agar pembaruan detik lagu tetap ringan.

## Membangun dari kode sumber

Yang dibutuhkan:

- Windows 10 (1809+) atau Windows 11.
- Rust stabil **1.92 atau lebih baru** (`rustup update`), dari [rustup.rs](https://rustup.rs/), dan Microsoft C++ Build Tools (**Desktop development with C++**).
- [Node.js](https://nodejs.org/) (untuk menjalankan Tauri CLI).
- Microsoft Edge WebView2 Runtime.

Dari folder yang berisi `package.json`, jalankan di PowerShell:

```powershell
npm install
npm run dev
```

Untuk membuat file `.exe`:

```powershell
npm run build
```

Hasilnya berada di `src-tauri\target\release\windows-island.exe`.

## Pengujian

Dari folder `src-tauri`:

```powershell
cargo test --locked
cargo run --locked -- --smoke-test
```

## Struktur komunikasi Rust ↔ JavaScript

| Arah | Nama | Fungsi |
| --- | --- | --- |
| Rust → JS | event `clock-update` | Jam, tanggal, baterai berubah |
| Rust → JS | event `music-update` | Lagu atau posisinya berubah, atau `null` |
| Rust → JS | event `thumbnail-update` | Data URL gambar album/thumbnail berubah, atau `null` |
| Rust → JS | event `force-leave-hover` | Cadangan jika WebView2 melewatkan `pointerleave` saat hover |
| JS → Rust | command `get_state` | Kondisi awal (jam, musik, thumbnail, ukuran idle) |
| JS → Rust | command `set_clock_mode` | Ganti format `12`/`24` jam dan simpan |
| JS → Rust | command `set_idle_size` | Ganti ukuran idle `small`/`medium` dan simpan |
| JS → Rust | command `set_mode` | Ubah ukuran jendela (`small`/`medium`/`large`) |
| JS → Rust | command `ready` | Tampilkan jendela setelah render pertama selesai |
| JS → Rust | command `quit_app` | Keluar dari aplikasi |
