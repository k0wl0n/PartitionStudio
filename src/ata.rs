//! S.M.A.R.T. for SATA/ATA drives (SMART_RCV_DRIVE_DATA) and USB enclosures that support the SCSI/ATA
//! translation (ATA PASS-THROUGH(12) over IOCTL_SCSI_PASS_THROUGH). Windows only allows both with
//! administrator rights. Only SMART READ DATA / READ THRESHOLDS and the self-test start command are sent.

use crate::health::sys::Drive;

const SMART_RCV_DRIVE_DATA: u32 = 0x0007_C088;
const SMART_SEND_DRIVE_COMMAND: u32 = 0x0007_C084;
const IOCTL_SCSI_PASS_THROUGH: u32 = 0x0004_D004;
const GENERIC_READ_WRITE: u32 = 0xC000_0000;

const READ_DATA: u8 = 0xD0;
const READ_THRESHOLDS: u8 = 0xD1;
const EXECUTE_OFFLINE: u8 = 0xD4;

#[derive(Clone, Debug)]
pub struct Attribute {
    pub id: u8,
    pub name: &'static str,
    pub flags: u16,
    pub current: u8,
    pub worst: u8,
    pub threshold: u8,
    pub raw: u64,
}

impl Attribute {
    /// The value counted in the raw field (low 32 bits, or the low byte for temperatures).
    pub fn count(&self) -> u64 {
        match self.id {
            190 | 194 => self.raw & 0xFF,
            _ => self.raw & 0xFFFF_FFFF,
        }
    }
    pub fn failing(&self) -> bool {
        self.threshold > 0 && self.current <= self.threshold
    }
}

#[derive(Clone, Debug)]
pub struct AtaSmart {
    pub attributes: Vec<Attribute>,
    /// "SATA" or "USB (SAT)".
    pub via: &'static str,
    /// Self-test execution status byte (upper nibble status, lower nibble 10 % steps remaining).
    pub self_test_status: u8,
}

pub fn attribute_name(id: u8) -> &'static str {
    match id {
        1 => "Raw Read Error Rate",
        2 => "Throughput Performance",
        3 => "Spin-Up Time",
        4 => "Start/Stop Count",
        5 => "Reallocated Sectors Count",
        7 => "Seek Error Rate",
        8 => "Seek Time Performance",
        9 => "Power-On Hours",
        10 => "Spin Retry Count",
        11 => "Calibration Retry Count",
        12 => "Power Cycle Count",
        13 => "Soft Read Error Rate",
        169 => "Remaining Life (%)",
        170 => "Available Reserved Space",
        171 => "Program Fail Count",
        172 => "Erase Fail Count",
        173 => "Wear Leveling Count",
        174 => "Unexpected Power Loss Count",
        175 => "Program Fail Count (chip)",
        177 => "Wear Leveling Count",
        179 => "Used Reserved Block Count",
        180 => "Unused Reserved Block Count",
        181 => "Program Fail Count",
        182 => "Erase Fail Count",
        183 => "SATA Downshift Error Count",
        184 => "End-to-End Error",
        187 => "Reported Uncorrectable Errors",
        188 => "Command Timeout",
        189 => "High Fly Writes",
        190 => "Airflow Temperature",
        191 => "G-Sense Error Rate",
        192 => "Power-off Retract Count",
        193 => "Load/Unload Cycle Count",
        194 => "Temperature",
        195 => "Hardware ECC Recovered",
        196 => "Reallocation Event Count",
        197 => "Current Pending Sector Count",
        198 => "Uncorrectable Sector Count",
        199 => "UltraDMA CRC Error Count",
        200 => "Write Error Rate",
        202 => "Percent Lifetime Remaining",
        220 => "Disk Shift",
        222 => "Loaded Hours",
        223 => "Load/Unload Retry Count",
        224 => "Load Friction",
        225 => "Load/Unload Cycle Count",
        226 => "Load-in Time",
        230 => "Drive Life Protection Status",
        231 => "SSD Life Left",
        232 => "Endurance Remaining",
        233 => "Media Wearout Indicator",
        234 => "Average Erase Count",
        235 => "Good Block Count",
        240 => "Head Flying Hours",
        241 => "Total LBAs Written",
        242 => "Total LBAs Read",
        246 => "Total Host Sector Writes",
        254 => "Free Fall Protection",
        _ => "Vendor Specific",
    }
}

