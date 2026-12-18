//! Disk health readings, without administrator rights: each \\.\PhysicalDriveN is opened with no
//! access rights, which still allows the storage queries used here (device facts, size, NVMe
//! health log and identify data, I/O counters). Nothing is ever written to a drive.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
const IOCTL_DISK_GET_DRIVE_GEOMETRY_EX: u32 = 0x0007_00A0;

/// Facts every drive reports.
#[derive(Clone, Debug, Default)]
pub struct DriveInfo {
    pub index: u32,
    pub vendor: String,
    pub model: String,
    pub revision: String,
    pub serial: String,
    pub bus: String,
    pub removable: bool,
    pub size: u64,
}

impl DriveInfo {
    pub fn title(&self) -> String {
        let model = if self.vendor.is_empty() || self.model.starts_with(&self.vendor) {
            self.model.clone()
        } else {
            format!("{} {}", self.vendor, self.model)
        };
        if model.is_empty() { format!("Disk {}", self.index) } else { model }
    }
}

/// The NVMe SMART / health information log (log page 2).
#[derive(Clone, Debug, Default)]
pub struct NvmeHealth {
    pub critical_warning: u8,
    pub temperature_k: u16,
    pub available_spare: u8,
    pub spare_threshold: u8,
    pub percentage_used: u8,
    pub data_units_read: u64,
    pub data_units_written: u64,
    pub host_reads: u64,
    pub host_writes: u64,
    pub busy_minutes: u64,
    pub power_cycles: u64,
    pub power_on_hours: u64,
    pub unsafe_shutdowns: u64,
    pub media_errors: u64,
    pub error_log_entries: u64,
    pub warning_temp_minutes: u32,
    pub critical_temp_minutes: u32,
    /// Extra temperature sensors in kelvin (only the ones present).
    pub sensors: Vec<u16>,
}

/// One NVMe data unit is 1000 blocks of 512 bytes.
pub const DATA_UNIT_BYTES: u64 = 512_000;

impl NvmeHealth {
    pub fn celsius(&self) -> i32 {
        self.temperature_k as i32 - 273
    }
}

/// Selected fields of the NVMe Identify Controller data.
#[derive(Clone, Debug, Default)]
pub struct NvmeIdentify {
    pub vendor_id: u16,
    pub subsystem_vendor_id: u16,
    pub serial: String,
    pub model: String,
    pub firmware: String,
    pub arbitration_burst: u8,
    pub ieee_oui: [u8; 3],
    pub multi_interface: u8,
    pub max_transfer: u8,
    pub version: (u16, u8, u8),
    pub abort_limit: u16,
    pub async_event_limit: u16,
    pub firmware_slots: u8,
    pub error_log_entries: u16,
    pub power_states: u16,
    pub sq_entry: (u8, u8),
    pub cq_entry: (u8, u8),
    pub namespaces: u32,
    pub warning_temp_k: u16,
    pub critical_temp_k: u16,
    pub max_power_mw: u32,
}

/// Cumulative I/O counters since the computer started.
#[derive(Clone, Copy, Debug, Default)]
pub struct IoCounters {
    pub bytes_read: i64,
    pub bytes_written: i64,
    pub idle_time: i64,
    pub query_time: i64,
    pub reads: u32,
    pub writes: u32,
}

#[cfg(windows)]
pub(crate) mod sys {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            device: *mut core::ffi::c_void,
            code: u32,
            in_buffer: *const core::ffi::c_void,
            in_size: u32,
            out_buffer: *mut core::ffi::c_void,
            out_size: u32,
            returned: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }

    pub struct Drive(std::fs::File);

    impl Drive {
        /// Opens the drive with no access rights: queries only, never reads or writes data.
        pub fn open(index: u32) -> std::io::Result<Drive> {
            Self::open_access(index, 0)
        }

        /// Opens with the given access rights (reading or commands need administrator rights).
        pub fn open_access(index: u32, access: u32) -> std::io::Result<Drive> {
            std::fs::OpenOptions::new()
                .access_mode(access)
                .share_mode(3)
                .open(format!(r"\\.\PhysicalDrive{index}"))
                .map(Drive)
        }

        /// Reads at a byte offset; offset, length and buffer must be sector-aligned.
        pub fn read_at(&self, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
            use std::os::windows::fs::FileExt;
            self.0.seek_read(buffer, offset)
        }

        /// Sends a query; `buffer` holds the request and receives the answer.
        pub fn query(&self, code: u32, input: &[u8], output: &mut [u8]) -> std::io::Result<usize> {
            let mut returned = 0u32;
            // SAFETY: both buffers live for the call and their lengths are passed with them.
            let ok = unsafe {
                DeviceIoControl(
                    self.0.as_raw_handle() as *mut _,
                    code,
                    input.as_ptr() as *const _,
                    input.len() as u32,
                    output.as_mut_ptr() as *mut _,
                    output.len() as u32,
                    &mut returned,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(returned as usize)
            }
        }
    }
}

#[cfg(not(windows))]
pub(crate) mod sys {
    pub struct Drive;
    impl Drive {
        pub fn open(_index: u32) -> std::io::Result<Drive> {
            Err(std::io::Error::other("only on Windows"))
        }
        pub fn open_access(_index: u32, _access: u32) -> std::io::Result<Drive> {
            Err(std::io::Error::other("only on Windows"))
        }
        pub fn read_at(&self, _buffer: &mut [u8], _offset: u64) -> std::io::Result<usize> {
            Err(std::io::Error::other("only on Windows"))
        }
        pub fn query(&self, _code: u32, _input: &[u8], _output: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("only on Windows"))
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap_or_default())
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap_or_default())
}
fn i64_at(b: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(b[at..at + 8].try_into().unwrap_or_default())
}
fn text_at(b: &[u8], from: usize, to: usize) -> String {
    String::from_utf8_lossy(&b[from..to]).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string()
}
fn c_string(b: &[u8], offset: u32) -> String {
    let start = offset as usize;
    if start == 0 || start >= b.len() {
        return String::new();
    }
    let end = b[start..].iter().position(|&c| c == 0).map(|p| start + p).unwrap_or(b.len());
    String::from_utf8_lossy(&b[start..end]).trim().to_string()
}

