//! Every operation edits the on-screen layout only; the caller keeps a snapshot for Undo.

use crate::model::*;

pub type OpResult = Result<String, String>;

fn disk_part<'a>(disks: &'a mut [Disk], disk: usize, part: usize) -> Result<&'a mut Partition, String> {
    disks
        .get_mut(disk)
        .and_then(|d| d.partitions.get_mut(part))
        .ok_or_else(|| "That partition no longer exists.".to_string())
}

fn name_of(disks: &[Disk], disk: usize, part: usize) -> String {
    let d = &disks[disk];
    format!("Disk {} Partition {}", d.number, part + 1)
}

pub struct CreateSpec {
    pub start: u64,
    pub size: u64,
    pub fs: FileSystem,
    pub label: String,
    pub letter: Option<char>,
    pub kind: PartKind,
    pub cluster: u32,
}

pub fn can_create_kind(disk: &Disk) -> (bool, bool) {
    match disk.style {
        PartitionStyle::Gpt => (disk.partitions.len() < 128, false),
        PartitionStyle::Mbr => {
            let primaries = disk.primary_count();
            let slots_used = primaries + usize::from(disk.has_logical());
            (slots_used < 4, primaries < 4 || disk.has_logical())
        }
    }
}

pub fn create(disks: &mut [Disk], disk: usize, spec: CreateSpec) -> OpResult {
    let d = disks.get_mut(disk).ok_or("No such disk.")?;
    let start = align_up(spec.start);
    let size = align_down(spec.size.min(d.last_usable().saturating_sub(start)));
    if size < MIB {
        return Err("The new partition size is too small. Please specify a larger size and try again.".into());
    }
    let overlaps = d.partitions.iter().any(|p| start < p.end() && p.start < start + size);
    if overlaps || start + size > d.last_usable() {
        return Err("The chosen space overlaps another partition.".into());
    }
    let mut part = Partition::new_data(start, size, spec.fs, spec.kind);
    part.label = spec.label;
    part.letter = if spec.fs.has_letter() { spec.letter } else { None };
    if spec.cluster != 0 {
        part.cluster = spec.cluster;
    }
    if d.style == PartitionStyle::Mbr {
        part.type_name = match spec.kind {
            PartKind::Primary => "Primary".into(),
            PartKind::Logical => "Logical".into(),
        };
    }
    d.partitions.push(part);
    d.sort();
    Ok(format!("Create Partition on Disk {} ({})", d.number, size_text(size)))
}

pub fn delete(disks: &mut [Disk], disk: usize, part: usize) -> OpResult {
    let name = name_of(disks, disk, part);
    let d = &mut disks[disk];
    if part >= d.partitions.len() {
        return Err("That partition no longer exists.".into());
    }
    d.partitions.remove(part);
    Ok(format!("Delete Partition: {name}"))
}

pub fn format(disks: &mut [Disk], disk: usize, part: usize, fs: FileSystem, label: String, cluster: u32) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.fs = fs;
    p.label = label;
    p.used = fs.fresh_used(p.size);
    p.cluster = if cluster == 0 { fs.default_cluster(p.size) } else { cluster };
    if !fs.has_letter() {
        p.letter = None;
    }
    Ok(format!("Format Partition: {name} as {}", fs.name()))
}

