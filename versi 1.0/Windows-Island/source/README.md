# Windows Island

Prototipe aplikasi desktop Windows berbasis Rust yang menampilkan jam, tanggal, dan status baterai dalam jendela kecil di bagian atas layar.

## Menggunakan aplikasi

1. Jalankan `windows-island.exe` dari paket rilis.
2. Klik bagian jam untuk membuka atau menutup panel.
3. Pilih **12 jam** atau **24 jam** untuk mengubah format waktu. Pilihan disimpan untuk penggunaan berikutnya.
4. Pilih **Keluar** untuk menutup aplikasi.

Tanggal menggunakan format `dd/mm/yyyy`. Jam mengikuti waktu lokal Windows. Jika komputer tidak memiliki baterai, tampil `N/A`. Jika status baterai tidak diketahui, tampil `--%`.

Versi ini tampil di layar utama dan tetap berada di atas jendela biasa. Aplikasi tidak ditambahkan ke daftar aplikasi yang berjalan otomatis saat Windows dinyalakan. Pilihan format disimpan di `%LOCALAPPDATA%\WindowsIsland\clock-mode.txt`.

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

File hasilnya berada di `target\release\windows-island.exe`. Build pertama membutuhkan internet untuk mengunduh dependensi.

## Pengujian

```powershell
cargo test --locked
cargo run --locked -- --smoke-test
```

Pengujian kedua membuat jendela tersembunyi dan memeriksa perubahan ukuran serta tombol format. Pengujian gambar opsional tersedia melalui `cargo test export_previews -- --ignored` setelah variabel lingkungan `ISLAND_PREVIEW_DIR` diarahkan ke folder tujuan.

## Struktur

- `src/main.rs` menangani jendela dan animasi.
- `src/model.rs` membaca waktu dan baterai serta menyimpan pilihan format.
- `src/ui.rs` menggambar tampilan dan menangani posisi tombol.
- `src/preview.rs` menyediakan pengujian gambar opsional.

Antarmuka menggunakan API Win32 melalui `windows-sys`. Paket rilis yang disertakan dikompilasi untuk Windows x64.