fn bus_name(code: u32) -> &'static str {
    match code {
        0x1 => "SCSI",
        0x2 => "ATAPI",
        0x3 => "ATA",
        0x4 => "IEEE 1394",
        0x5 => "SSA",
        0x6 => "Fibre Channel",
        0x7 => "USB",
        0x8 => "RAID",
        0x9 => "iSCSI",
        0xA => "SAS",
        0xB => "SATA",
        0xC => "SD",
        0xD => "MMC",
        0xE => "Virtual",
        0xF => "File-backed virtual",
        0x10 => "Storage Spaces",
        0x11 => "NVMe",
        0x12 => "SCM",
        0x13 => "UFS",
        _ => "Unknown",
    }
}

/// The drives this computer has, with their basic facts.
pub fn list_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    let mut misses = 0;
    for index in 0..64 {
        match drive_info(index) {
            Some(info) => {
                drives.push(info);
                misses = 0;
            }
            None => {
                misses += 1;
                if misses >= 8 {
                    break;
                }
            }
        }
    }
    drives
}

pub fn drive_info(index: u32) -> Option<DriveInfo> {
    let drive = sys::Drive::open(index).ok()?;
    // STORAGE_PROPERTY_QUERY { StorageDeviceProperty, PropertyStandardQuery }
    let query = [0u8; 12];
    let mut out = vec![0u8; 1024];
    drive.query(IOCTL_STORAGE_QUERY_PROPERTY, &query, &mut out).ok()?;
    let mut info = DriveInfo {
        index,
        removable: out[10] != 0,
        vendor: c_string(&out, u32_at(&out, 12)),
        model: c_string(&out, u32_at(&out, 16)),
        revision: c_string(&out, u32_at(&out, 20)),
        serial: c_string(&out, u32_at(&out, 24)),
        bus: bus_name(u32_at(&out, 28)).to_string(),
        size: 0,
    };
    let mut geometry = vec![0u8; 256];
    if drive.query(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], &mut geometry).is_ok() {
        info.size = u64_at(&geometry, 24);
    }
    Some(info)
}

/// Asks an NVMe drive for protocol data (log page or identify) of `length` bytes.
fn nvme_query(index: u32, data_type: u32, request: u32, length: usize) -> Option<Vec<u8>> {
    let drive = sys::Drive::open(index).ok()?;
    const HEADER: usize = 8 + 40;
    let mut buffer = vec![0u8; HEADER + length];
    // STORAGE_PROPERTY_QUERY: StorageDeviceProtocolSpecificProperty (50), standard query.
    buffer[0..4].copy_from_slice(&50u32.to_le_bytes());
    // STORAGE_PROTOCOL_SPECIFIC_DATA: NVMe protocol, data type, request, data offset and length.
    buffer[8..12].copy_from_slice(&3u32.to_le_bytes());
    buffer[12..16].copy_from_slice(&data_type.to_le_bytes());
    buffer[16..20].copy_from_slice(&request.to_le_bytes());
    buffer[24..28].copy_from_slice(&40u32.to_le_bytes());
    buffer[28..32].copy_from_slice(&(length as u32).to_le_bytes());
    let input = buffer.clone();
    drive.query(IOCTL_STORAGE_QUERY_PROPERTY, &input, &mut buffer).ok()?;
    Some(buffer[HEADER..].to_vec())
}

/// The SMART / health log of an NVMe drive; None for other drives.
pub fn nvme_health(index: u32) -> Option<NvmeHealth> {
    let b = nvme_query(index, 2, 2, 512)?;
    Some(parse_health(&b))
}

pub fn parse_health(b: &[u8]) -> NvmeHealth {
    NvmeHealth {
        critical_warning: b[0],
        temperature_k: u16_at(b, 1),
        available_spare: b[3],
        spare_threshold: b[4],
        percentage_used: b[5],
        data_units_read: u64_at(b, 32),
        data_units_written: u64_at(b, 48),
        host_reads: u64_at(b, 64),
        host_writes: u64_at(b, 80),
        busy_minutes: u64_at(b, 96),
        power_cycles: u64_at(b, 112),
        power_on_hours: u64_at(b, 128),
        unsafe_shutdowns: u64_at(b, 144),
        media_errors: u64_at(b, 160),
        error_log_entries: u64_at(b, 176),
        warning_temp_minutes: u32_at(b, 192),
        critical_temp_minutes: u32_at(b, 196),
        sensors: (0..8).map(|i| u16_at(b, 200 + i * 2)).filter(|&t| t != 0).collect(),
    }
}

