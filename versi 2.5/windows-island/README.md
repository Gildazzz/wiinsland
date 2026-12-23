# Windows Island

Aplikasi desktop Windows yang menampilkan jam, tanggal, status baterai, dan lagu yang sedang diputar dalam satu "pulau" kecil di bagian atas layar.

Dibangun dengan **Tauri 2**:

| Bagian | Teknologi |
| --- | --- |
| Backend | Rust (`src-tauri/`): jam, baterai, pembaca sesi media Windows, ukuran dan posisi jendela |
| Frontend | JavaScript, HTML, dan CSS murni (`src/`), tanpa bundler dan tanpa dependensi npm di sisi tampilan |
| Framework | Tauri 2 (WebView2 sebagai mesin tampilan) |

Versi sebelumnya adalah aplikasi Rust murni yang menggambar jendelanya sendiri dengan Win32/GDI. Tampilan, ukuran, warna, dan perilakunya dipertahankan; yang berubah hanya cara membangunnya.

## Menggunakan aplikasi

1. Bangun lalu jalankan aplikasinya (lihat bagian membangun di bawah).
2. Klik bagian jam untuk membuka atau menutup panel.
3. Panel menampilkan kartu **Aktivitas musik** berisi lagu yang sedang diputar.
4. Pilih **12 jam** atau **24 jam** untuk mengubah format waktu. Pilihan disimpan untuk penggunaan berikutnya.
5. Pilih **Keluar** untuk menutup aplikasi.

Tanggal menggunakan format `dd/mm/yyyy`. Jam mengikuti waktu lokal Windows. Jika komputer tidak memiliki baterai, tampil `N/A`. Jika status baterai tidak diketahui, tampil `--%`.

Aplikasi tampil di layar utama, tetap berada di atas jendela biasa, tidak muncul di taskbar, dan tidak merebut fokus dari aplikasi yang sedang kamu pakai. Aplikasi tidak ditambahkan ke daftar aplikasi yang berjalan otomatis saat Windows dinyalakan. Pilihan format disimpan di `%LOCALAPPDATA%\WindowsIsland\clock-mode.txt` (file yang sama dengan versi sebelumnya).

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

Yang dibutuhkan:

- Windows 10 atau 11.
- Rust stabil **1.92 atau lebih baru** (`rustup update`), dari [rustup.rs](https://rustup.rs/), dan Microsoft C++ Build Tools untuk target MSVC (pilih **Desktop development with C++** di Visual Studio Build Tools). [Panduan penyiapan Microsoft](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup)
- [Node.js](https://nodejs.org/) (hanya untuk menjalankan Tauri CLI; tampilannya sendiri tidak memakai paket npm).
- Microsoft Edge WebView2 Runtime. Sudah ada di Windows 11 dan sebagian besar Windows 10; jika belum, unduh dari [halaman WebView2](https://developer.microsoft.com/microsoft-edge/webview2/).

Dari folder yang berisi `package.json`, jalankan di PowerShell:

```powershell
npm install
npm run dev
```

`npm run dev` membuka aplikasi dengan muat-ulang otomatis saat file di `src/` diubah. Build pertama mengunduh dan mengompilasi banyak crate, jadi butuh internet dan beberapa menit.

Untuk membuat file `.exe`:

```powershell
npm run build
```

Hasilnya `src-tauri\target\release\windows-island.exe`. Berkas tunggal ini bisa dijalankan langsung (WebView2 tetap harus terpasang di komputer yang menjalankannya). Jika ingin installer, ubah `"bundle" > "active"` di `src-tauri/tauri.conf.json` menjadi `true` dan atur `targets`; lihat [dokumentasi Tauri](https://v2.tauri.app/distribute/).

## Pengujian

Dari folder `src-tauri`:

```powershell
cargo test --locked
cargo run --locked -- --smoke-test
```

`cargo test` menguji logika Rust: format jam, warna baterai, pemilihan sesi musik, hitungan posisi lagu, perhitungan ukuran dan posisi jendela di berbagai skala layar, dan bentuk data JSON yang dikirim ke tampilan.

`--smoke-test` tidak membuka jendela. Ia mencetak jam, tanggal, baterai, lalu satu baris informasi pembaca media, misalnya `Pembaca media OK (1 sesi media aktif)`. Baris ini hanya informasi dan tidak membuat pengujian gagal. Untuk mencobanya dengan lagu sungguhan, putar lagu di Spotify atau YouTube lalu jalankan perintah tersebut.

## Struktur

```
package.json            Tauri CLI dan skrip npm
src/                    Frontend (JavaScript)
  index.html            Kerangka tampilan
  style.css             Ukuran, warna, dan animasi
  main.js               Menerima data dari Rust dan mengirim perintah balik
src-tauri/              Backend (Rust)
  tauri.conf.json       Pengaturan jendela (tanpa bingkai, transparan, selalu di atas)
  capabilities/         Izin yang diberikan ke tampilan
  src/main.rs           Awal aplikasi, command, thread jam dan musik
  src/model.rs          Waktu, baterai, dan penyimpanan pilihan format
  src/music.rs          Data lagu, nama pemutar, pemilihan sesi, hitungan waktu (tanpa API Windows)
  src/media_session.rs  Pembaca sesi media Windows di thread terpisah
  src/view.rs           Bentuk data yang dikirim ke JavaScript
  src/window.rs         Ukuran dan posisi jendela
licenses/               Pemberitahuan lisensi untuk Rust dan crate windows
```

### Cara backend dan frontend berhubungan

Semua data berasal dari Rust. JavaScript hanya menggambar dan mengirim perintah.

| Arah | Nama | Fungsi |
| --- | --- | --- |
| Rust ke JS | event `clock-update` | Jam, tanggal, baterai berubah (dicek tiap detik) |
| Rust ke JS | event `music-update` | Lagu atau posisinya berubah, atau `null` jika tidak ada lagu |
| JS ke Rust | command `get_state` | Kondisi awal saat tampilan selesai dimuat |
| JS ke Rust | command `set_clock_mode` | Ganti 12/24 jam dan simpan |
| JS ke Rust | command `set_expanded` | Besarkan atau kecilkan jendela |
| JS ke Rust | command `ready` | Tampilan siap, jendela boleh dimunculkan |
| JS ke Rust | command `quit_app` | Keluar |

Bentuk data ada di `src-tauri/src/view.rs`; `src/main.js` memakai nama field yang sama. Judul lagu berasal dari aplikasi lain, jadi `main.js` hanya memakai `textContent` dan tidak pernah menyisipkannya sebagai HTML.

Saat panel dibuka, Rust membesarkan jendela lebih dulu, lalu CSS menganimasikan pulaunya melebar. Saat menutup, urutannya dibalik. Di Windows, ukuran dan posisi jendela diubah dengan satu panggilan `SetWindowPos` supaya pulau tidak melompat ke samping.

## Lisensi pihak ketiga

Folder `licenses` berasal dari versi Rust murni dan mencakup pustaka standar Rust serta crate `windows`. Versi Tauri memakai lebih banyak dependensi (Tauri, wry, tao, dan lain-lain, umumnya MIT atau Apache-2.0). Sebelum membagikan hasil build ke orang lain, buat daftar lisensi lengkap, misalnya dengan [`cargo about`](https://github.com/EmbarkStudios/cargo-about) dari folder `src-tauri`.