pub fn move_resize(disks: &mut [Disk], disk: usize, part: usize, new_start: u64, new_size: u64) -> OpResult {
    let name = name_of(disks, disk, part);
    let d = &mut disks[disk];
    let lower = if part == 0 { d.first_usable() } else { d.partitions[part - 1].end() };
    let upper = d.partitions.get(part + 1).map(|p| p.start).unwrap_or(d.last_usable());
    let start = align_up(new_start).max(lower);
    let size = align_down(new_size);
    let p = &d.partitions[part];
    if size < p.used {
        return Err("Not enough free space. Please reserve more free space for the partition.".into());
    }
    if start + size > upper {
        return Err("The partition does not fit in the space around it.".into());
    }
    let moved = start != p.start;
    let resized = size != p.size;
    let grew = size > p.size;
    let what = match (moved, resized) {
        (true, true) => "Move/Resize Partition",
        (true, false) => "Move Partition",
        (false, true) if grew => "Expanding partition",
        (false, true) => "Shrinking partition",
        (false, false) => return Err("Nothing changed.".into()),
    };
    let p = &mut d.partitions[part];
    p.start = start;
    p.size = size;
    Ok(format!("{what}: {name} ({})", size_text(size)))
}

/// Takes `amount` bytes from the free space of `source` (a neighbour) and gives it to `part`.
pub fn extend(disks: &mut [Disk], disk: usize, part: usize, source: usize, amount: u64) -> OpResult {
    let name = name_of(disks, disk, part);
    let d = &mut disks[disk];
    let amount = align_down(amount);
    if amount == 0 {
        return Err("Choose how much space to take.".into());
    }
    if source == part || source >= d.partitions.len() {
        return Err("Choose another partition to take space from.".into());
    }
    let available = d.partitions[source].unused().saturating_sub(MIB);
    if amount > available {
        return Err("The source partition does not have that much free space.".into());
    }
    let (gap_before, gap_after) = d.free_around(part);
    if source > part {
        // Shrink the source from its left edge, then grow into the space.
        d.partitions[source].start += amount;
        d.partitions[source].size -= amount;
        d.partitions[part].size += amount + gap_after;
    } else {
        d.partitions[source].size -= amount;
        let grown = amount + gap_before;
        d.partitions[part].start -= grown;
        d.partitions[part].size += grown;
    }
    Ok(format!("Extend Partition: {name} (+{})", size_text(amount)))
}

pub fn split(disks: &mut [Disk], disk: usize, part: usize, left_size: u64, new_letter: Option<char>) -> OpResult {
    let name = name_of(disks, disk, part);
    let d = &mut disks[disk];
    let p = d.partitions[part].clone();
    let left_size = align_down(left_size);
    if left_size < p.used || left_size + MIB > p.size {
        return Err("The new partition size is too small. Please specify a larger size and try again.".into());
    }
    let mut right = Partition::new_data(p.start + left_size, p.size - left_size, p.fs, p.kind);
    right.letter = if p.fs.has_letter() { new_letter } else { None };
    right.cluster = p.cluster;
    right.type_name = p.type_name.clone();
    d.partitions[part].size = left_size;
    d.partitions.push(right);
    d.sort();
    Ok(format!("Split Partition: {name}"))
}

pub fn merge(disks: &mut [Disk], disk: usize, keep: usize, absorb: usize) -> OpResult {
    let name = name_of(disks, disk, keep);
    let d = &mut disks[disk];
    if keep.abs_diff(absorb) != 1 {
        return Err("Only neighbouring partitions can be merged.".into());
    }
    let other = d.partitions[absorb].clone();
    let p = &mut d.partitions[keep];
    let new_start = p.start.min(other.start);
    let new_end = p.end().max(other.end());
    p.start = new_start;
    p.size = new_end - new_start;
    p.used += other.used;
    d.partitions.remove(absorb);
    Ok(format!("Merge Partition: {name}"))
}