/// A short plain-language explanation for the S.M.A.R.T. tab.
pub fn attribute_about(id: u8) -> &'static str {
    match id {
        5 => "Bad sectors the drive replaced with spare ones. Any rise means the surface is wearing; watch it closely.",
        9 => "Total time the drive has been powered on.",
        12 => "How many times the drive has been switched on.",
        187 => "Errors the drive could not correct when reading. Above zero is a warning sign.",
        188 => "Commands that timed out, often a cable or power issue.",
        190 | 194 => "The drive's temperature in °C (lowest byte of the raw value).",
        196 => "How many times sectors were moved to spare areas.",
        197 => "Sectors waiting to be checked because they could not be read reliably. They may become bad sectors.",
        198 => "Sectors that could not be read or fixed during offline scans.",
        199 => "Data transfer errors on the cable; usually a loose or poor SATA cable.",
        169 | 177 | 202 | 231 | 232 | 233 => "SSD wear: the normalized value counts down from 100 as the flash cells wear out.",
        241 | 242 | 246 => "Amount of data written or read, in the drive's own units (often 512-byte sectors).",
        _ => "A vendor-defined attribute. The normalized value going down toward the threshold means it is getting worse.",
    }
}

/// Parses SMART READ DATA (512 bytes) with its thresholds (512 bytes).
pub fn parse(data: &[u8], thresholds: &[u8], via: &'static str) -> AtaSmart {
    let mut attributes = Vec::new();
    for slot in 0..30 {
        let at = 2 + slot * 12;
        let id = data[at];
        if id == 0 {
            continue;
        }
        let threshold = (0..30)
            .map(|t| 2 + t * 12)
            .find(|&t| thresholds.get(t) == Some(&id))
            .and_then(|t| thresholds.get(t + 1).copied())
            .unwrap_or(0);
        let mut raw = 0u64;
        for (k, byte) in data[at + 5..at + 11].iter().enumerate() {
            raw |= (*byte as u64) << (8 * k);
        }
        attributes.push(Attribute {
            id,
            name: attribute_name(id),
            flags: u16::from_le_bytes([data[at + 1], data[at + 2]]),
            current: data[at + 3],
            worst: data[at + 4],
            threshold,
            raw,
        });
    }
    AtaSmart { attributes, via, self_test_status: data[363] }
}

fn ide_regs(buffer: &mut [u8], feature: u8, sector_number: u8) {
    // IDEREGS: features, sector count, sector number, cylinder low/high (SMART signature), drive/head, command.
    buffer[4] = feature;
    buffer[5] = 1;
    buffer[6] = sector_number;
    buffer[7] = 0x4F;
    buffer[8] = 0xC2;
    buffer[9] = 0xA0;
    buffer[10] = 0xB0;
}

fn smart_rcv(drive: &Drive, feature: u8) -> Option<Vec<u8>> {
    let mut input = vec![0u8; 33];
    input[0..4].copy_from_slice(&512u32.to_le_bytes());
    ide_regs(&mut input, feature, 1);
    let mut output = vec![0u8; 16 + 512];
    drive.query(SMART_RCV_DRIVE_DATA, &input, &mut output).ok()?;
    Some(output[16..].to_vec())
}

