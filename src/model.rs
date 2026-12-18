use serde::Deserialize;

pub const SECTOR: u64 = 512;
pub const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;
pub const GIB: u64 = 1024 * MIB;
pub const TIB: u64 = 1024 * GIB;

/// Gaps smaller than this are alignment slack, not usable unallocated space.
pub const MIN_GAP: u64 = MIB;
pub const ALIGNMENT: u64 = MIB;

pub const FAT32_MIN_SECTORS_EXCLUSIVE: u64 = 68_582;
pub const EXFAT_MIN_SECTORS_EXCLUSIVE: u64 = 68_583;
pub const SWAP_MIN_SECTORS_EXCLUSIVE: u64 = 14_335;
pub const FAT16_MIN: u64 = 16 * MIB;
pub const FAT16_MAX: u64 = 4 * GIB;
pub const EXT_MIN: u64 = 0x3800 * SECTOR;
pub const NTFS_MAX_CLUSTER: u64 = 2 * MIB;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileSystem {
    Unformatted,
    Fat16,
    Fat32,
    ExFat,
    Ntfs,
    Ext2,
    Ext3,
    Ext4,
    LinuxSwap,
    Other,
}

impl FileSystem {
    pub fn name(self) -> &'static str {
        match self {
            FileSystem::Unformatted => "Unformatted",
            FileSystem::Fat16 => "FAT16",
            FileSystem::Fat32 => "FAT32",
            FileSystem::ExFat => "exFAT",
            FileSystem::Ntfs => "NTFS",
            FileSystem::Ext2 => "Ext2",
            FileSystem::Ext3 => "Ext3",
            FileSystem::Ext4 => "Ext4",
            FileSystem::LinuxSwap => "Linux Swap",
            FileSystem::Other => "Other",
        }
    }

    pub fn parse(text: &str) -> FileSystem {
        match text.to_ascii_uppercase().as_str() {
            "NTFS" => FileSystem::Ntfs,
            "FAT32" => FileSystem::Fat32,
            "FAT" | "FAT16" => FileSystem::Fat16,
            "EXFAT" => FileSystem::ExFat,
            "REFS" => FileSystem::Other,
            "" => FileSystem::Other,
            _ => FileSystem::Other,
        }
    }

    pub fn label_max(self) -> Option<usize> {
        match self {
            FileSystem::Fat16 | FileSystem::Fat32 => Some(11),
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => Some(14),
            FileSystem::Ntfs => Some(126),
            _ => None,
        }
    }

    pub fn is_fat(self) -> bool {
        matches!(self, FileSystem::Fat16 | FileSystem::Fat32)
    }

    pub fn has_letter(self) -> bool {
        matches!(
            self,
            FileSystem::Fat16 | FileSystem::Fat32 | FileSystem::ExFat | FileSystem::Ntfs
        )
    }

    /// Choices the create/format dialogs offer for a partition of this size.
    pub fn choices_for_size(size: u64) -> Vec<FileSystem> {
        let sectors = size / SECTOR;
        let mut list = Vec::new();
        if (FAT16_MIN..=FAT16_MAX).contains(&size) {
            list.push(FileSystem::Fat16);
        }
        if sectors > FAT32_MIN_SECTORS_EXCLUSIVE {
            list.push(FileSystem::Fat32);
        }
        if sectors > EXFAT_MIN_SECTORS_EXCLUSIVE {
            list.push(FileSystem::ExFat);
        }
        list.push(FileSystem::Ntfs);
        if size >= EXT_MIN {
            list.extend([FileSystem::Ext2, FileSystem::Ext3, FileSystem::Ext4]);
        }
        if sectors > SWAP_MIN_SECTORS_EXCLUSIVE {
            list.push(FileSystem::LinuxSwap);
        }
        list.push(FileSystem::Unformatted);
        list
    }

    /// Cluster sizes in bytes; 0 means "Default".
    pub fn cluster_choices(self, size: u64) -> Vec<u32> {
        let mut list = vec![0];
        let (min, max) = match self {
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => (1024, 4096),
            FileSystem::LinuxSwap | FileSystem::Unformatted | FileSystem::Other => return list,
            FileSystem::Ntfs => ntfs_cluster_range(size),
            _ => (512, 64 * 1024),
        };
        let mut cluster = min;
        while cluster <= max {
            list.push(cluster);
            cluster *= 2;
        }
        list
    }

    pub fn default_cluster(self, size: u64) -> u32 {
        match self {
            FileSystem::Ntfs | FileSystem::ExFat => 4096,
            FileSystem::Fat32 if size <= 8 * GIB => 4096,
            FileSystem::Fat32 if size <= 16 * GIB => 8192,
            FileSystem::Fat32 if size <= 32 * GIB => 16384,
            FileSystem::Fat32 => 32768,
            FileSystem::Fat16 => 32768,
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => 4096,
            _ => 0,
        }
    }

    /// Space a freshly formatted file system already uses (metadata).
    pub fn fresh_used(self, size: u64) -> u64 {
        match self {
            FileSystem::Ntfs => (size / 400).clamp(8 * MIB, 600 * MIB).min(size),
            FileSystem::Fat32 | FileSystem::Fat16 => (size / 2000).clamp(64 * KIB, 64 * MIB).min(size),
            FileSystem::ExFat => (size / 4000).clamp(128 * KIB, 64 * MIB).min(size),
            FileSystem::Ext2 | FileSystem::Ext3 | FileSystem::Ext4 => (size / 60).min(size),
            _ => 0,
        }
    }
}