/// Identify Controller data of an NVMe drive.
pub fn nvme_identify(index: u32) -> Option<NvmeIdentify> {
    let b = nvme_query(index, 1, 1, 4096)?;
    let version = u32_at(&b, 80);
    // Power state 0 descriptor: max power in 0.01 W, or 0.0001 W when the scale bit is set.
    let max_power = u16_at(&b, 2048) as u32;
    let scale_small = b[2048 + 3] & 1 == 1;
    Some(NvmeIdentify {
        vendor_id: u16_at(&b, 0),
        subsystem_vendor_id: u16_at(&b, 2),
        serial: text_at(&b, 4, 24),
        model: text_at(&b, 24, 64),
        firmware: text_at(&b, 64, 72),
        arbitration_burst: b[72],
        ieee_oui: [b[75], b[74], b[73]],
        multi_interface: b[76],
        max_transfer: b[77],
        version: ((version >> 16) as u16, (version >> 8) as u8, version as u8),
        abort_limit: b[258] as u16 + 1,
        async_event_limit: b[259] as u16 + 1,
        firmware_slots: (b[260] >> 1) & 0x7,
        error_log_entries: b[262] as u16 + 1,
        power_states: b[263] as u16 + 1,
        sq_entry: (1 << (b[512] & 0xF), 1 << (b[512] >> 4)),
        cq_entry: (1 << (b[513] & 0xF), 1 << (b[513] >> 4)),
        namespaces: u32_at(&b, 516),
        warning_temp_k: u16_at(&b, 266),
        critical_temp_k: u16_at(&b, 268),
        max_power_mw: if scale_small { max_power / 10 } else { max_power * 10 },
    })
}

/// The NVMe Device Self-test log (log page 6).
#[derive(Clone, Debug, Default)]
pub struct SelfTestLog {
    /// 0 none, 1 short, 2 extended running.
    pub running: u8,
    pub percent: u8,
    /// Newest first: (test kind 1 short / 2 extended, result code, power-on hours).
    pub results: Vec<(u8, u8, u64)>,
}

pub fn nvme_self_test_log(index: u32) -> Option<SelfTestLog> {
    let b = nvme_query(index, 2, 6, 564)?;
    let results = (0..20)
        .map(|i| 4 + i * 28)
        .filter(|&at| b[at] & 0x0F != 0x0F)
        .map(|at| (b[at] >> 4, b[at] & 0x0F, u64_at(&b, at + 4)))
        .collect();
    Some(SelfTestLog { running: b[0] & 0x0F, percent: b[1] & 0x7F, results })
}

pub fn self_test_result_text(code: u8) -> &'static str {
    match code {
        0 => "Completed without error",
        1 => "Aborted by a command",
        2 => "Aborted by a reset",
        3 => "Aborted (namespace removed)",
        4 => "Aborted by a format",
        5 => "Fatal or unknown error",
        6 => "Failed (unknown segment)",
        7 => "Failed (segment)",
        8 => "Aborted for an unknown reason",
        _ => "Not reported",
    }
}

/// Starts the NVMe drive's own self-test (Device Self-test command); needs administrator rights.
pub fn nvme_start_self_test(index: u32, extended: bool) -> Result<(), String> {
    const IOCTL_STORAGE_PROTOCOL_COMMAND: u32 = 0x002D_D3C0;
    const HEADER: usize = 84;
    let drive = sys::Drive::open_access(index, 0xC000_0000).map_err(|_| "Administrator rights are needed to start a self-test.".to_string())?;
    let mut buffer = vec![0u8; HEADER + 64 + 64];
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut buffer, 0, 1); // Version
    put(&mut buffer, 4, 88); // Length = sizeof(STORAGE_PROTOCOL_COMMAND)
    put(&mut buffer, 8, 3); // ProtocolTypeNvme
    put(&mut buffer, 12, 0x8000_0000); // adapter request
    put(&mut buffer, 24, 64); // command length
    put(&mut buffer, 28, 64); // error info length
    put(&mut buffer, 40, 10); // timeout seconds
    put(&mut buffer, 44, (HEADER + 64) as u32); // error info offset
    put(&mut buffer, 56, 1); // NVMe admin command
    // The 64-byte NVMe command: opcode 0x14 Device Self-test, all namespaces, CDW10 = test kind.
    buffer[HEADER] = 0x14;
    put(&mut buffer, HEADER + 4, 0xFFFF_FFFF);
    put(&mut buffer, HEADER + 40, if extended { 2 } else { 1 });
    let input = buffer.clone();
    drive.query(IOCTL_STORAGE_PROTOCOL_COMMAND, &input, &mut buffer).map(|_| ()).map_err(|e| format!("Windows did not pass the self-test command to the drive: {e}"))
}

pub fn io_counters(index: u32) -> Option<IoCounters> {
    let drive = sys::Drive::open(index).ok()?;
    let mut b = vec![0u8; 88];
    drive.query(IOCTL_DISK_PERFORMANCE, &[], &mut b).ok()?;
    Some(IoCounters {
        bytes_read: i64_at(&b, 0),
        bytes_written: i64_at(&b, 8),
        idle_time: i64_at(&b, 32),
        reads: u32_at(&b, 40),
        writes: u32_at(&b, 44),
        query_time: i64_at(&b, 56),
    })
}

// ---------- assessment (this app's own rules) ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rating {
    Excellent,
    Good,
    Fair,
    Poor,
    Bad,
}

impl Rating {
    pub fn of(percent: u8) -> Rating {
        match percent {
            90..=100 => Rating::Excellent,
            70..=89 => Rating::Good,
            40..=69 => Rating::Fair,
            10..=39 => Rating::Poor,
            _ => Rating::Bad,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Rating::Excellent => "Excellent",
            Rating::Good => "Good",
            Rating::Fair => "Fair",
            Rating::Poor => "Poor",
            Rating::Bad => "Bad",
        }
    }
}

