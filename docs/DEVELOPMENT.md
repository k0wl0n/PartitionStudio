# Developing Partition Studio

Building, testing, releasing and how the code is laid out. Paths are relative to the repository root.

## Build and run

```
cargo build
cargo run
cargo test
```

`--screenshot <file.png>` opens the window in the background on practice disks, draws ~120 frames,
saves a picture and exits. `PARTITION_STUDIO_SELECT=disk:block` preselects a block and
`PARTITION_STUDIO_DIALOG=create|format|resize|apply` opens a dialog, and `PARTITION_STUDIO_PAGE=analyzer`
(with `PARTITION_STUDIO_SCAN=<folder>`, `PARTITION_STUDIO_VIEW=treemap`) opens the Disk Analyzer page, scanning that folder;
`PARTITION_STUDIO_PAGE=settings|about` opens those pages, and `PARTITION_STUDIO_PAGE=health` (with `PARTITION_STUDIO_HEALTH_TAB=0..6`, `PARTITION_STUDIO_HEALTH_SCROLL=<points>`) opens Disk Health.
Screenshot runs never write to the event log or the monitoring files and show no tray icon.

## Releasing

```
cargo build --release
```

The finished program is `target/release/partition-studio.exe`: a single file that can be copied to another
Windows 10/11 PC and run directly. Unsigned programs may trigger a SmartScreen warning.

### MSI installer and GitHub release

```
pwsh scripts/publish.ps1
```

builds the downloads into `artifacts/`: `PartitionStudio-<version>-windows-x64.msi`, a zip with the program and
`SHA256SUMS.txt`. The version comes from `Cargo.toml`. It needs Rust (pinned in `rust-toolchain.toml`) and the .NET SDK
(pinned in `global.json`) for WiX; WiX packages are restored from `installer/packages.lock.json`. The MSI installs for
everyone into `Program Files\Partition Studio` with a Start menu shortcut, closes a running copy before replacing or
removing it, and on uninstall also removes the Start with Windows entry (settings and history stay).
`scripts/test-installer.ps1 -Msi <file>` (administrator terminal) installs, starts, uninstalls and checks each step.

To publish a release, set the new version in `Cargo.toml`, commit, then push a matching tag (`git tag v0.2.0;
git push origin v0.2.0`). `.github/workflows/release.yml` checks the tag against `Cargo.toml`, runs the tests, builds
the MSI and zip, records build provenance and creates the GitHub release with those files.

### Installer and uninstaller

```
make-setup.cmd
```

builds the release program and saves it as `dist/PartitionStudio-Setup.exe`. The program is its own installer:
when its file name contains "Setup" (or it's started with `--setup`) it opens a three-step wizard (Welcome,
Options, Install). The options are just me (`%LOCALAPPDATA%\Programs\Partition Studio`, no administrator rights)
or everyone (`Program Files`, restarts as administrator), Start menu and desktop shortcuts, start with Windows,
and open when finished. It also adds an Apps & features entry. Uninstalling (Windows Settings › Apps, or
Settings › Data › Uninstall… in the program, or `--uninstall`) closes running copies and removes the program,
shortcuts, start-up entry and Apps & features entry, optionally with settings and history. Only the program's own
files are deleted. `--quiet` installs or uninstalls without a window, and `--all-users` picks the everyone install.

## Layout

- `src/model.rs` – disks, partitions, file-system rules, size text, reading real disks.
- `src/ops.rs` – every operation (create, delete, format, move/resize, extend, split, merge, copy, …).
- `src/app.rs` – main window: page tabs, header and More menu, disk cards (storage bar + rows), tools panel, bottom bar.
- `src/analyzer.rs` – Disk Analyzer scanning: folder tree with sizes, largest files, types; Recycle Bin moves.
- `src/app/analyzer_page.rs` – the Disk Analyzer page: drive list, ring chart and treemap, contents panel, clean-up tray.
- `src/app/treemap.rs` – squarified treemap layout.
- `src/health.rs` – drive facts, NVMe health log and identify data, I/O counters, the live monitor, health rules.
- `src/drive_watch.rs` – notices drives being plugged in or removed.
- `src/app/health_page.rs` – the Disk Health page and its seven tabs.
- `src/ata.rs` – SATA S.M.A.R.T. (SMART_RCV_DRIVE_DATA) and USB-bridge S.M.A.R.T. (SAT pass-through), self-test start.
- `src/surface.rs` – read-only surface test and random seek test.
- `src/events.rs` – settings (saved in `settings.json`), event log, start with Windows.
- `src/app/settings_page.rs` – the Settings page.
- `src/app/about_page.rs` – the About page.
- `src/icon.rs` – the program icon, drawn in code; used for the window and (through `build.rs`) the .exe file.
- `src/setup.rs` – installing and uninstalling (program folder, shortcuts, Apps & features entry).
- `src/app/setup_window.rs` – the installer wizard and uninstall window.
- `make-setup.cmd` – builds `dist/PartitionStudio-Setup.exe`.
- `installer/` – the WiX MSI project (`Package.wxs`, `License.rtf` with the terms from `src/app/dialogs.rs`).
- `scripts/publish.ps1` – builds the MSI, zip and checksums; `scripts/test-installer.ps1` – checks install and uninstall.
- `scripts/test-copy-partition.ps1` – checks Copy Partition on two throwaway VHDX disks (administrator terminal); it
  refuses any disk that isn't one of its own virtual disks.
- `.github/workflows/release.yml` – publishes a GitHub release when a `v*` tag is pushed.
- `docs/` – the user guide, this file, and the README pictures in `docs/images/` (screenshots taken with `--screenshot` on practice disks).
- `src/tray.rs` – the notification-area icon, its menu and pop-ups.
- `src/real.rs` – Real Disk Mode: plans queued changes as Windows storage commands and runs them.
- `src/copy_part.rs` – Copy Partition on real disks: snapshot or lock the source, verified block copy into a new partition.
- `src/app/dialogs.rs` – operation dialogs; `src/app/widgets.rs` – small drawing helpers (capsules, cards, dialogs); `src/app/theme.rs` – the colour, radius and type-size palette.
- `build.rs` – lets a rebuild succeed while the previous build is still running (e.g. in the tray): a locked
  `partition-studio.exe` (and its `deps/partition_studio.exe` twin) is renamed to `…in-use-N.exe`, and those copies
  are removed once closed. It also links in the Windows resources: the icon (8 sizes) and the file's name and version.