/// SCSI_PASS_THROUGH (56 bytes on 64-bit Windows) + 32 bytes of sense + data.
fn sat(drive: &Drive, cdb: [u8; 12], data_in: bool) -> Option<Vec<u8>> {
    const HEADER: usize = 56;
    const SENSE: usize = 32;
    let data_len = if data_in { 512 } else { 0 };
    let mut buffer = vec![0u8; HEADER + SENSE + data_len];
    buffer[0..2].copy_from_slice(&(HEADER as u16).to_le_bytes());
    buffer[6] = 12; // CDB length
    buffer[7] = SENSE as u8;
    buffer[8] = if data_in { 1 } else { 2 }; // SCSI_IOCTL_DATA_IN / UNSPECIFIED
    buffer[12..16].copy_from_slice(&(data_len as u32).to_le_bytes());
    buffer[16..20].copy_from_slice(&10u32.to_le_bytes()); // timeout in seconds
    buffer[24..32].copy_from_slice(&((HEADER + SENSE) as u64).to_le_bytes());
    buffer[32..36].copy_from_slice(&(HEADER as u32).to_le_bytes());
    buffer[36..48].copy_from_slice(&cdb);
    let input = buffer.clone();
    drive.query(IOCTL_SCSI_PASS_THROUGH, &input, &mut buffer).ok()?;
    if buffer[2] != 0 {
        return None; // SCSI status not GOOD: the bridge doesn't support it
    }
    Some(buffer[HEADER + SENSE..].to_vec())
}

/// ATA PASS-THROUGH(12) for a SMART command; PIO data-in when reading, non-data otherwise.
fn sat_cdb(feature: u8, lba_low: u8, data_in: bool) -> [u8; 12] {
    let (protocol, flags) = if data_in { (4u8, 0x0Eu8) } else { (3u8, 0x00u8) };
    [0xA1, protocol << 1, flags, feature, 1, lba_low, 0x4F, 0xC2, 0xA0, 0xB0, 0, 0]
}

/// Reads S.M.A.R.T. from a SATA or USB drive; None without administrator rights or support.
pub fn read(index: u32, bus: &str) -> Option<AtaSmart> {
    let drive = Drive::open_access(index, GENERIC_READ_WRITE).ok()?;
    let direct = || -> Option<AtaSmart> {
        let data = smart_rcv(&drive, READ_DATA)?;
        let thresholds = smart_rcv(&drive, READ_THRESHOLDS)?;
        let smart = parse(&data, &thresholds, "SATA");
        (!smart.attributes.is_empty()).then_some(smart)
    };
    let bridged = || -> Option<AtaSmart> {
        let data = sat(&drive, sat_cdb(READ_DATA, 1, true), true)?;
        let thresholds = sat(&drive, sat_cdb(READ_THRESHOLDS, 1, true), true)?;
        let smart = parse(&data, &thresholds, "USB (SAT)");
        (!smart.attributes.is_empty()).then_some(smart)
    };
    if bus == "USB" { bridged().or_else(direct) } else { direct().or_else(bridged) }
}

/// Starts the drive's own self-test: short (about 2 minutes) or extended (can take hours).
pub fn start_self_test(index: u32, via: &str, extended: bool) -> Result<(), String> {
    let drive = Drive::open_access(index, GENERIC_READ_WRITE).map_err(|_| "Administrator rights are needed to start a self-test.".to_string())?;
    let subcommand = if extended { 2 } else { 1 };
    if via.starts_with("USB") {
        sat(&drive, sat_cdb(EXECUTE_OFFLINE, subcommand, false), false).map(|_| ()).ok_or_else(|| "The USB enclosure refused the self-test command.".to_string())
    } else {
        let mut input = vec![0u8; 33];
        ide_regs(&mut input, EXECUTE_OFFLINE, subcommand);
        let mut output = vec![0u8; 17];
        drive.query(SMART_SEND_DRIVE_COMMAND, &input, &mut output).map(|_| ()).map_err(|e| format!("The drive refused the self-test command: {e}"))
    }
}

/// Reads the self-test execution status byte as (finished, percent done, description).
pub fn self_test_text(status: u8) -> (bool, u8, &'static str) {
    let remaining = (status & 0x0F) * 10;
    match status >> 4 {
        0x0 => (true, 100, "The last self-test completed without error."),
        0x1 => (true, 0, "The last self-test was aborted."),
        0x2 => (true, 0, "The last self-test was interrupted by a reset."),
        0x3 => (true, 0, "The last self-test hit a fatal error."),
        0x4 => (true, 0, "The last self-test failed (unknown element)."),
        0x5 => (true, 0, "The last self-test failed (electrical element)."),
        0x6 => (true, 0, "The last self-test failed (servo / seek element)."),
        0x7 => (true, 0, "The last self-test failed (read element)."),
        0x8 => (true, 0, "The last self-test failed (handling damage suspected)."),
        0xF => (false, 100u8.saturating_sub(remaining), "Self-test in progress."),
        _ => (true, 0, "Self-test status not reported."),
    }
}

