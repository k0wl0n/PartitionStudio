# Partition Studio

![Partition Studio: partitions, disk space and drive health in one Windows app](docs/images/header.png)

[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows)](#install)
[![Rust](https://img.shields.io/badge/Rust-1.97-000000?logo=rust)](rust-toolchain.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Partition Studio puts three disk tools in one free Windows app: a **partition manager**, a **disk space
analyzer** and a **drive health monitor**. It is a single native program written in Rust, with no account,
no ads and no network use. Your settings and history stay on your PC.

Every change is safe to try first. Partition operations queue up as a preview, and nothing touches a disk
until you press **Apply**, tick the agreement and confirm. Without administrator rights the app runs as a
dry run, so you can explore your real layout without risk.

- [Screenshots](#screenshots)
- [Features](#features)
- [How it compares](#how-it-compares)
- [Install](#install)
- [Safety and privacy](#safety-and-privacy)
- [Build from source](#build-from-source)
- [License](#license)

## Screenshots

| Partitions | Move / resize |
|---|---|
| ![Disk cards with storage bars, partition rows and the tools panel](docs/images/partitions.png) | ![Move/Resize dialog with a draggable size bar](docs/images/resize.png) |
| **Disk Analyzer: rings** | **Disk Analyzer: treemap** |
| ![Ring chart of a folder five levels deep, with its contents listed beside it](docs/images/analyzer-rings.png) | ![Treemap of the same scan, one block per folder and file](docs/images/analyzer-treemap.png) |
| **Disk Health** | **Temperature** |
| ![Health and performance bars, a written status and lifetime figures for an NVMe drive](docs/images/health-overview.png) | ![Current, daily and lifetime temperatures with a live chart](docs/images/health-temperature.png) |
| **Apply to real disks** | **Settings** |
| ![Apply dialog listing the consequences and an agreement tick box](docs/images/apply.png) | ![Notification, start-up and monitoring settings](docs/images/settings.png) |

## Features

### Partitions

- Disk cards with a storage bar and a row per partition: capacity, used, unused, file system, type and status.
- Create, delete, format, resize, split, change label or drive letter, hide/unhide, set active, and initialize or
  convert an empty disk between MBR and GPT. All of these work on real disks.
- Copy a partition (NTFS, FAT32, exFAT, FAT) into free space on the same or another disk, even while it is in use:
  the source is only read, from a snapshot, and the copy is checked block by block before it is kept.
- Merge, extend, move, wipe, align and file-system conversions can be planned and previewed as practice.
  They are not applied to real disks yet.
- Changes queue up with **Undo** and **Discard**. **Apply** runs them one at a time through Windows' own storage
  commands, stops at the first failure and reads the disks again.
- System, boot, EFI, reserved and recovery partitions are always protected.
- Plugging in or removing a drive is noticed within seconds, and the disks are read again by themselves.

### Disk Analyzer

- Scan a drive or any folder, without typing a path.
- See it as a **ring chart** (five levels deep) or a **treemap**. Click a slice or block to go inside.
- Side lists of contents, the largest files and the largest file types, with free space.
- Select files and folders and **move them to the Recycle Bin** after a confirmation. Windows and system folders
  are refused. Scanning only reads, and links and junctions are not followed.

### Disk Health

- Every drive with its health %, performance % and temperature, with a plain-language status.
- **NVMe drives need no administrator rights.** SATA and USB S.M.A.R.T. (through standard USB bridges) need them.
- Seven tabs: Overview, Temperature (today, lifetime highs and lows, live and daily charts), S.M.A.R.T. with
  explanations, Information, Performance (live read/write rates and activity), Tests, and Log & Alerts.
- Tests: a read-only surface test (quick or full), a 10-second random seek test, and the drive's own short or
  extended self-test with its history.

### Monitoring and alerts

- Keeps watching from the notification area. The tray icon turns green, orange or red and shows the lowest
  health and hottest drive.
- Windows pop-ups for failing health, new bad sectors, critical drive warnings and the hot temperature level.
  You choose the level, the topics and how often alerts may repeat.
- Built not to nag. A warm drive is only logged, each drive and topic gets one pop-up per repeat time (critical
  problems always show), and a 3 °C margin stops a drive at a limit from flipping back and forth.
- Optional start with Windows, a full event log, and a one-click recommended setup.

The [user guide](docs/USER_GUIDE.md) walks through every page in detail.

## How it compares

Partition Studio covers ground that usually takes three separate programs. The specialists still go deeper in
their own area. This table shows where each one stands.

| | Partition Studio | MiniTool Partition Wizard Free | MiniTool Partition Wizard Pro | Hard Disk Sentinel Standard / Pro | WizTree / WinDirStat |
|---|:---:|:---:|:---:|:---:|:---:|
| **Price** | Free (MIT) | Free | From US$59 a year, 1 PC | €20 / €31 per PC, lifetime | WizTree free for personal use · WinDirStat free |
| **Open source** | ✅ | ❌ | ❌ | ❌ | WinDirStat ✅ · WizTree ❌ |
| **Partitions** | | | | | |
| Create, delete, format, resize, split | ✅ | ✅ | ✅ | ❌ | ❌ |
| Copy partition | ✅ | ✅ | ✅ | ❌ | ❌ |
| Merge, move, extend | 🟡 Preview only | ✅ | ✅ | ❌ | ❌ |
| Migrate OS to SSD / clone system disk | ❌ | ❌ | ✅ | ❌ | ❌ |
| Convert MBR ↔ GPT | 🟡 Empty disks | ✅ Data disks | ✅ Including the OS disk | ❌ | ❌ |
| Data and partition recovery | ❌ | ❌ | ✅ | ❌ | ❌ |
| Bootable rescue media | ❌ | ❌ | ✅ | ❌ | ❌ |
| **Disk space** | | | | | |
| Folder size analyzer | ✅ Rings + treemap | ✅ | ✅ | ❌ | ✅ Treemap |
| Clean up to the Recycle Bin from the analyzer | ✅ | ✅ | ✅ | ❌ | ✅ |
| **Drive health** | | | | | |
| Health %, S.M.A.R.T. for NVMe / SATA / USB | ✅ | ❌ | ❌ | ✅ | ❌ |
| Live temperature, history and charts | ✅ | ❌ | ❌ | ✅ | ❌ |
| Background monitoring with tray icon and pop-ups | ✅ | ❌ | ❌ | ✅ | ❌ |
| E-mail and network alerts | ❌ | ❌ | ❌ | ✅ | ❌ |
| Surface test | ✅ Read-only | ✅ | ✅ | ✅ Read and write, repair in Pro | ❌ |
| Benchmark / seek test | 🟡 Seek test + live rates | ✅ | ✅ | ✅ | ❌ |
| Drive self-tests (short / extended) | ✅ | ❌ | ❌ | ✅ | ❌ |
| Hardware RAID health, scheduled backup | ❌ | ❌ | ❌ | ✅ Pro | ❌ |

✅ yes · 🟡 partly · ❌ no.

**Where the others are stronger.** MiniTool Partition Wizard applies every partition operation to real disks,
including merge, move, OS migration and recovery, most of them in its paid editions. Hard Disk Sentinel supports
more drive types (RAID controllers and more USB bridges), sends e-mail and network alerts, and can repair weak
sectors. WizTree reads the NTFS file table directly, so it scans very large drives much faster than a folder walk.

**Where Partition Studio is different.** It brings partitions, space and health together in one free program
with a dry-run mode on your real layout. NVMe health works without administrator rights, and the app makes no
network connections.

Compared in December 2026 from each vendor's public pages:
[MiniTool edition comparison](https://www.partitionwizard.com/comparison.html),
[MiniTool Partition Wizard Free](https://www.partitionwizard.com/free-partition-manager.html),
[Hard Disk Sentinel store and feature table](https://www.hdsentinel.com/store.php),
[WizTree](https://diskanalyzer.com/) and [WinDirStat](https://windirstat.net/).
Prices and features change, so check the vendors' sites. Product names are trademarks of their owners.

## Install

**Requirements:** Windows 10 or 11, 64-bit (x64). Administrator rights are needed to change disks and to read
SATA/USB S.M.A.R.T.; everything else works without them.

### Installer (recommended)

1. Download `PartitionStudio-<version>-windows-x64.msi` from the
   [latest release](https://github.com/k0wl0n/PartitionStudio/releases/latest).
2. Run it and accept the Windows prompt. The app is installed for everyone in `Program Files\Partition Studio`
   with a Start menu shortcut.
3. The installer is not code-signed yet. If Microsoft Defender SmartScreen appears, choose **More info** and then
   **Run anyway**.

To uninstall, use **Windows Settings › Apps › Installed apps › Partition Studio › Uninstall**. A running copy is
closed first, and the start-with-Windows entry is removed. Your settings and history in
`%APPDATA%\Partition Studio` stay unless you delete that folder.

### Portable

Download `PartitionStudio-<version>-windows-x64.zip`, unzip it anywhere and run `partition-studio.exe`.

### Verify the download

Each release has a `SHA256SUMS.txt`. In PowerShell:

```powershell
Get-FileHash .\PartitionStudio-0.1.0-windows-x64.msi -Algorithm SHA256
```

The hash must match the line for that file. Releases built by GitHub Actions also carry a build provenance
attestation, which you can check with `gh attestation verify <file> --repo k0wl0n/PartitionStudio`.

## Safety and privacy

- Nothing is written to a disk until you apply queued changes in Real Disk Mode and tick the agreement.
- System, boot, EFI, reserved and recovery partitions are never changed. Riskier operations stay practice-only.
- Back up first. Changing partitions can lose data, and the app comes with no warranty (see [LICENSE](LICENSE)).
- No account, no telemetry, no network use. Settings, the event log and temperature history are kept in
  `%APPDATA%\Partition Studio`.

## Build from source

You need [Rust](https://rustup.rs/) (the version is pinned in `rust-toolchain.toml`) and the MSVC build tools.

```powershell
git clone https://github.com/k0wl0n/PartitionStudio.git
cd PartitionStudio
cargo run --release
cargo test
```

Building the MSI, releasing, screenshot options and the code layout are covered in
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## License

[MIT](LICENSE) © 2026 The Partition Studio contributors.