pub fn copy(disks: &mut [Disk], src: (usize, usize), dst_disk: usize, dst_start: u64, size: u64) -> OpResult {
    let source = disks[src.0].partitions[src.1].clone();
    let name = name_of(disks, src.0, src.1);
    let size = align_down(size);
    if size < source.used + MIB {
        return Err("The destination space is smaller than the data on the partition.".into());
    }
    let free = free_letters(disks).first().copied();
    let d = &mut disks[dst_disk];
    let start = align_up(dst_start);
    if start + size > d.last_usable() || d.partitions.iter().any(|p| start < p.end() && p.start < start + size) {
        return Err("The destination space is not free.".into());
    }
    let mut copy = source.clone();
    copy.start = start;
    copy.size = size;
    copy.letter = if source.fs.has_letter() { free } else { None };
    copy.active = false;
    copy.boot = false;
    copy.system = false;
    copy.serial = pseudo_serial(start ^ size ^ 0xC0);
    if d.style == PartitionStyle::Gpt {
        copy.kind = PartKind::Primary;
    }
    d.partitions.push(copy);
    d.sort();
    Ok(format!("Copy Partition: {name} to Disk {}", d.number))
}

pub fn set_label(disks: &mut [Disk], disk: usize, part: usize, label: String) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    if let Some(max) = p.fs.label_max() {
        if label.chars().count() > max {
            return Err(format!("A {} label can have at most {max} characters.", p.fs.name()));
        }
    }
    p.label = label;
    Ok(format!("Change Partition Label: {name}"))
}

pub fn set_letter(disks: &mut [Disk], disk: usize, part: usize, letter: Option<char>) -> OpResult {
    let name = name_of(disks, disk, part);
    if let Some(l) = letter {
        if used_letters(disks).contains(&l) {
            return Err(format!("{l}: is already in use."));
        }
    }
    let p = disk_part(disks, disk, part)?;
    p.letter = letter;
    Ok(format!("Change Drive Letter: {name}"))
}

pub fn set_cluster(disks: &mut [Disk], disk: usize, part: usize, cluster: u32) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.cluster = if cluster == 0 { p.fs.default_cluster(p.size) } else { cluster };
    Ok(format!("Change Cluster Size: {name} to {}", cluster_text(p.cluster)))
}

pub fn set_hidden(disks: &mut [Disk], disk: usize, part: usize, hidden: bool) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.hidden = hidden;
    if hidden {
        p.letter = None;
    }
    Ok(format!("{} Partition: {name}", if hidden { "Hide" } else { "Unhide" }))
}

pub fn set_active(disks: &mut [Disk], disk: usize, part: usize, active: bool) -> OpResult {
    let name = name_of(disks, disk, part);
    if active {
        for p in &mut disks[disk].partitions {
            p.active = false;
        }
    }
    let p = disk_part(disks, disk, part)?;
    p.active = active;
    Ok(format!("Set Partition as {}: {name}", if active { "Active" } else { "Inactive" }))
}

pub fn set_kind(disks: &mut [Disk], disk: usize, part: usize, kind: PartKind) -> OpResult {
    let name = name_of(disks, disk, part);
    if kind == PartKind::Primary && disks[disk].primary_count() >= 4 - usize::from(disks[disk].has_logical()) {
        return Err("An MBR disk can hold at most 4 primary partitions.".into());
    }
    let p = disk_part(disks, disk, part)?;
    p.kind = kind;
    p.type_name = match kind {
        PartKind::Primary => "Primary".into(),
        PartKind::Logical => "Logical".into(),
    };
    if kind == PartKind::Logical {
        p.active = false;
    }
    Ok(format!("Set Partition as {}: {name}", if kind == PartKind::Primary { "Primary" } else { "Logical" }))
}

pub fn set_serial(disks: &mut [Disk], disk: usize, part: usize, serial: u32) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.serial = serial;
    Ok(format!("Change Partition Serial Number: {name}"))
}

pub fn set_type_id(disks: &mut [Disk], disk: usize, part: usize, type_name: String) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.type_name = type_name;
    Ok(format!("Change Partition Type ID: {name}"))
}

