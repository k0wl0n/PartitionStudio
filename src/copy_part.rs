//! Copy Partition on real disks. The source is only ever read: an NTFS source is read from a
//! Volume Shadow Copy snapshot (so even the Windows partition can be copied while in use), a FAT or
//! exFAT source is locked for the duration. The copy goes into a new partition made for it, and every
//! write goes through that new partition's own volume handle, after Windows has confirmed the handle
//! covers exactly the new partition, so nothing outside it can be written. Everything written is read
//! back and compared before the copy is kept; on any failure the new partition is removed again.

use crate::model::FileSystem;
use crate::real::powershell;

pub struct CopyJob {
    pub src_disk: usize,
    pub src_offset: u64,
    pub size: u64,
    pub fs: FileSystem,
    pub dst_disk: usize,
    pub dst_offset: u64,
    pub gpt: bool,
}

/// All reads and writes use whole 4 KiB blocks, which suits disks with 512-byte and 4 KiB sectors.
const BLOCK: u64 = 4096;
const CHUNK: u64 = 4 * 1024 * 1024;

pub fn run(job: &CopyJob, progress: &mut dyn FnMut(f32, &str)) -> Result<(), String> {
    if ![job.size, job.src_offset, job.dst_offset].iter().all(|n| n.is_multiple_of(BLOCK)) {
        return Err("The partition isn't aligned to 4 KiB, so it can't be copied block by block.".into());
    }
    progress(0.0, "Checking the partition…");
    let source_path = source_volume(job)?;

    let snapshot = if job.fs == FileSystem::Ntfs {
        progress(0.0, "Taking a snapshot of the partition…");
        Some(Snapshot::take(&source_path)?)
    } else {
        None
    };
    let source = match &snapshot {
        Some(s) => win::Volume::open_read(&s.device)?,
        None => {
            let volume = win::Volume::open_read(source_path.trim_end_matches('\\'))?;
            volume.lock().map_err(|_| "The partition is in use. Close the programs and windows using it, then apply again.".to_string())?;
            volume
        }
    };
    source.allow_whole_volume();
    let readable = source.length()?.min(job.size);

    progress(0.0, "Making the new partition…");
    let mut target = NewPartition::create(job)?;
    let destination = win::Volume::open_write(target.path.trim_end_matches('\\'))?;
    destination.lock()?;
    destination.dismount()?;
    destination.allow_whole_volume();
    let extent = destination.extent()?;
    if extent != (job.dst_disk as u32, job.dst_offset, job.size) || destination.length()? != job.size {
        return Err("Windows reported a different place for the new partition, so nothing was written.".into());
    }

    // Unbuffered reads and writes use whole blocks. NTFS's last sector lies outside the volume it
    // reports, and a snapshot can end short of the partition, so the last block is made on its own.
    let mut whole = readable / BLOCK * BLOCK;
    if job.fs == FileSystem::Ntfs && whole == job.size {
        whole -= BLOCK;
    }
    if whole + BLOCK < job.size {
        return Err("Windows can't read the end of the partition, so it can't be copied block by block.".into());
    }
    let ranges = match job.fs {
        FileSystem::Ntfs => source.used_ranges(whole).unwrap_or_else(|| vec![(0, whole)]),
        _ => vec![(0, whole)],
    };
    let total: u64 = ranges.iter().map(|(start, end)| end - start).sum::<u64>().max(1);
    let mut buffer = win::AlignedBuffer::new(CHUNK as usize);
    let mut written = Vec::new();
    let mut done = 0;
    for (offset, length) in chunks(&ranges) {
        let data = &mut buffer.as_mut()[..length as usize];
        source.read_at(offset, data)?;
        destination.write_at(offset, data)?;
        written.push((offset, length, hash(data)));
        done += length;
        progress(0.9 * done as f32 / total as f32, &format!("Copying… {} of {}", crate::model::size_text(done), crate::model::size_text(total)));
    }
    if whole < job.size {
        let last = last_block(&source, whole, readable, job, &mut buffer)?;
        destination.write_at(whole, last)?;
        written.push((whole, BLOCK, hash(last)));
    }
    destination.flush()?;

    let mut checked = 0;
    for (offset, length, expected) in &written {
        let data = &mut buffer.as_mut()[..*length as usize];
        destination.read_at(*offset, data)?;
        if hash(data) != *expected {
            return Err(format!("The copy didn't match the source at {}; the new partition was removed.", crate::model::size_text(*offset)));
        }
        checked += length;
        progress(0.9 + 0.1 * checked as f32 / total as f32, "Checking the copy…");
    }
    drop(destination);
    drop(source);
    target.keep = true;
    progress(1.0, "Copied.");
    Ok(())
}

