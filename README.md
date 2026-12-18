# Partition Studio

A desktop partition manager (Rust + egui) in a quiet black style: disk cards with storage bars and
partition rows, a tools panel on the right, and a pending-changes capsule (Apply / Undo / Discard).

**Look:** a black ground with white content at stepped opacity (96, 62 and 50 %), surface cards at white
8 %, capsule buttons (one primary action per page, in the accent tint) and colour only where it means
something: partition kinds, status and the main action. A tab row at the top of every page switches
between Partitions, Disk Analyzer, Disk Health, Settings and About; the open page shows its label and
the selection glides to it. Dialogs and notices are black cards with a hairline edge. Every colour,
radius and type size comes from `src/app/theme.rs`.

**Starts as administrator:** the app asks Windows for administrator rights when it opens (Settings ›
Start as administrator, on by default; skipped when it starts with Windows, for `--screenshot` and with
`--no-elevate`). With those rights it opens in Real Disk Mode. Without them it opens as a **dry run**:
every operation changes only the on-screen layout, the button reads **Apply (Dry Run)**, and its dialog
warns that nothing will be written and offers **Real Disk Mode…** to switch. If the disks can't be read,
practice disks are shown instead.

**Drive changes** are noticed on their own: every 1.5 s the program compares the drive letters and physical
drives present. When a drive is plugged in or removed, the disks are read again and a short note says what
changed. Disk Health rescans straight away and logs it. With changes queued, nothing is thrown away: a banner
offers Reload instead. Settings › Monitoring › Reload when drives change turns the automatic reload off.

**Real Disk Mode** (the 🔓 Real Disk Mode / 🔒 Dry run pill in the header, or More › General): writes your
queued changes to the real disks. It needs administrator rights (without them the app offers to restart
elevated). Operations queue freely; only **Apply** asks for agreement: a short list of consequences, a tick
box ("I understand the consequences…") that unlocks **Apply to Disks**, and the full terms on request (you
act knowingly, the app gives no warranty and isn't responsible, re-check every change). System, boot, EFI,
reserved and recovery partitions are always protected, and riskier
changes (merge, extend, move, copy, wipe, conversions) stay practice-only. See `MECHANICS.md`.

**Disk Analyzer page** (📊 tab at the top, More › Tools, or a partition's tools): a dedicated page in
the same style as the Partitions page. It lists your drives with used/free bars and a Scan button, plus a no-typing folder picker. A scan
draws a ring (sunburst) chart of folders five levels deep. Hover a slice for its size, click a folder slice or row
to go inside, click the centre or a breadcrumb to go back up. The side panel lists Contents, Largest files and
Types, with free space. The **◎ Rings / ▣ Treemap** switch at the top shows the same scan as nested blocks
(sized by space, coloured per folder): click a folder block to go inside, click a file to select it,
double-click a file to show it in File Explorer, right-click for more. In the Contents and Largest files lists, tick the circle (or click a file) to select it
for deleting, use the 📂 button or double-click to show it in File Explorer, and right-click for "Open its folder
here". Slices can be selected by right-click too. Then **Move to Recycle Bin** (after a confirmation; Windows and
system folders are protected). Scanning only reads; junctions and links aren't followed.

**Disk Health page** (❤ tab at the top, or More › Tools): every drive in a list with its health and
temperature, and five tabs for the selected one. **Overview**: performance and health bars, a written status,
power-on time, estimated remaining life, lifetime reads/writes. **Temperature**: current, today's average/max/min,
highest/lowest ever measured, the drive's own limits, a live chart and daily charts. **S.M.A.R.T.**: the NVMe health
log with thresholds and explanations. **Information**: model, firmware, serial, size, drive letters, NVMe properties.
**Performance**: data read/written, live read/write/transfer rates and disk activity with charts. **Tests**: a
read-only surface test (quick or full), a 10-second random seek test, and the drive's own short/extended self-test
with its history. **Log & Alerts**: start with Windows, keep running in the notification area when closed, pop-up
alerts, and the event log.

NVMe health, temperature and S.M.A.R.T. need no administrator rights (drives are opened with no access rights,
for queries only). SATA and USB S.M.A.R.T., the surface and seek tests, and starting self-tests need administrator
rights; the page offers "Restart as Administrator". Monitoring files (`temperatures.json`, `drive_state.json`,
`events.log`, `settings.json`) are kept in the `Partition Studio` folder under the user's roaming app data.

**Settings page** (⚙ tab at the top, or More › Tools › Settings): a one-click **recommended setup**;
**notifications** (on/off, warnings or only critical, separate switches for health, temperature and drives coming and
going, a test button); **start-up and background** (start with Windows, tray icon on/off, keep running when closed,
which page opens first); **monitoring** (check every 5 s – 5 min, automatic or custom warm/hot temperatures, health
alert level, how often alerts may repeat: every change, 1, 5 (default), 15, 30 or 60 minutes);
**data** (clear the event log, open the data folder, reset). Temperature alerts also use a 3 °C margin before a
drive counts as cooled down, so a drive sitting at a level doesn't flood the log.

**Keeping pop-ups quiet:** a drive turning warm is only logged; pop-ups come for its hot level, health problems and
(when switched on) drives coming and going. Each drive and topic gets at most one pop-up per repeat time, except
critical problems. With two copies running (the tray copy and a window opened as administrator), only one of them
logs and pops up drive events.

**About page** (More › Help › About Partition Studio): the three tools with buttons to open each, a comparison
with typical partition managers, space analyzers and health monitors (by category, no product names), why this
app is different, and its safety promises.

**Background monitoring**: the drive monitor runs whenever the program runs. With a tray icon (green/orange/red,
tooltip with the lowest health and hottest drive; Open / Disk Health / Exit), closing the window hides it there.
`--background` starts hidden (used by "Start with Windows", a per-user Run entry).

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
- `.github/workflows/release.yml` – publishes a GitHub release when a `v*` tag is pushed.
- `src/tray.rs` – the notification-area icon, its menu and pop-ups.
- `src/real.rs` – Real Disk Mode: plans queued changes as Windows storage commands and runs them.
- `src/app/dialogs.rs` – operation dialogs; `src/app/widgets.rs` – small drawing helpers (capsules, cards, dialogs); `src/app/theme.rs` – the colour, radius and type-size palette.
- `build.rs` – lets a rebuild succeed while the previous build is still running (e.g. in the tray): a locked
  `partition-studio.exe` (and its `deps/partition_studio.exe` twin) is renamed to `…in-use-N.exe`, and those copies
  are removed once closed. It also links in the Windows resources: the icon (8 sizes) and the file's name and version.
- `MECHANICS.md` / `mechanics.json` – rules and numbers taken from the original program.
- `GAPS.md` – what dedicated drive-health monitors do that this app doesn't yet.
