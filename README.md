# SO-Tools

SO-Tools memantau file TSV, menyimpan pembacaan waktu dalam antrean SQLite, dan mengirim setiap pembacaan sebagai JSON ke endpoint HTTPS pilihan Anda.

## Instalasi

Installer PowerShell memilih binary sesuai arsitektur Windows. Paket npm memilih binary sesuai arsitektur Node.js.
Cargo membangun aplikasi dari kode sumber.

| Arsitektur Windows | Binary pada GitHub Releases |
| --- | --- |
| x86 (32-bit) | `so-tools-x86.exe` |
| x64 (Intel atau AMD 64-bit) | `so-tools.exe` |
| ARM64 | `so-tools-arm64.exe` |

PowerShell dapat memasang SO-Tools untuk akun Anda tanpa npm, Cargo, atau akses administrator.
Setelah rilis pertama, jalankan perintah berikut pada PowerShell.

```powershell
$installer = Join-Path $env:TEMP 'so-tools-install.ps1'
Invoke-WebRequest -UseBasicParsing 'https://github.com/mulhamna/SO-Tools/releases/latest/download/install.ps1' -OutFile $installer
Unblock-File -LiteralPath $installer
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $installer
```

Buka **SO-Tools** melalui menu Start. Installer memeriksa SHA-256 binary sebelum memasangnya.

Anda juga dapat menggunakan pengelola paket.

| Distribusi | Perintah instalasi | Perintah aplikasi |
| --- | --- | --- |
| npm, Windows x86/x64/ARM64 | `npm install -g @mulham28/so-tools` | `so-tools` |
| crates.io, dengan toolchain Rust dan compiler C | `cargo install so-tools --locked` | `so-tools` |

Pada Windows, perintah aplikasi tanpa argumen membuka TUI. Untuk mencoba TUI dari repositori, jalankan `make tui`.
Demo membuat file TSV sementara, menghasilkan pembacaan, dan menyediakan endpoint lokal untuk pengiriman serta pemeriksaan kesehatan.

## Pembaruan

Pada Windows, hentikan pengirim melalui TUI sebelum memperbarui aplikasi. Tunggu hingga status menunjukkan **OFF**, lalu tutup TUI.
Jalankan `so-tools update` dari terminal instalasi Anda.
Perintah ini memakai npm untuk paket global, Cargo untuk instalasi Cargo, atau GitHub Releases untuk installer Windows.
Untuk Cargo dan installer pada Windows, jendela PowerShell menampilkan hasil pembaruan.
Setelah menggunakan installer, buka terminal baru agar Windows mengenali perintah `so-tools`.

Untuk versi lama yang belum mengenali `update`, gunakan cara manual berikut.