pub fn align(disks: &mut [Disk], disk: usize, part: usize) -> OpResult {
    let name = name_of(disks, disk, part);
    let d = &mut disks[disk];
    let p = &d.partitions[part];
    let aligned = align_up(p.start);
    if aligned == p.start {
        return Err("This partition is already aligned.".into());
    }
    let upper = d.partitions.get(part + 1).map(|q| q.start).unwrap_or(d.last_usable());
    let p = &mut d.partitions[part];
    if aligned + p.size > upper {
        p.size = align_down(upper - aligned);
    }
    p.start = aligned;
    Ok(format!("Align Partition: {name}"))
}

pub fn convert_fs(disks: &mut [Disk], disk: usize, part: usize, to: FileSystem) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    if to == FileSystem::Fat32 && p.size > 2 * TIB {
        return Err("The FAT32 file system cannot be used for the specified partition.".into());
    }
    let from = p.fs;
    p.fs = to;
    p.cluster = to.default_cluster(p.size);
    Ok(format!("Convert {} to {}: {name}", from.name(), to.name()))
}

pub fn wipe_partition(disks: &mut [Disk], disk: usize, part: usize, method: &str) -> OpResult {
    let name = name_of(disks, disk, part);
    let p = disk_part(disks, disk, part)?;
    p.fs = FileSystem::Unformatted;
    p.used = 0;
    p.label.clear();
    p.letter = None;
    Ok(format!("Wipe Partition: {name} ({method})"))
}

pub fn delete_all(disks: &mut [Disk], disk: usize) -> OpResult {
    let d = &mut disks[disk];
    if d.partitions.is_empty() {
        return Err("This disk has no partitions.".into());
    }
    d.partitions.clear();
    Ok(format!("Delete All Partitions: Disk {}", d.number))
}

pub fn wipe_disk(disks: &mut [Disk], disk: usize, method: &str) -> OpResult {
    let d = &mut disks[disk];
    d.partitions.clear();
    Ok(format!("Wipe Disk: Disk {} ({method})", d.number))
}

pub fn convert_style(disks: &mut [Disk], disk: usize, to: PartitionStyle) -> OpResult {
    let d = &mut disks[disk];
    if d.style == to {
        return Err(format!("This disk is already {}.", to.name()));
    }
    if to == PartitionStyle::Mbr {
        if d.partitions.len() > 4 {
            return Err("An MBR disk holds at most 4 primary partitions; delete some first.".into());
        }
        if d.partitions.iter().any(|p| p.end() > 2 * TIB) {
            return Err("MBR cannot address space beyond 2 TB.".into());
        }
    }
    for p in &mut d.partitions {
        p.kind = PartKind::Primary;
        if to == PartitionStyle::Gpt {
            p.active = false;
        }
    }
    d.style = to;
    Ok(format!("Convert Disk {} to {}", d.number, to.name()))
}

pub fn initialize(disks: &mut [Disk], disk: usize, to: PartitionStyle) -> OpResult {
    let d = &mut disks[disk];
    if !d.partitions.is_empty() {
        return Err("Only an empty disk can be initialized.".into());
    }
    d.style = to;
    Ok(format!("Initialize Disk {} to {}", d.number, to.name()))
}