/// NTFS cluster limits in bytes: the smallest cluster keeps the cluster count below 2^32-1
/// (at most 128 sectors); the largest is 2 MB (Windows 10+) halved until there are at least 2048 clusters.
pub fn ntfs_cluster_range(size: u64) -> (u32, u32) {
    let sectors = size / SECTOR;
    let mut min_sectors = 1u64;
    while min_sectors < 128 && sectors / min_sectors >= 0xFFFF_FFFF {
        min_sectors *= 2;
    }
    let mut max_bytes = NTFS_MAX_CLUSTER;
    while max_bytes > SECTOR && size / max_bytes <= 0x7FF {
        max_bytes /= 2;
    }
    let min_bytes = (min_sectors * SECTOR).min(max_bytes);
    (min_bytes as u32, max_bytes as u32)
}

pub fn cluster_text(bytes: u32) -> String {
    if bytes == 0 {
        "Default".to_string()
    } else if bytes < 1024 {
        format!("{bytes} Bytes")
    } else {
        format!("{} KB", bytes / 1024)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartitionStyle {
    Mbr,
    Gpt,
}

impl PartitionStyle {
    pub fn name(self) -> &'static str {
        match self {
            PartitionStyle::Mbr => "MBR",
            PartitionStyle::Gpt => "GPT",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartKind {
    Primary,
    Logical,
}

#[derive(Clone, Debug)]
pub struct Partition {
    pub start: u64,
    pub size: u64,
    pub used: u64,
    pub fs: FileSystem,
    pub label: String,
    pub letter: Option<char>,
    pub kind: PartKind,
    pub active: bool,
    pub boot: bool,
    pub system: bool,
    pub hidden: bool,
    pub cluster: u32,
    pub serial: u32,
    pub type_name: String,
}

impl Partition {
    pub fn end(&self) -> u64 {
        self.start + self.size
    }

    pub fn unused(&self) -> u64 {
        self.size.saturating_sub(self.used)
    }

    pub fn status(&self) -> String {
        let mut parts = Vec::new();
        if self.active {
            parts.push("Active");
        }
        if self.boot {
            parts.push("Boot");
        }
        if self.system {
            parts.push("System");
        }
        if self.hidden {
            parts.push("Hidden");
        }
        if parts.is_empty() {
            "None".to_string()
        } else {
            parts.join(" & ")
        }
    }

    pub fn display_name(&self) -> String {
        let letter = self.letter.map(|l| format!("{l}:")).unwrap_or_else(|| "*:".to_string());
        if self.label.is_empty() {
            letter
        } else {
            format!("{letter}{}", self.label)
        }
    }

    pub fn new_data(start: u64, size: u64, fs: FileSystem, kind: PartKind) -> Partition {
        Partition {
            start,
            size,
            used: fs.fresh_used(size),
            fs,
            label: String::new(),
            letter: None,
            kind,
            active: false,
            boot: false,
            system: false,
            hidden: false,
            cluster: fs.default_cluster(size),
            serial: pseudo_serial(start ^ size),
            type_name: "Data Partition".to_string(),
        }
    }
}

pub fn pseudo_serial(seed: u64) -> u32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_5A5A;
    x ^= x >> 29;
    (x & 0xFFFF_FFFF) as u32
}

#[derive(Clone, Debug)]
pub struct Disk {
    pub number: usize,
    pub model: String,
    pub size: u64,
    pub style: PartitionStyle,
    pub removable: bool,
    pub partitions: Vec<Partition>,
}

/// One block of the disk map / one row of the list: a partition or a free gap.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub start: u64,
    pub size: u64,
    pub part: Option<usize>,
}

impl Disk {
    /// The first 1 MiB is reserved for the partition table and boot code.
    pub fn first_usable(&self) -> u64 {
        MIB
    }

    pub fn last_usable(&self) -> u64 {
        match self.style {
            PartitionStyle::Gpt => self.size.saturating_sub(MIB),
            PartitionStyle::Mbr => self.size,
        }
    }

    pub fn sort(&mut self) {
        self.partitions.sort_by_key(|p| p.start);
    }

    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        let mut cursor = self.first_usable();
        for (index, part) in self.partitions.iter().enumerate() {
            if part.start > cursor && part.start - cursor >= MIN_GAP {
                out.push(Segment { start: cursor, size: part.start - cursor, part: None });
            }
            out.push(Segment { start: part.start, size: part.size, part: Some(index) });
            cursor = cursor.max(part.end());
        }
        let last = self.last_usable();
        if last > cursor && last - cursor >= MIN_GAP {
            out.push(Segment { start: cursor, size: last - cursor, part: None });
        }
        out
    }

    pub fn segment_at(&self, start: u64) -> Option<Segment> {
        self.segments().into_iter().find(|s| s.start == start)
    }

    pub fn free_around(&self, index: usize) -> (u64, u64) {
        let part = &self.partitions[index];
        let lower = if index == 0 { self.first_usable() } else { self.partitions[index - 1].end() };
        let upper = self.partitions.get(index + 1).map(|p| p.start).unwrap_or(self.last_usable());
        (part.start.saturating_sub(lower), upper.saturating_sub(part.end()))
    }

    pub fn primary_count(&self) -> usize {
        self.partitions.iter().filter(|p| p.kind == PartKind::Primary).count()
    }

    pub fn has_logical(&self) -> bool {
        self.partitions.iter().any(|p| p.kind == PartKind::Logical)
    }

    pub fn used_total(&self) -> u64 {
        self.partitions.iter().map(|p| p.used).sum()
    }
}

pub fn align_up(value: u64) -> u64 {
    value.div_ceil(ALIGNMENT) * ALIGNMENT
}

pub fn align_down(value: u64) -> u64 {
    value / ALIGNMENT * ALIGNMENT
}

/// Same rule as the original: divide by 1024 until the next unit would drop below 1,
/// show two decimals and drop a trailing ".00".
pub fn size_text(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    let mb = kb / 1024.0;
    let gb = mb / 1024.0;
    let tb = gb / 1024.0;
    let text = if tb >= 1.0 {
        format!("{tb:.2} TB")
    } else if gb >= 1.0 {
        format!("{gb:.2} GB")
    } else if mb >= 1.0 {
        format!("{mb:.2} MB")
    } else if kb >= 1.0 {
        format!("{kb:.2} KB")
    } else {
        format!("{bytes} B")
    };
    text.replacen(".00", "", 1)
}

pub fn used_letters(disks: &[Disk]) -> Vec<char> {
    disks
        .iter()
        .flat_map(|d| d.partitions.iter().filter_map(|p| p.letter))
        .collect()
}

pub fn free_letters(disks: &[Disk]) -> Vec<char> {
    let used = used_letters(disks);
    ('C'..='Z').filter(|l| !used.contains(l)).collect()
}

fn part(
    start_mib: u64,
    size: u64,
    used: u64,
    fs: FileSystem,
    label: &str,
    letter: Option<char>,
    type_name: &str,
) -> Partition {
    let start = start_mib * MIB;
    Partition {
        start,
        size,
        used,
        fs,
        label: label.to_string(),
        letter,
        kind: PartKind::Primary,
        active: false,
        boot: false,
        system: false,
        hidden: false,
        cluster: fs.default_cluster(size),
        serial: pseudo_serial(start ^ size),
        type_name: type_name.to_string(),
    }
}

/// Practice layout used when the real disks can't be read and for screenshots.
pub fn sample_disks() -> Vec<Disk> {
    let mut efi = part(1, 100 * MIB, 32 * MIB, FileSystem::Fat32, "", None, "EFI System partition");
    efi.system = true;
    let msr = part(101, 16 * MIB, 16 * MIB, FileSystem::Other, "", None, "Reserved Partition");
    let mut c = part(117, 237 * GIB, 96 * GIB, FileSystem::Ntfs, "System", Some('C'), "Data Partition");
    c.boot = true;
    let rec_start = 117 + 237 * 1024;
    let recovery = part(rec_start, 750 * MIB, 640 * MIB, FileSystem::Ntfs, "", None, "Recovery Partition");
    let d_start = rec_start + 750;
    let d = part(d_start, 165 * GIB, 41 * GIB, FileSystem::Ntfs, "Work", Some('D'), "Data Partition");

    let disk1 = Disk {
        number: 1,
        model: "NVMe SSD 512GB".to_string(),
        size: 476_940 * MIB,
        style: PartitionStyle::Gpt,
        removable: false,
        partitions: vec![efi, msr, c, recovery, d],
    };

    let mut sys_res = part(1, 50 * MIB, 28 * MIB, FileSystem::Ntfs, "Old System", None, "Primary");
    sys_res.active = true;
    let mut e = part(51, 300 * GIB, 212 * GIB, FileSystem::Ntfs, "Media", Some('E'), "Primary");
    e.kind = PartKind::Primary;
    let mut f = part(51 + 300 * 1024, 200 * GIB, 17 * GIB, FileSystem::Ntfs, "Backup", Some('F'), "Logical");
    f.kind = PartKind::Logical;
    let disk2 = Disk {
        number: 2,
        model: "SATA HDD 1TB".to_string(),
        size: 953_869 * MIB,
        style: PartitionStyle::Mbr,
        removable: false,
        partitions: vec![sys_res, e, f],
    };

    let g = part(1, 14_900 * MIB, 3 * GIB, FileSystem::Fat32, "USB", Some('G'), "Primary");
    let disk3 = Disk {
        number: 3,
        model: "USB Flash Disk".to_string(),
        size: 14_910 * MIB,
        style: PartitionStyle::Mbr,
        removable: true,
        partitions: vec![g],
    };

    vec![disk1, disk2, disk3]
}

#[derive(Deserialize)]
struct RawDisk {
    n: usize,
    m: Option<String>,
    s: u64,
    st: Option<String>,
    b: Option<String>,
}

#[derive(Deserialize)]
struct RawPart {
    d: usize,
    o: u64,
    s: u64,
    l: Option<String>,
    t: Option<String>,
    mbr: Option<u32>,
    act: Option<bool>,
    boot: Option<bool>,
    sys: Option<bool>,
    hid: Option<bool>,
    fs: Option<String>,
    lb: Option<String>,
    free: Option<u64>,
}

#[derive(Deserialize)]
struct RawLayout {
    disks: OneOrMany<RawDisk>,
    parts: Option<OneOrMany<RawPart>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany<T> {
    Many(Vec<T>),
    One(T),
}

impl<T> OneOrMany<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            OneOrMany::Many(v) => v,
            OneOrMany::One(v) => vec![v],
        }
    }
}