/// Health %: wear left (100 − Percentage Used), lowered by media errors, low spare and warnings.
pub fn health_percent(h: &NvmeHealth) -> u8 {
    let mut health = 100i64 - h.percentage_used as i64;
    health -= (h.media_errors.min(30)) as i64;
    if h.available_spare <= h.spare_threshold {
        health = health.min(10);
    }
    if h.critical_warning & 0b0000_1100 != 0 {
        // Reliability degraded or read-only.
        health = health.min(5);
    }
    health.clamp(0, 100) as u8
}

/// Performance %: full unless the drive reports slowdowns (heat throttling, degraded, read-only).
pub fn performance_percent(h: &NvmeHealth) -> u8 {
    let mut performance = 100i64;
    performance -= (h.critical_temp_minutes as i64 * 2).min(40);
    performance -= (h.warning_temp_minutes as i64 / 60).min(20);
    if h.critical_warning & 0b0000_0010 != 0 {
        performance -= 20;
    }
    if h.critical_warning & 0b0000_1000 != 0 {
        performance = 0;
    }
    performance.clamp(0, 100) as u8
}

/// Days left at the wear rate so far; None when it can't be estimated yet.
pub fn remaining_days(h: &NvmeHealth) -> Option<u64> {
    if h.percentage_used == 0 || h.power_on_hours < 24 {
        return None;
    }
    let days = h.power_on_hours as f64 / 24.0;
    let per_day = h.percentage_used as f64 / days;
    Some(((100.0 - h.percentage_used as f64) / per_day) as u64)
}

/// The written summary shown on the Overview tab.
pub fn status_text(h: &NvmeHealth) -> (Rating, Vec<String>) {
    let health = health_percent(h);
    let rating = Rating::of(health);
    let mut lines = Vec::new();
    lines.push(match rating {
        Rating::Excellent => "This SSD is in perfect condition. No media errors were reported.".to_string(),
        Rating::Good => "This SSD is in good condition, with some wear.".to_string(),
        Rating::Fair => "This SSD shows noticeable wear. Keep backups up to date.".to_string(),
        Rating::Poor | Rating::Bad => "This SSD is badly worn or reports problems. Back up your data and plan to replace it.".to_string(),
    });
    lines.push("Health is based on the drive's own Percentage Used and Available Spare readings.".into());
    if h.media_errors > 0 {
        lines.push(format!("{} media and data integrity errors were reported.", h.media_errors));
    }
    if h.available_spare <= h.spare_threshold {
        lines.push("Available spare space has dropped to the drive's warning level.".into());
    }
    if h.critical_warning != 0 {
        lines.push(format!("The drive reports a critical warning (code {:#04x}).", h.critical_warning));
    }
    if h.unsafe_shutdowns > 50 {
        lines.push(format!("{} unsafe shutdowns were counted; shut the computer down normally when possible.", h.unsafe_shutdowns));
    }
    lines.push(if rating == Rating::Excellent && h.critical_warning == 0 { "No actions needed.".into() } else { "Watch this drive and keep backups.".into() });
    (rating, lines)
}

/// Temperature colour band: 0 normal, 1 warm, 2 hot. Uses the levels from Settings when set.
pub fn temperature_band(celsius: i32, warning_k: u16) -> u8 {
    let s = crate::events::settings();
    band_with(celsius, warning_k, s.warm_celsius, s.hot_celsius)
}

/// The warm and hot levels in °C; `warm` / `hot` of 0 mean automatic: 50 °C (or 15 °C below the
/// drive's warning) and the drive's warning level.
pub fn band_limits(warning_k: u16, warm: i32, hot: i32) -> (i32, i32) {
    let drive_warning = if warning_k > 273 { warning_k as i32 - 273 } else { 70 };
    let hot = if hot > 0 { hot } else { drive_warning };
    let warm = if warm > 0 { warm } else { 50.min(drive_warning - 15) };
    (warm, hot)
}

pub fn band_with(celsius: i32, warning_k: u16, warm: i32, hot: i32) -> u8 {
    let (warm, hot) = band_limits(warning_k, warm, hot);
    if celsius >= hot {
        2
    } else if celsius >= warm {
        1
    } else {
        0
    }
}

// ---------- live monitor ----------