impl AtaSmart {
    pub fn get(&self, id: u8) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.id == id)
    }
    pub fn celsius(&self) -> Option<i32> {
        self.get(194).or_else(|| self.get(190)).map(|a| a.count() as i32).filter(|t| (1..120).contains(t))
    }
    pub fn power_on_hours(&self) -> Option<u64> {
        self.get(9).map(|a| a.count())
    }
    pub fn power_cycles(&self) -> Option<u64> {
        self.get(12).map(|a| a.count())
    }
    /// SSD wear from the lowest normalized wear attribute that is present (100 = new).
    pub fn life_left(&self) -> Option<u8> {
        [169u8, 177, 202, 231, 232, 233].iter().filter_map(|id| self.get(*id)).map(|a| a.current.min(100)).min()
    }
    /// This app's health rule for ATA drives (estimated): bad-sector counters cost points; SSD wear caps it.
    pub fn health_percent(&self) -> u8 {
        let count = |id: u8| self.get(id).map(|a| a.count()).unwrap_or(0) as i64;
        let mut health = 100i64 - (count(5) * 2 + count(197) * 5 + count(198) * 5 + count(187) * 3).min(100);
        if let Some(life) = self.life_left() {
            health = health.min(life as i64);
        }
        if self.attributes.iter().any(|a| a.failing()) {
            health = health.min(5);
        }
        health.clamp(0, 100) as u8
    }
    /// Performance (estimated): CRC/timeout errors and pending sectors slow a drive down.
    pub fn performance_percent(&self) -> u8 {
        let count = |id: u8| self.get(id).map(|a| a.count()).unwrap_or(0) as i64;
        (100 - (count(199) / 10).min(20) - (count(188) / 10).min(20) - (count(197) * 2).min(40)).clamp(0, 100) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Vec<u8>, Vec<u8>) {
        let mut data = vec![0u8; 512];
        let mut thresholds = vec![0u8; 512];
        let mut put = |slot: usize, id: u8, current: u8, raw: u64, threshold: u8| {
            let at = 2 + slot * 12;
            data[at] = id;
            data[at + 3] = current;
            data[at + 4] = current;
            for k in 0..6 {
                data[at + 5 + k] = (raw >> (8 * k)) as u8;
            }
            thresholds[at] = id;
            thresholds[at + 1] = threshold;
        };
        put(0, 5, 100, 4, 10);
        put(1, 9, 99, 12_345, 0);
        put(2, 194, 66, 0x0028_0012_0034, 0);
        put(3, 197, 100, 1, 0);
        put(4, 231, 87, 87, 10);
        (data, thresholds)
    }

    #[test]
    fn parses_attributes_and_thresholds() {
        let (data, thresholds) = sample();
        let smart = parse(&data, &thresholds, "SATA");
        assert_eq!(smart.attributes.len(), 5);
        assert_eq!(smart.get(5).unwrap().threshold, 10);
        assert_eq!(smart.power_on_hours(), Some(12_345));
        assert_eq!(smart.celsius(), Some(0x34));
        assert_eq!(smart.life_left(), Some(87));
        // 100 − (4×2 + 1×5) = 87, capped by life 87.
        assert_eq!(smart.health_percent(), 87);
    }

    #[test]
    fn failing_attribute_caps_health() {
        let (mut data, thresholds) = sample();
        data[2 + 3] = 9; // reallocated sectors normalized value below its threshold of 10
        assert_eq!(parse(&data, &thresholds, "SATA").health_percent(), 5);
    }

    #[test]
    fn self_test_status_text() {
        assert_eq!(self_test_text(0x00).0, true);
        let (finished, percent, _) = self_test_text(0xF3);
        assert!(!finished);
        assert_eq!(percent, 70);
    }
}