const READ_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue';
$d = Get-Disk | % { [pscustomobject]@{n=[int]$_.Number; m="$($_.FriendlyName)"; s=[uint64]$_.Size; st="$($_.PartitionStyle)"; b="$($_.BusType)"} };
$p = Get-Partition | % { $v=$null; try { $v = $_ | Get-Volume -ErrorAction Stop } catch {};
 [pscustomobject]@{d=[int]$_.DiskNumber; o=[uint64]$_.Offset; s=[uint64]$_.Size; l="$($_.DriveLetter)".Trim(); t="$($_.Type)"; mbr=$_.MbrType; act=$_.IsActive; boot=$_.IsBoot; sys=$_.IsSystem; hid=$_.IsHidden; fs="$($v.FileSystem)"; lb="$($v.FileSystemLabel)"; free=$v.SizeRemaining} };
[pscustomobject]@{disks=@($d); parts=@($p)} | ConvertTo-Json -Compress -Depth 4"#;

/// Reads the real disk layout through Windows' own storage commands. Read-only.
pub fn read_real_disks() -> Result<Vec<Disk>, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", READ_SCRIPT])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("could not start PowerShell: {e}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        parse_layout(text.trim())
    }
    #[cfg(not(windows))]
    {
        Err("reading disks is only supported on Windows".to_string())
    }
}

