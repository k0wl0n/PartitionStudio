//! Real Disk Mode: turns a queued change (the layout before and after it) into Windows storage
//! commands. Only a small, well-understood set of changes is allowed; everything else stays
//! simulation-only. System, boot, EFI, reserved and recovery partitions are never touched.

use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum RealStep {
    Delete { disk: usize, offset: u64 },
    Resize { disk: usize, offset: u64, size: u64 },
    Create { disk: usize, offset: u64, size: u64, fs: FileSystem, label: String, letter: Option<char> },
    Format { disk: usize, offset: u64, fs: FileSystem, label: String, cluster: Option<u32> },
    Label { disk: usize, offset: u64, label: String },
    Letter { disk: usize, offset: u64, old: Option<char>, new: Option<char> },
    Hidden { disk: usize, offset: u64, hidden: bool },
    Active { disk: usize, offset: u64, active: bool },
    Style { disk: usize, style: PartitionStyle, initialize: bool },
    /// Makes a new partition of the same size at the destination and copies the source into it
    /// block by block (see `copy_part`). The source is only read.
    Copy { src_disk: usize, src_offset: u64, size: u64, fs: FileSystem, dst_disk: usize, dst_offset: u64, gpt: bool },
}

fn is_protected(p: &Partition) -> bool {
    let kind = p.type_name.to_ascii_lowercase();
    p.system || p.boot || kind.contains("efi") || kind.contains("reserved") || kind.contains("recovery")
}

/// Windows' own disk number (the list shows it counting from 1).
fn windows_number(disk: &Disk) -> usize {
    disk.number.saturating_sub(1)
}

fn real_fs(fs: FileSystem) -> Result<Option<&'static str>, String> {
    match fs {
        FileSystem::Ntfs => Ok(Some("NTFS")),
        FileSystem::Fat32 => Ok(Some("FAT32")),
        FileSystem::ExFat => Ok(Some("exFAT")),
        FileSystem::Fat16 => Ok(Some("FAT")),
        FileSystem::Unformatted => Ok(None),
        other => Err(format!("Windows cannot create {} file systems.", other.name())),
    }
}