#[derive(Clone, Debug, Default)]
pub struct TempStats {
    pub lifetime_max: i32,
    pub lifetime_min: i32,
    /// Date (YYYY-MM-DD) → (sum, count, max, min) of samples that day.
    pub days: BTreeMap<String, (i64, u32, i32, i32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Sample {
    /// Seconds since the monitor started.
    pub at: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub activity: f32,
}

/// Everything the Disk Health page shows for one drive, kept current by the monitor thread.
#[derive(Clone, Debug, Default)]
pub struct DriveState {
    pub info: DriveInfo,
    pub health: Option<NvmeHealth>,
    pub identify: Option<NvmeIdentify>,
    /// S.M.A.R.T. of SATA / USB drives (only with administrator rights).
    pub ata: Option<crate::ata::AtaSmart>,
    pub self_test: Option<SelfTestLog>,
    pub io: Option<IoCounters>,
    pub samples: Vec<Sample>,
    /// (seconds since start, °C)
    pub temps: Vec<(f32, i32)>,
    pub stats: TempStats,
    pub max_transfer_bps: f64,
}

/// What the Overview, the drive list and alerts need, whichever kind of drive it is.
#[derive(Clone, Debug)]
pub struct Summary {
    pub health: u8,
    pub performance: u8,
    pub rating: Rating,
    pub celsius: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub written: Option<u64>,
    pub read: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub remaining_days: Option<u64>,
    /// Counters that must not grow: media errors, or bad/pending/uncorrectable sectors.
    pub problem_count: u64,
    pub critical_warning: u8,
    pub lines: Vec<String>,
}

impl DriveState {
    pub fn warning_k(&self) -> u16 {
        self.identify.as_ref().map(|i| i.warning_temp_k).unwrap_or(0)
    }

    pub fn celsius(&self) -> Option<i32> {
        self.health.as_ref().map(|h| h.celsius()).or_else(|| self.ata.as_ref().and_then(|a| a.celsius()))
    }

    pub fn summary(&self) -> Option<Summary> {
        if let Some(h) = &self.health {
            let (rating, lines) = status_text(h);
            return Some(Summary {
                health: health_percent(h),
                performance: performance_percent(h),
                rating,
                celsius: Some(h.celsius()),
                power_on_hours: Some(h.power_on_hours),
                power_cycles: Some(h.power_cycles),
                written: Some(h.data_units_written * DATA_UNIT_BYTES),
                read: Some(h.data_units_read * DATA_UNIT_BYTES),
                unsafe_shutdowns: Some(h.unsafe_shutdowns),
                remaining_days: remaining_days(h),
                problem_count: h.media_errors,
                critical_warning: h.critical_warning,
                lines,
            });
        }
        let a = self.ata.as_ref()?;
        let health = a.health_percent();
        let rating = Rating::of(health);
        let count = |id: u8| a.get(id).map(|x| x.count()).unwrap_or(0);
        let mut lines = vec![match rating {
            Rating::Excellent => "This drive is in perfect condition. No bad or weak sectors were reported.".to_string(),
            Rating::Good => "This drive is in good condition, with minor issues or some wear.".to_string(),
            Rating::Fair => "This drive shows problems or noticeable wear. Keep backups up to date.".to_string(),
            Rating::Poor | Rating::Bad => "This drive reports serious problems. Back up your data and plan to replace it.".to_string(),
        }];
        lines.push(format!("Health is based on the drive's S.M.A.R.T. attributes, read over {}.", a.via));
        if count(5) > 0 {
            lines.push(format!("{} bad sectors were replaced with spare ones (reallocated).", count(5)));
        }
        if count(197) > 0 {
            lines.push(format!("{} sectors are waiting to be checked (pending).", count(197)));
        }
        if count(198) + count(187) > 0 {
            lines.push(format!("{} uncorrectable errors were reported.", count(198) + count(187)));
        }
        for failing in a.attributes.iter().filter(|x| x.failing()) {
            lines.push(format!("{} is at or below its failure threshold.", failing.name));
        }
        lines.push(if rating == Rating::Excellent { "No actions needed.".into() } else { "Watch this drive and keep backups.".into() });
        let lba = |id: u8| a.get(id).map(|x| x.raw & 0xFFFF_FFFF_FFFF).filter(|&v| v > 0).map(|v| v * 512);
        Some(Summary {
            health,
            performance: a.performance_percent(),
            rating,
            celsius: a.celsius(),
            power_on_hours: a.power_on_hours(),
            power_cycles: a.power_cycles(),
            written: lba(241),
            read: lba(242),
            unsafe_shutdowns: a.get(174).or_else(|| a.get(192)).map(|x| x.count()),
            remaining_days: None,
            problem_count: count(5) + count(197) + count(198) + count(187),
            critical_warning: a.attributes.iter().any(|x| x.failing()) as u8,
            lines,
        })
    }
}

pub struct Monitor {
    pub drives: Arc<Mutex<Vec<DriveState>>>,
    pub refresh: Arc<std::sync::atomic::AtomicBool>,
    /// Whether the program has administrator rights (known once the monitor has checked).
    pub admin: Arc<std::sync::atomic::AtomicBool>,
}

const KEEP_SAMPLES: usize = 600;
/// Default time between health readings; the Settings page can change it.
const TEMP_EVERY: Duration = Duration::from_secs(5);
const RESCAN_EVERY: Duration = Duration::from_secs(60);

/// Last known condition of a drive, kept between sessions to log changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Known {
    health: u8,
    band: u8,
    problems: u64,
    critical: u8,
}

fn new_state(info: DriveInfo, saved: &BTreeMap<String, TempStats>) -> DriveState {
    let identify = nvme_identify(info.index);
    let stats = saved.get(&info.serial).cloned().unwrap_or_default();
    DriveState { info, identify, stats, ..Default::default() }
}

/// A drive counts as cooled down only this many °C below the level it crossed, so a drive sitting
/// right at a level doesn't flip back and forth.
const COOL_DOWN_MARGIN: i32 = 3;
/// The same temperature warning isn't repeated for a drive within this time (Settings › Monitoring).
fn temperature_quiet() -> Duration {
    Duration::from_secs(crate::events::settings().repeat_minutes as u64 * 60)
}

/// The temperature band with hysteresis: rising is immediate, falling needs the margin.
fn settled_band(celsius: i32, warning_k: u16, previous: u8) -> u8 {
    let s = crate::events::settings();
    let raw = band_with(celsius, warning_k, s.warm_celsius, s.hot_celsius);
    if raw >= previous {
        return raw;
    }
    let (warm, hot) = band_limits(warning_k, s.warm_celsius, s.hot_celsius);
    let crossed = if previous == 2 { hot } else { warm };
    if celsius > crossed - COOL_DOWN_MARGIN { previous } else { raw }
}

/// "Back to normal" is only logged after a rise that was itself logged, so quiet-period repeats
/// don't produce a trail of lone "back to normal" lines. Band 0 in the map records the last one.
fn back_to_normal_is_news(last_alert: &mut BTreeMap<(String, u8), Instant>, key: &str, band: u8) -> bool {
    let rise = last_alert.get(&(key.to_string(), band)).copied();
    let back = last_alert.get(&(key.to_string(), 0)).copied();
    let news = match (rise, back) {
        (Some(rise), Some(back)) => rise > back,
        (Some(_), None) => true,
        // Nothing logged this session (e.g. it was already warm at start): say it once.
        (None, _) => back.is_none(),
    };
    if news {
        last_alert.insert((key.to_string(), 0), Instant::now());
    }
    news
}

/// Compares a fresh reading with the last known one and logs what changed.
fn log_changes(drive: &DriveState, known: &mut BTreeMap<String, Known>, last_alert: &mut BTreeMap<(String, u8), Instant>) {
    use crate::events::{record_kind, Kind, Level};
    let Some(summary) = drive.summary() else { return };
    let name = drive.info.title();
    let key = if drive.info.serial.is_empty() { name.clone() } else { drive.info.serial.clone() };
    let previous_band = known.get(&key).map(|k| k.band).unwrap_or(0);
    let band = summary.celsius.map(|c| settled_band(c, drive.warning_k(), previous_band)).unwrap_or(0);
    let now = Known { health: summary.health, band, problems: summary.problem_count, critical: summary.critical_warning };
    let alert_at = crate::events::settings().health_alert;
    match known.get(&key).copied() {
        None => {
            let temp = summary.celsius.map(|c| format!("{c} °C")).unwrap_or_else(|| "no temperature".into());
            record_kind(Level::Info, Kind::DriveChange, &name, format!("Now watching this drive: health {} %, {temp}.", now.health));
            if now.health < alert_at {
                record_kind(Level::Warning, Kind::Health, &name, format!("Health is {} %, below your alert level of {alert_at} %.", now.health));
            }
        }
        Some(before) => {
            if now.health < before.health {
                let level = if now.health < 40 || (now.health < alert_at && before.health >= alert_at) { Level::Critical } else { Level::Warning };
                let below = if now.health < alert_at { format!(" (your alert level is {alert_at} %)") } else { String::new() };
                record_kind(level, Kind::Health, &name, format!("Health dropped from {} % to {} %{below}.", before.health, now.health));
            } else if now.health > before.health {
                record_kind(Level::Info, Kind::Health, &name, format!("Health changed from {} % to {} %.", before.health, now.health));
            }
            if now.problems > before.problems {
                record_kind(Level::Critical, Kind::Health, &name, format!("{} new problem(s) reported by the drive (bad sectors or media errors).", now.problems - before.problems));
            }
            if now.critical != 0 && now.critical != before.critical {
                record_kind(Level::Critical, Kind::Health, &name, "The drive reports a critical warning.");
            }
            if now.band > before.band {
                let c = summary.celsius.unwrap_or(0);
                let recent = last_alert.get(&(key.clone(), now.band)).map(|t| t.elapsed() < temperature_quiet()).unwrap_or(false);
                if !recent {
                    last_alert.insert((key.clone(), now.band), Instant::now());
                    if now.band == 2 {
                        record_kind(Level::Critical, Kind::Temperature, &name, format!("Temperature reached {c} °C, your hot level. Improve cooling."));
                    } else {
                        // Warm is an ordinary working temperature for many SSDs: logged, but not worth a pop-up.
                        record_kind(Level::Info, Kind::Temperature, &name, format!("Temperature rose to {c} °C (warm)."));
                    }
                }
            } else if now.band == 0 && before.band > 0 && back_to_normal_is_news(last_alert, &key, before.band) {
                record_kind(Level::Info, Kind::Temperature, &name, format!("Temperature back to normal ({} °C).", summary.celsius.unwrap_or(0)));
            }
        }
    }
    known.insert(key, now);
}

/// Tooltip and colour for the tray icon from the hottest drive and the lowest health.
fn tray_status(list: &[DriveState]) {
    let mut level = 0u8;
    let mut hottest: Option<(i32, String)> = None;
    let mut lowest: Option<u8> = None;
    for drive in list {
        let Some(summary) = drive.summary() else { continue };
        if let Some(c) = summary.celsius {
            level = level.max(temperature_band(c, drive.warning_k()));
            if hottest.as_ref().map(|h| c > h.0).unwrap_or(true) {
                hottest = Some((c, drive.info.title()));
            }
        }
        lowest = Some(lowest.map_or(summary.health, |l: u8| l.min(summary.health)));
        let alert_at = crate::events::settings().health_alert;
        level = level.max(if summary.health < 40 { 2 } else if summary.health < alert_at { 1 } else { 0 });
    }
    let mut tip = String::from("Partition Studio");
    if let Some(h) = lowest {
        tip.push_str(&format!("\nLowest health: {h} %"));
    }
    if let Some((c, name)) = hottest {
        tip.push_str(&format!("\nHottest: {c} °C ({name})"));
    }
    crate::tray::set_status(&tip, level);
}

impl Monitor {
    /// Starts a background thread that reads every drive once a second.
    pub fn start(repaint: impl Fn() + Send + 'static) -> Monitor {
        let drives = Arc::new(Mutex::new(Vec::<DriveState>::new()));
        let refresh = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let admin = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shared = drives.clone();
        let wants_refresh = refresh.clone();
        let admin_flag = admin.clone();
        std::thread::spawn(move || {
            use std::sync::atomic::Ordering;
            let started = Instant::now();
            let mut saved = load_stats();
            let mut known = load_known();
            let mut last_alert: BTreeMap<(String, u8), Instant> = BTreeMap::new();
            let is_admin = crate::real::is_admin();
            admin_flag.store(is_admin, Ordering::Relaxed);
            crate::events::record(crate::events::Level::Info, "Monitor", if is_admin { "Monitoring started (administrator: SATA/USB S.M.A.R.T. and tests available)." } else { "Monitoring started." });
            let mut last_temp = Instant::now() - TEMP_EVERY;
            let mut last_save = Instant::now();
            let mut last_rescan = Instant::now();
            let mut seen_drive_generation = crate::drive_watch::generation();
            let mut saved_once = false;
            let mut list: Vec<DriveState> = list_drives().into_iter().map(|info| new_state(info, &saved)).collect();
            loop {
                let now = started.elapsed().as_secs_f32();
                let drives_changed = crate::drive_watch::generation() != seen_drive_generation;
                if last_rescan.elapsed() >= RESCAN_EVERY || drives_changed {
                    last_rescan = Instant::now();
                    seen_drive_generation = crate::drive_watch::generation();
                    let found = list_drives();
                    for gone in list.iter().filter(|d| !found.iter().any(|f| f.serial == d.info.serial && f.index == d.info.index)) {
                        crate::events::record_kind(crate::events::Level::Warning, crate::events::Kind::DriveChange, &gone.info.title(), "The drive was disconnected or stopped responding.");
                    }
                    list.retain(|d| found.iter().any(|f| f.serial == d.info.serial && f.index == d.info.index));
                    for info in found {
                        if !list.iter().any(|d| d.info.serial == info.serial && d.info.index == info.index) {
                            crate::events::record_kind(crate::events::Level::Info, crate::events::Kind::DriveChange, &info.title(), "Drive connected.");
                            list.push(new_state(info, &saved));
                        }
                    }
                    list.sort_by_key(|d| d.info.index);
                }
                let every = Duration::from_secs(crate::events::settings().check_seconds.max(2) as u64);
                let read_temps = last_temp.elapsed() >= every || wants_refresh.swap(false, Ordering::Relaxed);
                for drive in &mut list {
                    if let Some(io) = io_counters(drive.info.index) {
                        if let Some(prev) = drive.io {
                            let span = ((io.query_time - prev.query_time) as f64 / 1e7).max(1e-3);
                            let read = (io.bytes_read - prev.bytes_read).max(0) as f64 / span;
                            let write = (io.bytes_written - prev.bytes_written).max(0) as f64 / span;
                            let idle = (io.idle_time - prev.idle_time) as f64 / (io.query_time - prev.query_time).max(1) as f64;
                            let activity = ((1.0 - idle) * 100.0).clamp(0.0, 100.0) as f32;
                            drive.max_transfer_bps = drive.max_transfer_bps.max(read + write);
                            drive.samples.push(Sample { at: now, read_bps: read, write_bps: write, activity });
                            if drive.samples.len() > KEEP_SAMPLES {
                                drive.samples.remove(0);
                            }
                        }
                        drive.io = Some(io);
                    }
                    if read_temps {
                        drive.health = nvme_health(drive.info.index);
                        if drive.health.is_some() {
                            drive.self_test = nvme_self_test_log(drive.info.index);
                        } else if is_admin {
                            drive.ata = crate::ata::read(drive.info.index, &drive.info.bus);
                        }
                        if let Some(c) = drive.celsius() {
                            drive.temps.push((now, c));
                            if drive.temps.len() > KEEP_SAMPLES {
                                drive.temps.remove(0);
                            }
                            record_temperature(&mut drive.stats, c);
                        }
                        log_changes(drive, &mut known, &mut last_alert);
                    }
                }
                if read_temps {
                    last_temp = Instant::now();
                    tray_status(&list);
                }
                // Save soon after the first readings (so the next start doesn't log them again), then every minute.
                let first_round = !saved_once && started.elapsed() > Duration::from_secs(6);
                if !crate::events::is_quiet() && (first_round || last_save.elapsed() > Duration::from_secs(60)) {
                    saved_once = true;
                    for drive in &list {
                        if !drive.info.serial.is_empty() && drive.celsius().is_some() {
                            saved.insert(drive.info.serial.clone(), drive.stats.clone());
                        }
                    }
                    save_stats(&saved);
                    save_known(&known);
                    last_save = Instant::now();
                }
                if let Ok(mut out) = shared.lock() {
                    *out = list.clone();
                }
                repaint();
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        Monitor { drives, refresh, admin }
    }
}

fn known_file() -> Option<PathBuf> {
    stats_file().map(|p| p.with_file_name("drive_state.json"))
}

fn load_known() -> BTreeMap<String, Known> {
    let Some(text) = known_file().and_then(|p| std::fs::read_to_string(p).ok()) else { return BTreeMap::new() };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return BTreeMap::new() };
    value
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(k, v)| {
                    let get = |name: &str| v[name].as_u64().unwrap_or(0);
                    (k.clone(), Known { health: get("health") as u8, band: get("band") as u8, problems: get("problems"), critical: get("critical") as u8 })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_known(known: &BTreeMap<String, Known>) {
    let Some(path) = known_file() else { return };
    let map: serde_json::Map<String, serde_json::Value> = known
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::json!({ "health": v.health, "band": v.band, "problems": v.problems, "critical": v.critical })))
        .collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::Value::Object(map).to_string());
}

fn record_temperature(stats: &mut TempStats, celsius: i32) {
    if stats.days.is_empty() && stats.lifetime_max == 0 && stats.lifetime_min == 0 {
        stats.lifetime_max = celsius;
        stats.lifetime_min = celsius;
    }
    stats.lifetime_max = stats.lifetime_max.max(celsius);
    stats.lifetime_min = stats.lifetime_min.min(celsius);
    let day = stats.days.entry(today()).or_insert((0, 0, celsius, celsius));
    day.0 += celsius as i64;
    day.1 += 1;
    day.2 = day.2.max(celsius);
    day.3 = day.3.min(celsius);
    // Keep about a year of days.
    while stats.days.len() > 366 {
        let first = stats.days.keys().next().cloned();
        if let Some(first) = first {
            stats.days.remove(&first);
        }
    }
}

/// Today's date (UTC) as YYYY-MM-DD.
pub fn today() -> String {
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
    // Civil-from-days (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

fn stats_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("Partition Studio").join("temperatures.json"))
}

fn load_stats() -> BTreeMap<String, TempStats> {
    let Some(path) = stats_file() else { return BTreeMap::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return BTreeMap::new() };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    if let Some(map) = value.as_object() {
        for (serial, entry) in map {
            let mut stats = TempStats {
                lifetime_max: entry["max"].as_i64().unwrap_or(0) as i32,
                lifetime_min: entry["min"].as_i64().unwrap_or(0) as i32,
                days: BTreeMap::new(),
            };
            if let Some(days) = entry["days"].as_object() {
                for (date, d) in days {
                    let get = |i: usize| d.get(i).and_then(|v| v.as_i64()).unwrap_or(0);
                    stats.days.insert(date.clone(), (get(0), get(1) as u32, get(2) as i32, get(3) as i32));
                }
            }
            out.insert(serial.clone(), stats);
        }
    }
    out
}

fn save_stats(all: &BTreeMap<String, TempStats>) {
    let Some(path) = stats_file() else { return };
    let mut root = serde_json::Map::new();
    for (serial, stats) in all {
        let days: serde_json::Map<String, serde_json::Value> = stats
            .days
            .iter()
            .map(|(date, d)| (date.clone(), serde_json::json!([d.0, d.1, d.2, d.3])))
            .collect();
        root.insert(serial.clone(), serde_json::json!({ "max": stats.lifetime_max, "min": stats.lifetime_min, "days": days }));
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::Value::Object(root).to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_log() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[1..3].copy_from_slice(&316u16.to_le_bytes());
        b[3] = 95;
        b[4] = 10;
        b[5] = 1;
        b[48..56].copy_from_slice(&2_562_736u64.to_le_bytes());
        b[128..136].copy_from_slice(&3_499u64.to_le_bytes());
        b[144..152].copy_from_slice(&24u64.to_le_bytes());
        b[200..202].copy_from_slice(&316u16.to_le_bytes());
        b[202..204].copy_from_slice(&329u16.to_le_bytes());
        b
    }

    #[test]
    fn reads_the_health_log() {
        let h = parse_health(&sample_log());
        assert_eq!(h.celsius(), 43);
        assert_eq!(h.available_spare, 95);
        assert_eq!(h.power_on_hours, 3_499);
        assert_eq!(h.sensors, vec![316, 329]);
        assert_eq!(health_percent(&h), 99);
        assert_eq!(performance_percent(&h), 100);
        assert_eq!(Rating::of(99), Rating::Excellent);
        assert!(remaining_days(&h).unwrap() > 1000);
        // 2,562,736 units of 512,000 bytes ≈ 1.31 TB written.
        assert_eq!(h.data_units_written * DATA_UNIT_BYTES, 1_312_120_832_000);
    }

    #[test]
    fn worn_drives_score_lower() {
        let mut h = parse_health(&sample_log());
        h.percentage_used = 85;
        assert_eq!(Rating::of(health_percent(&h)), Rating::Poor);
        h.available_spare = 5;
        assert!(health_percent(&h) <= 10);
    }

    #[test]
    fn temperature_levels_settle_with_a_margin() {
        // Automatic levels for a drive that warns at 86 °C: warm 50 °C, hot 86 °C.
        let warning_k = 359;
        assert_eq!(band_with(49, warning_k, 0, 0), 0);
        assert_eq!(band_with(50, warning_k, 0, 0), 1);
        assert_eq!(band_limits(warning_k, 0, 0), (50, 86));
        assert_eq!(band_limits(warning_k, 45, 60), (45, 60));
        assert_eq!(band_with(60, warning_k, 45, 60), 2);
    }

    #[test]
    fn back_to_normal_needs_a_logged_rise() {
        let mut map = BTreeMap::new();
        map.insert(("d".to_string(), 1u8), Instant::now());
        assert!(back_to_normal_is_news(&mut map, "d", 1));
        // A second "back" without a new logged rise is not news.
        assert!(!back_to_normal_is_news(&mut map, "d", 1));
    }

    #[test]
    fn dates_are_formatted() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert_eq!(&d[4..5], "-");
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore = "reads this computer's drives"]
    fn reads_real_drives() {
        for info in list_drives() {
            println!("{} {:?} bus={} size={} serial={}", info.index, info.title(), info.bus, info.size, info.serial);
            if let Some(h) = nvme_health(info.index) {
                println!("  temp={}C spare={} used={} poh={} written={}", h.celsius(), h.available_spare, h.percentage_used, h.power_on_hours, h.data_units_written);
            }
            if let Some(id) = nvme_identify(info.index) {
                println!("  id model={} fw={} vid={:#06x} ver={:?} wctemp={} cctemp={} mp={}mW nn={}", id.model, id.firmware, id.vendor_id, id.version, id.warning_temp_k, id.critical_temp_k, id.max_power_mw, id.namespaces);
            }
            println!("  io={:?}", io_counters(info.index));
        }
    }
}