fn parse_layout(json: &str) -> Result<Vec<Disk>, String> {
    let raw: RawLayout = serde_json::from_str(json).map_err(|e| format!("unexpected answer: {e}"))?;
    let mut disks: Vec<Disk> = raw
        .disks
        .into_vec()
        .into_iter()
        .map(|d| Disk {
            // Windows counts disks from 0; the disk list counts from 1.
            number: d.n + 1,
            model: d.m.unwrap_or_default().trim().to_string(),
            size: d.s,
            style: if d.st.as_deref() == Some("MBR") { PartitionStyle::Mbr } else { PartitionStyle::Gpt },
            removable: matches!(d.b.as_deref(), Some("USB") | Some("SD") | Some("MMC")),
            partitions: Vec::new(),
        })
        .collect();
    disks.sort_by_key(|d| d.number);

    for p in raw.parts.map(|p| p.into_vec()).unwrap_or_default() {
        let Some(disk) = disks.iter_mut().find(|d| d.number == p.d + 1) else { continue };
        let kind_text = p.t.unwrap_or_default();
        let is_extended_container = kind_text == "Extended";
        if is_extended_container {
            continue;
        }
        let fs = FileSystem::parse(p.fs.as_deref().unwrap_or(""));
        let used = match p.free {
            Some(free) if fs != FileSystem::Other => p.s.saturating_sub(free),
            _ => p.s,
        };
        let type_name = match kind_text.as_str() {
            "System" => "EFI System partition".to_string(),
            "Reserved" => "Reserved Partition".to_string(),
            "Recovery" => "Recovery Partition".to_string(),
            "Basic" | "IFS" | "FAT32" | "Huge" => {
                if disk.style == PartitionStyle::Gpt { "Data Partition".to_string() } else { "Primary".to_string() }
            }
            "Logical" => "Logical".to_string(),
            other => other.to_string(),
        };
        let fs = if fs == FileSystem::Other && kind_text == "System" { FileSystem::Fat32 } else { fs };
        disk.partitions.push(Partition {
            start: p.o,
            size: p.s,
            used,
            fs,
            label: p.lb.unwrap_or_default(),
            letter: p.l.and_then(|l| l.chars().next()).filter(|c| c.is_ascii_alphabetic()),
            kind: if kind_text == "Logical" { PartKind::Logical } else { PartKind::Primary },
            active: p.act.unwrap_or(false),
            boot: p.boot.unwrap_or(false),
            system: p.sys.unwrap_or(false),
            hidden: p.hid.unwrap_or(false),
            cluster: fs.default_cluster(p.s),
            serial: pseudo_serial(p.o ^ p.s ^ p.d as u64),
            type_name: if p.mbr.is_some() && type_name.is_empty() { "Primary".to_string() } else { type_name },
        });
    }
    for disk in &mut disks {
        disk.sort();
    }
    if disks.is_empty() {
        return Err("no disks were reported".to_string());
    }
    Ok(disks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_text_drops_trailing_zeros() {
        assert_eq!(size_text(100 * MIB), "100 MB");
        assert_eq!(size_text(1536 * MIB), "1.50 GB");
        assert_eq!(size_text(500), "500 B");
    }

    #[test]
    fn small_partitions_offer_fewer_file_systems() {
        let tiny = FileSystem::choices_for_size(5 * MIB);
        assert!(!tiny.contains(&FileSystem::Fat32));
        assert!(tiny.contains(&FileSystem::Ntfs));
        let big = FileSystem::choices_for_size(64 * GIB);
        assert!(big.contains(&FileSystem::ExFat));
        assert!(!big.contains(&FileSystem::Fat16));
    }

    #[test]
    #[ignore = "reads this computer's disks"]
    fn reads_real_disks() {
        let disks = read_real_disks().expect("disk layout");
        for d in &disks {
            println!("Disk {} {} {} {} parts", d.number, d.style.name(), size_text(d.size), d.partitions.len());
            for p in &d.partitions {
                println!("  {} {} {} used {}", p.display_name(), p.fs.name(), size_text(p.size), size_text(p.used));
            }
        }
        assert!(!disks.is_empty());
    }

    #[test]
    fn ntfs_cluster_range_follows_volume_size() {
        assert_eq!(ntfs_cluster_range(100 * GIB), (512, 2 * MIB as u32));
        let (_, max_small) = ntfs_cluster_range(100 * MIB);
        assert!(100 * MIB / max_small as u64 > 0x7FF);
        assert_eq!(ntfs_cluster_range(4 * TIB).0, 2048);
    }

    #[test]
    fn segments_include_gaps() {
        let disks = sample_disks();
        let segs = disks[0].segments();
        assert!(segs.iter().any(|s| s.part.is_none()));
        let total: u64 = segs.iter().map(|s| s.size).sum();
        assert!(total <= disks[0].size);
    }
}
