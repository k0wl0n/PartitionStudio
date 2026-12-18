# Partition Studio user guide

How each page works. For installing, see the [README](../README.md#install).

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
changes (merge, extend, move, wipe, conversions) stay practice-only. Copy Partition works on real disks when the
copy is as large as the partition: the source is only read (NTFS from a snapshot, so it may be in use), and the
copy goes into a new partition and is checked before it is kept.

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
