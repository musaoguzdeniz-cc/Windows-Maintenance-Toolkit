# Windows Maintenance Toolkit

Barracuda Systems' bilingual Windows 10/11 maintenance and diagnostics desktop application is implemented in Rust. It retains the obsidian and crimson interface, system dashboard, risk labels, confirmations, activity logs, and the Windows tools from version 2.

## Build and run

Use stable Rust for Windows x64:

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\WindowsMaintenanceToolkit.exe
```

The Release EXE embeds a Windows manifest requesting administrator rights, as the original app did. Accept the Windows UAC prompt to run it. You can download a built EXE from the successful **Build Windows Rust EXE** workflow's `Windows-Maintenance-Toolkit-Rust-win-x64` artifact.

The program keeps the existing settings and log location at `%LOCALAPPDATA%\Barracuda Systems\Windows Maintenance Toolkit`. Existing `settings.json` values are read using their original field names. The old C# code is retained in Git history; Rust is the build source.

## Features

- Live EN/TR language selection and system dashboard with CPU, GPU, RAM, disks, Windows build, uptime, BIOS/UEFI, Secure Boot, TPM, virtualization, Defender, and firewall data
- SFC, DISM, CHKDSK, full health checks, temporary file cleanup, Windows Update cache repair, restore points, network tests, and Windows management consoles
- Actual exit codes and output in timestamped logs, export, configurable retention, single operation at a time, risk confirmations, optional restore points, and minimize to tray
- Temporary file cleanup preview by folder, with file counts and estimated space. Select which folders to clean before starting.
- Windows Update cache repair progress, with service, cleanup, recovery, and restart checks, step errors, and the process exit code.
- No synthetic health percentage or automatic disabling of critical services

**Risk:** SFC, DISM, cleanup, network reset and Windows Update repair can change the system and may take time. The interface shows the command before you run it. Windows Update repair clears only the `SoftwareDistribution\Download` cache after checking its path, then attempts to restart the update services even if clearing fails.

---

# Türkçe

Windows Maintenance Toolkit artık Rust ile yazılmış bir Windows 10/11 masaüstü uygulamasıdır. Obsidian siyah ve crimson arayüzü, Türkçe/İngilizce seçimi, sistem bilgileri, onarım ve tanılama araçları, risk uyarıları ve günlükleri korunur.

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\WindowsMaintenanceToolkit.exe
```

Release EXE önceki sürüm gibi Windows yönetici izni ister. GitHub Actions'ın başarılı **Build Windows Rust EXE** çalışmasından `Windows-Maintenance-Toolkit-Rust-win-x64` dosyasını indirebilirsiniz. Önceki ayarlar ve günlükler aynı `%LOCALAPPDATA%\Barracuda Systems\Windows Maintenance Toolkit` konumunda kalır.

SFC, DISM, temizlik, ağ sıfırlama ve Windows Update onarımı sistemi değiştirebilir. İşlemi başlatmadan önce arayüzde komut ve risk düzeyi gösterilir. Tam Sağlık Denetimi yalnızca gerçek komut sonuçlarını kullanır; yapay sağlık yüzdesi üretmez.