/// Plans the real commands for one queued change, or says why it stays simulation-only.
pub fn plan(description: &str, before: &[Disk], after: &[Disk]) -> Result<Vec<RealStep>, String> {
    let kind = OpKind::from_description(description)?;
    if kind == OpKind::Copy {
        return plan_copy(before, after);
    }
    let mut steps = Vec::new();
    for (b, a) in before.iter().zip(after.iter()) {
        plan_disk(kind, b, a, &mut steps)?;
    }
    if steps.is_empty() {
        return Err("Nothing to do on the real disk.".into());
    }
    Ok(steps)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum OpKind {
    Create,
    Delete,
    DeleteAll,
    Format,
    Resize,
    Split,
    Properties,
    DiskStyle,
    Copy,
}

impl OpKind {
    fn from_description(text: &str) -> Result<OpKind, String> {
        let starts = |p: &str| text.starts_with(p);
        Ok(if starts("Create Partition") {
            OpKind::Create
        } else if starts("Delete All Partitions") {
            OpKind::DeleteAll
        } else if starts("Delete Partition") {
            OpKind::Delete
        } else if starts("Format Partition") {
            OpKind::Format
        } else if starts("Expanding partition") || starts("Shrinking partition") {
            OpKind::Resize
        } else if starts("Copy Partition:") {
            OpKind::Copy
        } else if starts("Split Partition") {
            OpKind::Split
        } else if starts("Change Partition Label")
            || starts("Change Drive Letter")
            || starts("Hide Partition")
            || starts("Unhide Partition")
            || starts("Set Partition as Active")
            || starts("Set Partition as Inactive")
        {
            OpKind::Properties
        } else if starts("Initialize Disk") || (starts("Convert Disk") && !text.contains("FAT")) {
            OpKind::DiskStyle
        } else {
            return Err("This change works in practice only; it is not available on real disks yet.".into());
        })
    }
}

fn plan_disk(kind: OpKind, b: &Disk, a: &Disk, steps: &mut Vec<RealStep>) -> Result<(), String> {
    let disk = windows_number(b);
    let deleted: Vec<&Partition> = b.partitions.iter().filter(|p| !a.partitions.iter().any(|q| q.start == p.start)).collect();
    let created: Vec<&Partition> = a.partitions.iter().filter(|p| !b.partitions.iter().any(|q| q.start == p.start)).collect();
    let matched: Vec<(&Partition, &Partition)> = b
        .partitions
        .iter()
        .filter_map(|p| a.partitions.iter().find(|q| q.start == p.start).map(|q| (p, q)))
        .filter(|(p, q)| differs(p, q))
        .collect();

    if b.style != a.style {
        if kind != OpKind::DiskStyle || !b.partitions.is_empty() {
            return Err("Converting a disk that holds partitions is practice-only.".into());
        }
        steps.push(RealStep::Style { disk, style: a.style, initialize: b.partitions.is_empty() && kind == OpKind::DiskStyle });
    }
    if deleted.is_empty() && created.is_empty() && matched.is_empty() {
        return Ok(());
    }
    for p in deleted.iter().copied().chain(matched.iter().map(|(p, _)| *p)) {
        if is_protected(p) {
            return Err(format!("{} is a system partition and is protected in Real Disk Mode.", p.display_name()));
        }
    }

    let counts = (deleted.len(), created.len(), matched.len());
    let shape_ok = match kind {
        OpKind::Create => counts == (0, 1, 0),
        OpKind::Delete => counts == (1, 0, 0),
        OpKind::DeleteAll => counts.1 == 0 && counts.2 == 0,
        OpKind::Format | OpKind::Resize | OpKind::Properties => counts == (0, 0, 1),
        OpKind::Split => counts == (0, 1, 1),
        OpKind::DiskStyle | OpKind::Copy => false,
    };
    if !shape_ok {
        return Err("This change can't be done safely on a real disk.".into());
    }

    for p in &deleted {
        steps.push(RealStep::Delete { disk, offset: p.start });
    }
    for (old, new) in &matched {
        plan_matched(kind, disk, old, new, steps)?;
    }
    for p in &created {
        if b.style == PartitionStyle::Mbr && p.kind == PartKind::Logical {
            return Err("Logical partitions are practice-only in Real Disk Mode.".into());
        }
        real_fs(p.fs)?;
        steps.push(RealStep::Create { disk, offset: p.start, size: p.size, fs: p.fs, label: p.label.clone(), letter: p.letter });
    }
    Ok(())
}

/// A copy adds exactly one partition and changes nothing else. The source is the one partition
/// in the old layout that the copy was cloned from (same file system, label, type and used space).
fn plan_copy(before: &[Disk], after: &[Disk]) -> Result<Vec<RealStep>, String> {
    let mut created = Vec::new();
    for (b, a) in before.iter().zip(after.iter()) {
        let kept = b.partitions.iter().all(|p| a.partitions.iter().any(|q| q.start == p.start && !differs(p, q)));
        if !kept || b.style != a.style {
            return Err("This change can't be done safely on a real disk.".into());
        }
        created.extend(a.partitions.iter().filter(|q| !b.partitions.iter().any(|p| p.start == q.start)).map(|q| (a, q)));
    }
    let [(dst_disk, copy)] = created.as_slice() else {
        return Err("This change can't be done safely on a real disk.".into());
    };
    let sources: Vec<(&Disk, &Partition)> = before
        .iter()
        .flat_map(|d| d.partitions.iter().map(move |p| (d, p)))
        .filter(|(_, p)| p.fs == copy.fs && p.label == copy.label && p.used == copy.used && p.type_name == copy.type_name)
        .collect();
    let [(src_disk, source)] = sources.as_slice() else {
        return Err("The partition to copy could not be told apart from another one; copy it in practice only.".into());
    };
    if real_fs(source.fs)?.is_none() {
        return Err("Only NTFS, FAT32, exFAT and FAT partitions can be copied on a real disk.".into());
    }
    if copy.size != source.size {
        return Err(format!(
            "On a real disk the copy must be exactly as large as the partition ({}). Choose unallocated space at least that large.",
            size_text(source.size)
        ));
    }
    if dst_disk.style == PartitionStyle::Mbr && copy.kind == PartKind::Logical {
        return Err("Logical partitions are practice-only in Real Disk Mode.".into());
    }
    let dst = windows_number(dst_disk);
    let mut steps = vec![RealStep::Copy {
        src_disk: windows_number(src_disk),
        src_offset: source.start,
        size: source.size,
        fs: source.fs,
        dst_disk: dst,
        dst_offset: copy.start,
        gpt: dst_disk.style == PartitionStyle::Gpt,
    }];
    if copy.letter.is_some() {
        steps.push(RealStep::Letter { disk: dst, offset: copy.start, old: None, new: copy.letter });
    }
    Ok(steps)
}

fn differs(p: &Partition, q: &Partition) -> bool {
    p.size != q.size
        || p.fs != q.fs
        || p.label != q.label
        || p.letter != q.letter
        || p.hidden != q.hidden
        || p.active != q.active
        || p.used != q.used
        || p.cluster != q.cluster
        || p.kind != q.kind
        || p.serial != q.serial
        || p.type_name != q.type_name
}

fn plan_matched(kind: OpKind, disk: usize, old: &Partition, new: &Partition, steps: &mut Vec<RealStep>) -> Result<(), String> {
    let offset = old.start;
    match kind {
        OpKind::Resize | OpKind::Split => {
            steps.push(RealStep::Resize { disk, offset, size: new.size });
        }
        OpKind::Format => {
            real_fs(new.fs)?;
            let cluster = (new.cluster != new.fs.default_cluster(new.size)).then_some(new.cluster);
            steps.push(RealStep::Format { disk, offset, fs: new.fs, label: new.label.clone(), cluster });
        }
        OpKind::Properties => {
            if old.label != new.label {
                steps.push(RealStep::Label { disk, offset, label: new.label.clone() });
            }
            if old.hidden != new.hidden {
                steps.push(RealStep::Hidden { disk, offset, hidden: new.hidden });
            }
            if old.letter != new.letter {
                steps.push(RealStep::Letter { disk, offset, old: old.letter, new: new.letter });
            }
            if old.active != new.active {
                steps.push(RealStep::Active { disk, offset, active: new.active });
            }
        }
        _ => return Err("This change can't be done safely on a real disk.".into()),
    }
    Ok(())
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn find(disk: usize, offset: u64) -> String {
    format!(
        "$p = Get-Partition -DiskNumber {disk} | Where-Object {{ $_.Offset -eq {offset} }}; if (-not $p) {{ throw 'The partition was not found on disk {disk}.' }}; "
    )
}

/// The PowerShell script that performs one step.
pub fn script(step: &RealStep) -> String {
    let body = match step {
        RealStep::Delete { disk, offset } => format!("{}$p | Remove-Partition -Confirm:$false", find(*disk, *offset)),
        RealStep::Resize { disk, offset, size } => format!("{}$p | Resize-Partition -Size {size}", find(*disk, *offset)),
        RealStep::Create { disk, offset, size, fs, label, letter } => {
            let letter_arg = match letter {
                Some(l) => format!("-DriveLetter {l}"),
                None => "-AssignDriveLetter:$false".to_string(),
            };
            let mut s = format!("$p = New-Partition -DiskNumber {disk} -Offset {offset} -Size {size} {letter_arg}");
            if let Ok(Some(name)) = real_fs(*fs) {
                s.push_str(&format!("; $p | Format-Volume -FileSystem {name} -NewFileSystemLabel {} -Confirm:$false -Force | Out-Null", quote(label)));
            }
            s
        }
        RealStep::Format { disk, offset, fs, label, cluster } => {
            let name = real_fs(*fs).ok().flatten().unwrap_or("NTFS");
            let unit = cluster.map(|c| format!(" -AllocationUnitSize {c}")).unwrap_or_default();
            format!(
                "{}$p | Format-Volume -FileSystem {name} -NewFileSystemLabel {}{unit} -Confirm:$false -Force | Out-Null",
                find(*disk, *offset),
                quote(label)
            )
        }
        RealStep::Label { disk, offset, label } => {
            format!("{}$p | Get-Volume | Set-Volume -NewFileSystemLabel {}", find(*disk, *offset), quote(label))
        }
        RealStep::Letter { disk, offset, old, new } => match (old, new) {
            (_, Some(l)) => format!("{}$p | Set-Partition -NewDriveLetter {l}", find(*disk, *offset)),
            (Some(o), None) => format!("{}$p | Remove-PartitionAccessPath -AccessPath '{o}:\\'", find(*disk, *offset)),
            (None, None) => String::new(),
        },
        RealStep::Hidden { disk, offset, hidden } => {
            format!("{}$p | Set-Partition -IsHidden ${hidden}", find(*disk, *offset))
        }
        RealStep::Active { disk, offset, active } => {
            format!("{}$p | Set-Partition -IsActive ${active}", find(*disk, *offset))
        }
        RealStep::Copy { src_disk, src_offset, dst_disk, dst_offset, .. } => {
            format!("# Copy the partition at offset {src_offset} on disk {src_disk} to offset {dst_offset} on disk {dst_disk}")
        }
        RealStep::Style { disk, style, initialize } => {
            let name = style.name();
            if *initialize {
                format!("$d = Get-Disk -Number {disk}; if ($d.PartitionStyle -eq 'RAW') {{ Initialize-Disk -Number {disk} -PartitionStyle {name} }} else {{ Set-Disk -Number {disk} -PartitionStyle {name} }}")
            } else {
                format!("Set-Disk -Number {disk} -PartitionStyle {name}")
            }
        }
    };
    format!("$ErrorActionPreference = 'Stop'; {body}")
}

/// Runs one step. Only called after the person unlocked Real Disk Mode. `progress` hears how far a
/// long step (a copy) has got, from 0 to 1, with a short note.
pub fn run(step: &RealStep, progress: &mut dyn FnMut(f32, &str)) -> Result<(), String> {
    match step {
        RealStep::Copy { src_disk, src_offset, size, fs, dst_disk, dst_offset, gpt } => crate::copy_part::run(
            &crate::copy_part::CopyJob {
                src_disk: *src_disk,
                src_offset: *src_offset,
                size: *size,
                fs: *fs,
                dst_disk: *dst_disk,
                dst_offset: *dst_offset,
                gpt: *gpt,
            },
            progress,
        ),
        _ => powershell(&script(step)).map(|_| ()),
    }
}

/// Runs a Windows PowerShell script and returns what it printed, or the first line of its error.
pub fn powershell(script: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("could not start PowerShell: {e}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            let first = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("unknown error").trim().to_string();
            Err(first)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = script;
        Err("Real Disk Mode is only available on Windows.".into())
    }
}

/// Whether this program runs with administrator rights (needed to change disks).
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn IsUserAnAdmin() -> i32;
        }
        // SAFETY: takes no arguments and only reads this process's token.
        unsafe { IsUserAnAdmin() != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Starts this program again with administrator rights (Windows asks the person first).
pub fn restart_as_admin() -> Result<(), String> {
    restart_as_admin_with(&[])
}

/// Like `restart_as_admin`, passing these arguments to the new copy.
pub fn restart_as_admin_with(args: &[&str]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut start = format!("Start-Process -FilePath {} -Verb RunAs -ErrorAction Stop", quote(&exe.display().to_string()));
        if !args.is_empty() {
            let list: Vec<String> = args.iter().map(|a| quote(a)).collect();
            start.push_str(&format!(" -ArgumentList {}", list.join(",")));
        }
        // Waits for the person's answer, so a "No" is reported instead of closing for nothing.
        let command = format!("try {{ {start} }} catch {{ exit 1 }}");
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Windows did not give administrator rights.".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Err("Only available on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;

    fn planned(op: impl FnOnce(&mut [Disk]) -> ops::OpResult) -> Result<Vec<RealStep>, String> {
        let before = sample_disks();
        let mut after = before.clone();
        let description = op(&mut after).expect("operation works in practice");
        plan(&description, &before, &after)
    }

    #[test]
    fn system_partitions_are_protected() {
        assert!(planned(|d| ops::delete(d, 0, 2)).is_err());
        assert!(planned(|d| ops::delete(d, 0, 0)).is_err());
        assert!(planned(|d| ops::delete_all(d, 0)).is_err());
    }

    #[test]
    fn delete_and_label_become_commands() {
        let steps = planned(|d| ops::delete(d, 0, 4)).unwrap();
        assert!(matches!(steps[0], RealStep::Delete { disk: 0, .. }));
        assert!(script(&steps[0]).contains("Remove-Partition"));
        let steps = planned(|d| ops::set_label(d, 0, 4, "Pa'rt".into())).unwrap();
        assert!(script(&steps[0]).contains("'Pa''rt'"));
    }

    #[test]
    fn split_resizes_then_creates() {
        let steps = planned(|d| ops::split(d, 1, 1, 250 * GIB, Some('K'))).unwrap();
        assert!(matches!(steps[0], RealStep::Resize { .. }));
        assert!(matches!(steps[1], RealStep::Create { .. }));
    }

    #[test]
    fn copy_becomes_a_block_copy_then_a_drive_letter() {
        let before = sample_disks();
        let d = &before[0].partitions[4];
        let free = before[1].partitions[2].end();
        let steps = planned(|disks| ops::copy(disks, (0, 4), 1, free, d.size)).unwrap();
        assert_eq!(
            steps[0],
            RealStep::Copy { src_disk: 0, src_offset: d.start, size: d.size, fs: FileSystem::Ntfs, dst_disk: 1, dst_offset: free, gpt: false }
        );
        assert!(matches!(steps[1], RealStep::Letter { disk: 1, old: None, new: Some(_), .. }));
    }

    #[test]
    fn a_smaller_copy_stays_practice_only() {
        let before = sample_disks();
        let free = before[1].partitions[2].end();
        let d = &before[0].partitions[4];
        let smaller = planned(|disks| ops::copy(disks, (0, 4), 1, free, d.size - GIB)).unwrap_err();
        assert!(smaller.contains("exactly as large"), "{smaller}");
    }

    #[test]
    fn risky_changes_stay_practice_only() {
        assert!(planned(|d| ops::merge(d, 1, 1, 2)).is_err());
        assert!(planned(|d| ops::extend(d, 1, 1, 2, 10 * GIB)).is_err());
        assert!(planned(|d| ops::convert_style(d, 2, PartitionStyle::Gpt)).is_err());
        let start = sample_disks()[1].partitions[1].start;
        assert!(planned(|d| ops::move_resize(d, 1, 1, start + 10 * GIB, 290 * GIB)).is_err());
    }
}
