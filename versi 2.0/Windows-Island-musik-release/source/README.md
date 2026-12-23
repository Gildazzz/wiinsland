# Windows Island

Prototipe aplikasi desktop Windows berbasis Rust yang menampilkan jam, tanggal, status baterai, dan lagu yang sedang diputar dalam jendela kecil di bagian atas layar.

## Menggunakan aplikasi

1. Bangun lalu jalankan `windows-island.exe` (lihat bagian membangun di bawah).
2. Klik bagian jam untuk membuka atau menutup panel.
3. Panel menampilkan kartu **Aktivitas musik** berisi lagu yang sedang diputar.
4. Pilih **12 jam** atau **24 jam** untuk mengubah format waktu. Pilihan disimpan untuk penggunaan berikutnya.
5. Pilih **Keluar** untuk menutup aplikasi.

Tanggal menggunakan format `dd/mm/yyyy`. Jam mengikuti waktu lokal Windows. Jika komputer tidak memiliki baterai, tampil `N/A`. Jika status baterai tidak diketahui, tampil `--%`.

Versi ini tampil di layar utama dan tetap berada di atas jendela biasa. Aplikasi tidak ditambahkan ke daftar aplikasi yang berjalan otomatis saat Windows dinyalakan. Pilihan format disimpan di `%LOCALAPPDATA%\WindowsIsland\clock-mode.txt`.

## Aktivitas musik

Windows Island menampilkan lagu yang sedang kamu putar, baik lagu offline maupun online. Informasinya dibaca dari kontrol media bawaan Windows (System Media Transport Controls), yaitu panel yang sama yang muncul saat kamu menekan tombol media di keyboard. Karena itu aplikasi tidak perlu login ke akun apa pun dan tidak memutar atau merekam audio.

Yang ditampilkan di kartu: nama pemutar dan statusnya (**Diputar** atau **Dijeda**), judul, artis, serta posisi lagu dengan bilah kemajuan jika pemutar melaporkan durasinya. Saat panel tertutup, titik biru di sebelah jam berubah menjadi ikon equalizer hijau ketika lagu diputar dan ikon jeda abu-abu ketika dijeda.

Sumber yang terbaca selama pemutarnya mendaftar ke kontrol media Windows:

- Aplikasi Spotify, Media Player (Groove Musik di Windows 10), dan pemutar offline lain yang lagunya muncul di panel kontrol media Windows. Cara cepat memeriksanya: jika lagu tampil di panel yang muncul saat menekan tombol volume atau media, Windows Island juga bisa membacanya.
- Browser (Chrome, Edge, Firefox, Brave, dan sejenisnya) yang memutar YouTube, YouTube Music, Spotify Web, dan situs lain. Sumber dari browser diberi tanda `(web)`, misalnya `Chrome (web)`.

Perilaku yang perlu diketahui:

- Jika beberapa sumber aktif bersamaan, lagu yang sedang diputar didahulukan. Jika tidak ada yang diputar, lagu yang dijeda terakhir ditampilkan. Jika tidak ada keduanya, kartu menampilkan **Tidak ada lagu diputar**.
- Windows tidak membedakan musik dari video. Video di browser yang terdaftar ke kontrol media ikut tampil, dengan judul videonya. Aplikasi juga tidak tahu situs mana yang dibuka di browser, sehingga hanya menulis `(web)`.
- Pemutar yang tidak mendaftar ke kontrol media Windows tidak akan terbaca.
- Tampilan diperbarui sekitar sekali per detik. Kartu bersifat hanya-lihat; tidak ada tombol putar, jeda, atau lagu berikutnya.
- Tidak ada riwayat yang disimpan dan tidak ada data yang dikirim ke mana pun.
- Membutuhkan Windows 10 versi 1809 atau yang lebih baru. Pada versi yang lebih lama kartu tetap menampilkan **Tidak ada lagu diputar**.

## Membangun dari kode sumber

Gunakan Windows 10 atau 11, Rust versi stabil yang mendukung edition 2024, dan Microsoft C++ Build Tools untuk target MSVC. Instal Rust melalui [rustup.rs](https://rustup.rs/) dan pilih **Desktop development with C++** di Visual Studio Build Tools. [Panduan penyiapan Microsoft](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup)

Dari folder yang berisi `Cargo.toml`, jalankan perintah berikut di PowerShell.

```powershell
cargo run --release --locked
```

Untuk membuat file executable tanpa menjalankannya.

```powershell
cargo build --release --locked
```

File hasilnya berada di `target\release\windows-island.exe`. Build pertama membutuhkan internet untuk mengunduh dependensi, termasuk crate `windows` yang dipakai untuk membaca sesi media.

## Pengujian

```powershell
cargo test --locked
cargo run --locked -- --smoke-test
```

Pengujian kedua membuat jendela tersembunyi dan memeriksa perubahan ukuran, tombol format, serta area kartu musik. Setelah itu ia mencetak satu baris informasi, misalnya `Pembaca media OK (1 sesi media aktif)`. Baris ini hanya informasi dan tidak membuat pengujian gagal. Untuk mencobanya dengan lagu sungguhan, putar lagu di Spotify atau YouTube lalu jalankan perintah tersebut.

Pengujian gambar opsional tersedia melalui `cargo test export_previews -- --ignored` setelah variabel lingkungan `ISLAND_PREVIEW_DIR` diarahkan ke folder tujuan. Hasilnya enam gambar: bar tertutup dan panel terbuka, masing-masing untuk lagu diputar, lagu dijeda, dan tanpa lagu.

## Struktur

- `src/main.rs` menangani jendela dan animasi.
- `src/model.rs` membaca waktu dan baterai serta menyimpan pilihan format.
- `src/music.rs` berisi data lagu, nama pemutar, pemilihan sesi, dan hitungan waktu. Tidak memakai API Windows sehingga mudah diuji.
- `src/media_session.rs` membaca sesi media Windows di thread terpisah dan memberi tahu jendela saat ada perubahan.
- `src/ui.rs` menggambar tampilan dan menangani posisi tombol.
- `src/preview.rs` menyediakan pengujian gambar opsional.

Antarmuka menggunakan API Win32 melalui `windows-sys`. Pembacaan sesi media memakai API WinRT melalui crate `windows` (hanya fitur `Media_Control`). Paket rilis yang disertakan sebelumnya dikompilasi untuk Windows x64.