/// The partition's last block: what can be read of it, then zeros. For NTFS the last sector is the
/// backup boot sector, an exact copy of the first sector, so it is written from that.
fn last_block<'a>(source: &win::Volume, whole: u64, readable: u64, job: &CopyJob, buffer: &'a mut win::AlignedBuffer) -> Result<&'a [u8], String> {
    let block = &mut buffer.as_mut()[..BLOCK as usize];
    let mut boot = [0u8; 512];
    if job.fs == FileSystem::Ntfs {
        source.read_at(0, block)?;
        boot.copy_from_slice(&block[..512]);
    }
    block.fill(0);
    let mut end = readable.min(whole + BLOCK);
    if job.fs == FileSystem::Ntfs {
        end = end.min(whole + BLOCK - 512);
    }
    if end > whole {
        source.read_at(whole, &mut block[..(end - whole) as usize])?;
    }
    if job.fs == FileSystem::Ntfs {
        block[BLOCK as usize - 512..].copy_from_slice(&boot);
    }
    Ok(block)
}

/// Splits byte ranges into pieces of at most `CHUNK` bytes.
fn chunks(ranges: &[(u64, u64)]) -> impl Iterator<Item = (u64, u64)> + '_ {
    ranges.iter().flat_map(|&(start, end)| {
        (start..end).step_by(CHUNK as usize).map(move |offset| (offset, (end - offset).min(CHUNK)))
    })
}