| Instalasi awal | Cara memperbarui | Cara membuka versi baru pada Windows |
| --- | --- | --- |
| npm | Jalankan `npm install -g @mulham28/so-tools@latest`. | Jalankan `so-tools` dari terminal, lalu pilih **Pasang**. |
| crates.io | Jalankan `cargo install so-tools --locked`. Cargo memeriksa versi terbaru. | Jalankan `so-tools` dari terminal, lalu pilih **Pasang**. |
| Skrip PowerShell | Ulangi perintah PowerShell pada bagian [Instalasi](#instalasi) untuk mengambil rilis GitHub terbaru. | Buka **SO-Tools** melalui menu Start. |

Untuk npm dan Cargo, menu **Pasang** menyalin binary terbaru ke lokasi pengirim latar belakang.
Konfigurasi dan antrean tetap tersimpan. Aktifkan kembali pengirim jika Anda ingin melanjutkan pengiriman.

## Format data

Gunakan file UTF-8 tanpa header. Pisahkan empat kolom dengan tab, sesuai urutan ID pembacaan, ID chip, lokasi, dan waktu RFC 3339.

```text
p-001	chip-42	finish	2026-01-15T08:30:00Z
```

Dengan konfigurasi bawaan `{}`, endpoint menerima satu permintaan POST per pembacaan dengan token Bearer dan isi berikut.

```json
{"id":"p-001","chip":"chip-42","location":"finish","at":"2026-01-15T08:30:00Z"}
```

Gunakan `names` untuk mengganti nama kolom JSON. Gunakan `extra` untuk menambahkan parameter tetap.
Misalnya, `{"names":{"chip":"tag_id"},"extra":{"device_id":"reader-1"}}` mengirim ID chip sebagai `tag_id` dan menambahkan `device_id`.

## Konfigurasi dan operasi pada Windows

Jika Anda menggunakan npm atau Cargo, pilih **Pasang** sekali untuk menyiapkan pengirim latar belakang.

1. Buka **Konfigurasi** pada sidebar.
2. Tekan **Enter** pada **File TSV** untuk memilih file.
3. Isi URL endpoint, token Bearer, dan parameter JSON.
4. Isi URL health check jika layanan menyediakan endpoint pemeriksaan.
5. Gunakan **Tab** untuk memilih **Simpan**.
6. Tekan **Enter** untuk menyimpan konfigurasi.
7. Tekan **Spasi** pada menu utama untuk membuka konfirmasi pengiriman.
8. Tekan **Y** untuk mengaktifkan pengirim.

Panel aktivitas menampilkan waktu UTC, ID pembacaan, lokasi, dan hasil pengiriman. Pilih **Health check** lalu tekan **Enter** untuk memeriksa layanan.
Pemeriksaan menggunakan GET tanpa token Bearer dan menampilkan status HTTP serta waktu respons. Respons 2xx menandakan layanan sehat.

Pengirim tetap berjalan setelah Anda menutup TUI. Buka kembali aplikasi untuk melihat aktivitas.
Tekan **Spasi**, lalu **Y**, untuk menghentikan pengirim. Tekan **N** atau **Esc** untuk membatalkan konfirmasi.
Menu **Pasang** membuat pintasan pada menu Start. Setelah Windows memulai ulang, aktifkan kembali pengirim.

Windows menyimpan konfigurasi, antrean, dan `sender.log` dalam `%LOCALAPPDATA%\SO-Tools`. DPAPI melindungi token untuk akun Windows Anda.
Hentikan pengirim sebelum menyunting konfigurasi. Masukkan kembali token saat menyimpan perubahan.
Perubahan parameter juga berlaku untuk pembacaan yang masih menunggu pada pasangan file dan endpoint tersebut.
Pengirim mencoba kembali permintaan yang gagal. Gunakan ID pembacaan untuk menangani pengiriman berulang pada endpoint.

## Penggunaan CLI

Tetapkan `INGEST_URL` dan `SENDER_TOKEN` pada lingkungan proses. Untuk menyesuaikan JSON, tetapkan `SO_TOOLS_PAYLOAD`.
Gunakan satu file state untuk setiap pasangan TSV dan endpoint.

```sh
so-tools export.tsv sender.cursor
```

## Pengembangan dan rilis

Jalankan `make test` untuk menguji pengirim. Jalankan `make build` untuk membangun binary rilis.

Simpan fine-grained PAT milik akun GitHub `mulhamna` sebagai secret Actions `RELEASE_PLEASE_TOKEN`.
Batasi token ke repositori ini dengan izin baca dan tulis untuk Contents, Pull requests, dan Issues.
Untuk menyiapkan rilis, buka **Actions → Release Please → Run workflow** dan pilih cabang `main`.
Release Please membaca Conventional Commits dan membuka atau memperbarui pull request rilis.
Release Please memilih kenaikan terbesar dari commit pada `main` sejak rilis terakhir.

| Contoh commit | Kenaikan | Contoh dari `1.0.0` |
| --- | --- | --- |
| `fix: perbaiki pembacaan TSV` | Patch | `1.0.1` |
| `feat: tambahkan filter lokasi` | Minor | `1.1.0` |
| `feat!: ubah format payload` | Mayor | `2.0.0` |

Footer `BREAKING CHANGE: <penjelasan>` juga menandai kenaikan mayor.
Tinjau versi Cargo, versi npm, dan changelog sebelum menggabungkan pull request rilis.
Setelah pengelola menggabungkan pull request rilis, workflow `binary.yml` menguji Windows dan mengunggah binary, installer, serta paket npm ke GitHub Releases.

Untuk publikasi awal versi `0.0.0`, gunakan akun pengelola registry.
Jalankan `cargo publish --locked` dari sumber rilis.
Untuk npm, jalankan `npm publish ./mulham28-so-tools-0.0.0.tgz --access public` dengan arsip dari rilis.

Setelah publikasi awal, daftarkan GitHub Actions sebagai trusted publisher pada kedua registry.
Gunakan pemilik `mulhamna`, repositori `SO-Tools`, dan workflow `binary.yml`.
Rilis berikutnya menggunakan OIDC untuk publikasi.