pub fn align_all(disks: &mut [Disk], disk: usize) -> OpResult {
    let count = disks[disk].partitions.len();
    let mut changed = 0;
    for index in 0..count {
        if align(disks, disk, index).is_ok() {
            changed += 1;
        }
    }
    if changed == 0 {
        return Err("All partitions are already aligned.".into());
    }
    Ok(format!("Align All Partitions: Disk {} ({changed} moved)", disks[disk].number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Vec<Disk> {
        sample_disks()
    }

    fn gap(disks: &[Disk], disk: usize) -> Segment {
        disks[disk].segments().into_iter().find(|s| s.part.is_none()).expect("sample disk has free space")
    }

    #[test]
    fn create_fills_free_space_aligned() {
        let mut disks = layout();
        let free = gap(&disks, 0);
        let before = disks[0].partitions.len();
        let spec = CreateSpec {
            start: free.start,
            size: free.size,
            fs: FileSystem::Ntfs,
            label: "New".into(),
            letter: Some('K'),
            kind: PartKind::Primary,
            cluster: 0,
        };
        create(&mut disks, 0, spec).unwrap();
        assert_eq!(disks[0].partitions.len(), before + 1);
        assert!(disks[0].partitions.iter().all(|p| p.start % ALIGNMENT == 0));
        assert!(disks[0].segments().iter().all(|s| s.part.is_some()));
    }

    #[test]
    fn resize_refuses_smaller_than_used() {
        let mut disks = layout();
        let used = disks[0].partitions[2].used;
        let start = disks[0].partitions[2].start;
        assert!(move_resize(&mut disks, 0, 2, start, used / 2).is_err());
        assert!(move_resize(&mut disks, 0, 2, start, used + 10 * GIB).is_ok());
    }

    #[test]
    fn split_then_merge_restores_size() {
        let mut disks = layout();
        let original = disks[0].partitions[4].size;
        split(&mut disks, 0, 4, 100 * GIB, Some('K')).unwrap();
        assert_eq!(disks[0].partitions[4].size + disks[0].partitions[5].size, original);
        merge(&mut disks, 0, 4, 5).unwrap();
        assert_eq!(disks[0].partitions[4].size, original);
    }

    #[test]
    fn extend_takes_space_from_neighbour() {
        let mut disks = layout();
        let total_before = disks[1].partitions[1].size + disks[1].partitions[2].size;
        extend(&mut disks, 1, 1, 2, 50 * GIB).unwrap();
        assert_eq!(disks[1].partitions[1].size + disks[1].partitions[2].size, total_before);
        assert_eq!(disks[1].partitions[1].end(), disks[1].partitions[2].start);
        assert!(extend(&mut disks, 1, 1, 2, 10_000 * GIB).is_err());
    }

    #[test]
    fn gpt_to_mbr_needs_four_or_fewer_partitions() {
        let mut disks = layout();
        assert!(convert_style(&mut disks, 0, PartitionStyle::Mbr).is_err());
        assert!(convert_style(&mut disks, 2, PartitionStyle::Gpt).is_ok());
    }

    #[test]
    fn label_length_follows_file_system() {
        let mut disks = layout();
        assert!(set_label(&mut disks, 2, 0, "TWELVECHARSX".into()).is_err());
        assert!(set_label(&mut disks, 2, 0, "ELEVENCHARS".into()).is_ok());
    }
}

pub fn copy_disk(disks: &mut [Disk], src: usize, dst: usize, fit_whole: bool) -> OpResult {
    if src == dst {
        return Err("Choose a different destination disk.".into());
    }
    let source = disks[src].clone();
    let target_size = disks[dst].size;
    let needed: u64 = source.partitions.last().map(|p| p.end()).unwrap_or(MIB);
    let scale = if fit_whole || needed > target_size {
        (target_size.saturating_sub(2 * MIB)) as f64 / (source.last_usable() - source.first_usable()) as f64
    } else {
        1.0
    };
    let mut partitions = Vec::new();
    for p in &source.partitions {
        let mut copy = p.clone();
        if scale != 1.0 {
            copy.start = align_up(MIB + ((p.start - MIB) as f64 * scale) as u64);
            copy.size = align_down((p.size as f64 * scale) as u64).max(p.used + MIB);
        }
        copy.letter = None;
        partitions.push(copy);
    }
    for pair in 1..partitions.len() {
        let prev_end = partitions[pair - 1].end();
        if partitions[pair].start < prev_end {
            partitions[pair].start = align_up(prev_end);
        }
    }
    if partitions.last().map(|p| p.end() > target_size).unwrap_or(false) {
        return Err("The destination disk is too small for the data on the source disk.".into());
    }
    let d = &mut disks[dst];
    d.style = source.style;
    d.partitions = partitions;
    Ok(format!("Copy Disk {} to Disk {}", source.number, d.number))
}