/// Turns an NTFS cluster bitmap into the byte ranges to copy, in whole blocks. The region after the
/// last cluster (which holds the backup boot sector) is always copied.
pub fn ranges_from_bitmap(bitmap: &[u8], clusters: u64, cluster_size: u64, length: u64) -> Vec<(u64, u64)> {
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut add = |start: u64, end: u64| {
        let start = start / BLOCK * BLOCK;
        let end = end.div_ceil(BLOCK).saturating_mul(BLOCK).min(length);
        if start >= end {
            return;
        }
        match ranges.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => ranges.push((start, end)),
        }
    };
    let mut run_start = None;
    for cluster in 0..clusters {
        let used = bitmap.get((cluster / 8) as usize).map(|b| b >> (cluster % 8) & 1 == 1).unwrap_or(true);
        match (used, run_start) {
            (true, None) => run_start = Some(cluster),
            (false, Some(first)) => {
                add(first * cluster_size, cluster * cluster_size);
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = run_start {
        add(first * cluster_size, clusters * cluster_size);
    }
    add(clusters * cluster_size, length);
    ranges
}

fn hash(data: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The source partition's volume path (`\\?\Volume{…}\`), after checking it is still where the plan
/// says and isn't encrypted with BitLocker (a block copy of it wouldn't open).
fn source_volume(job: &CopyJob) -> Result<String, String> {
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $p = Get-Partition -DiskNumber {disk} | Where-Object {{ $_.Offset -eq {offset} }}; \
         if (-not $p) {{ throw 'The partition to copy was not found.' }}; \
         if ($p.Size -ne {size}) {{ throw 'The partition to copy has changed size; read the disks again.' }}; \
         $v = $p.AccessPaths | Where-Object {{ $_ -like '\\\\?\\Volume*' }} | Select-Object -First 1; \
         if (-not $v) {{ throw 'The partition to copy has no volume Windows can read.' }}; \
         $e = try {{ Get-CimInstance -Namespace root\\cimv2\\Security\\MicrosoftVolumeEncryption -ClassName Win32_EncryptableVolume -ErrorAction Stop | Where-Object {{ $_.DeviceID -eq $v }} }} catch {{ $null }}; \
         if ($e -and $e.ConversionStatus -ne 0) {{ throw 'The partition is encrypted with BitLocker. Turn BitLocker off for it first.' }}; \
         $v",
        disk = job.src_disk,
        offset = job.src_offset,
        size = job.size,
    );
    powershell(&script)
}

/// A Volume Shadow Copy of the source, deleted again when dropped.
struct Snapshot {
    id: String,
    device: String,
}

impl Snapshot {
    fn take(volume: &str) -> Result<Snapshot, String> {
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $r = Invoke-CimMethod -ClassName Win32_ShadowCopy -MethodName Create -Arguments @{{ Volume = {}; Context = 'ClientAccessible' }}; \
             if ($r.ReturnValue -ne 0) {{ throw \"Windows couldn't take a snapshot of the partition (code $($r.ReturnValue)).\" }}; \
             $s = Get-CimInstance Win32_ShadowCopy | Where-Object {{ $_.ID -eq $r.ShadowID }}; \
             \"$($s.ID)|$($s.DeviceObject)\"",
            quote(volume)
        );
        let output = powershell(&script)?;
        let (id, device) = output.split_once('|').ok_or("Windows didn't say where the snapshot is.")?;
        Ok(Snapshot { id: id.to_string(), device: device.to_string() })
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = powershell(&format!("Get-CimInstance Win32_ShadowCopy | Where-Object {{ $_.ID -eq {} }} | Remove-CimInstance", quote(&self.id)));
    }
}

/// The partition made to hold the copy. Unless `keep` is set, dropping it removes it again, so a
/// failed copy leaves the disk as it was.
struct NewPartition {
    disk: usize,
    offset: u64,
    size: u64,
    path: String,
    keep: bool,
}

impl NewPartition {
    fn create(job: &CopyJob) -> Result<NewPartition, String> {
        let kind = if job.gpt {
            "-GptType '{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}'".to_string()
        } else {
            let mbr = match job.fs {
                FileSystem::Fat32 => "FAT32",
                FileSystem::Fat16 => "Huge",
                _ => "IFS",
            };
            format!("-MbrType {mbr}")
        };
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $p = New-Partition -DiskNumber {disk} -Offset {offset} -Size {size} -AssignDriveLetter:$false {kind}; \
             if ($p.Offset -ne {offset} -or $p.Size -ne {size}) {{ $p | Remove-Partition -Confirm:$false; throw 'Windows placed the new partition differently, so it was removed again.' }}; \
             $p = Get-Partition -DiskNumber {disk} | Where-Object {{ $_.Offset -eq {offset} }}; \
             $p.AccessPaths | Where-Object {{ $_ -like '\\\\?\\Volume*' }} | Select-Object -First 1",
            disk = job.dst_disk,
            offset = job.dst_offset,
            size = job.size,
        );
        let mut made = NewPartition { disk: job.dst_disk, offset: job.dst_offset, size: job.size, path: String::new(), keep: false };
        match powershell(&script) {
            Ok(path) if path.starts_with("\\\\?\\Volume") => {
                made.path = path;
                Ok(made)
            }
            Ok(_) => Err("Windows gave the new partition no volume to write to; it was removed again.".into()),
            Err(error) => {
                made.keep = true; // New-Partition failed, or removed its own result: nothing to undo.
                Err(error)
            }
        }
    }
}

impl Drop for NewPartition {
    fn drop(&mut self) {
        if !self.keep {
            let _ = powershell(&format!(
                "Get-Partition -DiskNumber {} | Where-Object {{ $_.Offset -eq {} -and $_.Size -eq {} }} | Remove-Partition -Confirm:$false",
                self.disk, self.offset, self.size
            ));
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const INVALID_HANDLE: Handle = -1isize as Handle;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
    const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
    const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
    const FSCTL_ALLOW_EXTENDED_DASD_IO: u32 = 0x0009_0083;
    const FSCTL_GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;
    const FSCTL_GET_VOLUME_BITMAP: u32 = 0x0009_006F;
    const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
    const ERROR_MORE_DATA: u32 = 234;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, disposition: u32, flags: u32, template: Handle) -> Handle;
        fn DeviceIoControl(device: Handle, code: u32, input: *const c_void, input_size: u32, output: *mut c_void, output_size: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
        fn ReadFile(file: Handle, buffer: *mut c_void, size: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn WriteFile(file: Handle, buffer: *const c_void, size: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn SetFilePointerEx(file: Handle, distance: i64, new_position: *mut i64, method: u32) -> i32;
        fn FlushFileBuffers(file: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetLastError() -> u32;
    }

    fn last_error(what: &str) -> String {
        // SAFETY: reads this thread's last error code.
        format!("{what} (Windows error {})", unsafe { GetLastError() })
    }

    /// A buffer aligned for unbuffered disk reads and writes.
    pub struct AlignedBuffer {
        pointer: *mut u8,
        layout: std::alloc::Layout,
    }

    impl AlignedBuffer {
        pub fn new(size: usize) -> AlignedBuffer {
            let layout = std::alloc::Layout::from_size_align(size, 4096).expect("valid buffer layout");
            // SAFETY: the layout has a non-zero size.
            let pointer = unsafe { std::alloc::alloc_zeroed(layout) };
            if pointer.is_null() {
                std::alloc::handle_alloc_error(layout);
            }
            AlignedBuffer { pointer, layout }
        }

        pub fn as_mut(&mut self) -> &mut [u8] {
            // SAFETY: the pointer owns `layout.size()` initialised bytes for the buffer's lifetime.
            unsafe { std::slice::from_raw_parts_mut(self.pointer, self.layout.size()) }
        }
    }

    impl Drop for AlignedBuffer {
        fn drop(&mut self) {
            // SAFETY: allocated in `new` with this layout.
            unsafe { std::alloc::dealloc(self.pointer, self.layout) };
        }
    }

    /// An open volume. Read-only volumes (the source) have no way to write.
    pub struct Volume {
        handle: Handle,
        writable: bool,
    }

    impl Volume {
        fn open(path: &str, access: u32, flags: u32) -> Result<Handle, String> {
            let name: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: the name is NUL-terminated; the other arguments are plain values.
            let handle = unsafe { CreateFileW(name.as_ptr(), access, FILE_SHARE_READ_WRITE, std::ptr::null(), OPEN_EXISTING, flags, std::ptr::null_mut()) };
            if handle == INVALID_HANDLE {
                return Err(last_error(&format!("Couldn't open {path}")));
            }
            Ok(handle)
        }

        pub fn open_read(path: &str) -> Result<Volume, String> {
            Ok(Volume { handle: Self::open(path, GENERIC_READ, FILE_FLAG_NO_BUFFERING)?, writable: false })
        }

        pub fn open_write(path: &str) -> Result<Volume, String> {
            let handle = Self::open(path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH)?;
            Ok(Volume { handle, writable: true })
        }

        fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<u32, u32> {
            let mut returned = 0;
            // SAFETY: the buffers are valid for the sizes passed.
            let ok = unsafe {
                DeviceIoControl(
                    self.handle,
                    code,
                    input.as_ptr().cast(),
                    input.len() as u32,
                    output.as_mut_ptr().cast(),
                    output.len() as u32,
                    &mut returned,
                    std::ptr::null_mut(),
                )
            };
            // SAFETY: reads this thread's last error code.
            if ok != 0 { Ok(returned) } else { Err(unsafe { GetLastError() }) }
        }

        pub fn lock(&self) -> Result<(), String> {
            self.control(FSCTL_LOCK_VOLUME, &[], &mut []).map(|_| ()).map_err(|code| format!("Couldn't lock the partition (Windows error {code})"))
        }

        pub fn dismount(&self) -> Result<(), String> {
            self.control(FSCTL_DISMOUNT_VOLUME, &[], &mut []).map(|_| ()).map_err(|code| format!("Couldn't dismount the new partition (Windows error {code})"))
        }

        /// Lets reads and writes reach the volume's last sectors, past what a file system reports.
        pub fn allow_whole_volume(&self) {
            let _ = self.control(FSCTL_ALLOW_EXTENDED_DASD_IO, &[], &mut []);
        }

        pub fn length(&self) -> Result<u64, String> {
            let mut out = [0u8; 8];
            self.control(IOCTL_DISK_GET_LENGTH_INFO, &[], &mut out).map_err(|code| format!("Couldn't read the partition's size (Windows error {code})"))?;
            Ok(u64::from_le_bytes(out))
        }

        /// The single disk extent this volume covers: (disk number, offset, length).
        pub fn extent(&self) -> Result<(u32, u64, u64), String> {
            let mut out = [0u8; 32];
            self.control(IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], &mut out).map_err(|code| format!("Couldn't check where the new partition is (Windows error {code})"))?;
            let count = u32::from_le_bytes(out[0..4].try_into().unwrap());
            if count != 1 {
                return Err("The new partition spans more than one disk area, so nothing was written.".into());
            }
            let disk = u32::from_le_bytes(out[8..12].try_into().unwrap());
            let offset = u64::from_le_bytes(out[16..24].try_into().unwrap());
            let length = u64::from_le_bytes(out[24..32].try_into().unwrap());
            Ok((disk, offset, length))
        }

        /// The byte ranges NTFS uses, from its cluster bitmap; None when it can't be read.
        pub fn used_ranges(&self, length: u64) -> Option<Vec<(u64, u64)>> {
            let mut data = [0u8; 96];
            self.control(FSCTL_GET_NTFS_VOLUME_DATA, &[], &mut data).ok()?;
            let clusters = u64::from_le_bytes(data[16..24].try_into().ok()?);
            let cluster_size = u32::from_le_bytes(data[44..48].try_into().ok()?) as u64;
            if cluster_size == 0 || clusters * cluster_size > length {
                return None;
            }
            let mut bitmap = vec![0u8; clusters.div_ceil(8) as usize];
            let mut start_lcn = 0u64;
            let mut out = vec![0u8; 16 + 1024 * 1024];
            while start_lcn < clusters {
                let input = start_lcn.to_le_bytes();
                let returned = match self.control(FSCTL_GET_VOLUME_BITMAP, &input, &mut out) {
                    Ok(n) => n,
                    Err(ERROR_MORE_DATA) => out.len() as u32,
                    Err(_) => return None,
                };
                let first = u64::from_le_bytes(out[0..8].try_into().ok()?);
                let bytes = (returned as usize).saturating_sub(16);
                if first % 8 != 0 || bytes == 0 {
                    return None;
                }
                let at = (first / 8) as usize;
                let take = bytes.min(bitmap.len().saturating_sub(at));
                bitmap[at..at + take].copy_from_slice(&out[16..16 + take]);
                start_lcn = first + take as u64 * 8;
                if take == 0 {
                    break;
                }
            }
            Some(super::ranges_from_bitmap(&bitmap, clusters, cluster_size, length))
        }

        fn seek(&self, offset: u64) -> Result<(), String> {
            // SAFETY: plain values; the handle is open.
            if unsafe { SetFilePointerEx(self.handle, offset as i64, std::ptr::null_mut(), 0) } == 0 {
                return Err(last_error("Couldn't move to the next block"));
            }
            Ok(())
        }

        pub fn read_at(&self, offset: u64, data: &mut [u8]) -> Result<(), String> {
            self.seek(offset)?;
            let mut read = 0;
            // SAFETY: the buffer is valid for its length.
            if unsafe { ReadFile(self.handle, data.as_mut_ptr().cast(), data.len() as u32, &mut read, std::ptr::null_mut()) } == 0 || read as usize != data.len() {
                return Err(last_error(&format!("Couldn't read at {offset}")));
            }
            Ok(())
        }

        pub fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), String> {
            if !self.writable {
                return Err("Refused to write to the source partition.".into());
            }
            self.seek(offset)?;
            let mut written = 0;
            // SAFETY: the buffer is valid for its length.
            if unsafe { WriteFile(self.handle, data.as_ptr().cast(), data.len() as u32, &mut written, std::ptr::null_mut()) } == 0 || written as usize != data.len() {
                return Err(last_error(&format!("Couldn't write at {offset}")));
            }
            Ok(())
        }

        pub fn flush(&self) -> Result<(), String> {
            // SAFETY: the handle is open.
            if unsafe { FlushFileBuffers(self.handle) } == 0 {
                return Err(last_error("Couldn't finish writing"));
            }
            Ok(())
        }
    }

    impl Drop for Volume {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateFileW and is closed once. Closing also unlocks it.
            unsafe { CloseHandle(self.handle) };
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub struct AlignedBuffer(Vec<u8>);
    impl AlignedBuffer {
        pub fn new(size: usize) -> AlignedBuffer {
            AlignedBuffer(vec![0; size])
        }
        pub fn as_mut(&mut self) -> &mut [u8] {
            &mut self.0
        }
    }
    pub struct Volume;
    impl Volume {
        pub fn open_read(_: &str) -> Result<Volume, String> {
            Err("Only available on Windows.".into())
        }
        pub fn open_write(_: &str) -> Result<Volume, String> {
            Err("Only available on Windows.".into())
        }
        pub fn lock(&self) -> Result<(), String> { Ok(()) }
        pub fn dismount(&self) -> Result<(), String> { Ok(()) }
        pub fn allow_whole_volume(&self) {}
        pub fn length(&self) -> Result<u64, String> { Ok(0) }
        pub fn extent(&self) -> Result<(u32, u64, u64), String> { Ok((0, 0, 0)) }
        pub fn used_ranges(&self, _: u64) -> Option<Vec<(u64, u64)>> { None }
        pub fn read_at(&self, _: u64, _: &mut [u8]) -> Result<(), String> { Ok(()) }
        pub fn write_at(&self, _: u64, _: &[u8]) -> Result<(), String> { Ok(()) }
        pub fn flush(&self) -> Result<(), String> { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_runs_become_whole_blocks_and_the_tail_is_kept() {
        // 16 clusters of 4 KiB: clusters 0-1 and 5 are used, the volume has one extra block after them.
        let bitmap = [0b0010_0011, 0];
        let ranges = ranges_from_bitmap(&bitmap, 16, 4096, 17 * 4096);
        assert_eq!(ranges, vec![(0, 2 * 4096), (5 * 4096, 6 * 4096), (16 * 4096, 17 * 4096)]);
    }

    #[test]
    fn small_clusters_round_out_to_blocks_and_merge() {
        // 512-byte clusters 1 and 9 land in blocks 0 and 1, which touch and merge.
        let bitmap = [0b0000_0010, 0b0000_0010];
        let ranges = ranges_from_bitmap(&bitmap, 16, 512, 8192);
        assert_eq!(ranges, vec![(0, 8192)]);
    }

    /// Driven by scripts/test-copy-partition.ps1, which makes the virtual disks and checks the files.
    #[test]
    #[ignore = "needs administrator rights and throwaway virtual disks; run scripts/test-copy-partition.ps1"]
    fn copies_on_virtual_disks() {
        let spec = std::env::var("PARTITION_STUDIO_COPY_TEST").expect("PARTITION_STUDIO_COPY_TEST is set by the script");
        let v: Vec<&str> = spec.split(',').collect();
        let fs = match v[3] {
            "NTFS" => FileSystem::Ntfs,
            "FAT32" => FileSystem::Fat32,
            other => panic!("unexpected file system {other}"),
        };
        let job = CopyJob {
            src_disk: v[0].parse().unwrap(),
            src_offset: v[1].parse().unwrap(),
            size: v[2].parse().unwrap(),
            fs,
            dst_disk: v[4].parse().unwrap(),
            dst_offset: v[5].parse().unwrap(),
            gpt: v[6] == "true",
        };
        for disk in [job.src_disk, job.dst_disk] {
            let bus = powershell(&format!("(Get-Disk -Number {disk}).BusType")).unwrap();
            assert_eq!(bus, "File Backed Virtual", "disk {disk} is not a virtual disk; refusing to touch it");
        }
        run(&job, &mut |_, note| eprintln!("{note}")).unwrap();
    }

    #[test]
    fn chunks_never_exceed_the_buffer() {
        let pieces: Vec<_> = chunks(&[(0, CHUNK * 2 + BLOCK)]).collect();
        assert_eq!(pieces, vec![(0, CHUNK), (CHUNK, CHUNK), (2 * CHUNK, BLOCK)]);
    }
}
