//! Notices drives being plugged in, removed, or getting new volumes, so the program can read the
//! disks again by itself. Every 1.5 s it compares the drive letters in use and the physical drives
//! that can be opened (with no access rights, as queries only); a change counts once it has held for
//! one more check, so a drive that is still settling is read once, not several times.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const CHECK_EVERY: Duration = Duration::from_millis(1500);

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// What drives the system shows right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    /// One bit per drive letter in use (A = bit 0).
    pub letters: u32,
    /// The \\.\PhysicalDriveN numbers that exist.
    pub physical: Vec<u32>,
}

impl Signature {
    pub fn now() -> Signature {
        Signature { letters: logical_drives(), physical: physical_drives() }
    }

    /// A short description of what changed from `before`, for the notice and the event log.
    pub fn describe_change(&self, before: &Signature) -> String {
        let added = self.physical.iter().filter(|n| !before.physical.contains(n)).count();
        let removed = before.physical.iter().filter(|n| !self.physical.contains(n)).count();
        let letters = |mask: u32| -> Vec<String> { (0..26).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:", (b'A' + i as u8) as char)).collect() };
        let new_letters = letters(self.letters & !before.letters);
        let gone_letters = letters(before.letters & !self.letters);
        let mut parts = Vec::new();
        match added {
            0 => {}
            1 => parts.push("a drive was connected".to_string()),
            n => parts.push(format!("{n} drives were connected")),
        }
        match removed {
            0 => {}
            1 => parts.push("a drive was removed".to_string()),
            n => parts.push(format!("{n} drives were removed")),
        }
        if !new_letters.is_empty() {
            parts.push(format!("{} appeared", new_letters.join(" ")));
        }
        if !gone_letters.is_empty() {
            parts.push(format!("{} went away", gone_letters.join(" ")));
        }
        if parts.is_empty() {
            return "Drives changed".into();
        }
        let mut text = parts.join(", ");
        text[..1].make_ascii_uppercase();
        text
    }
}

/// Goes up by one each time the drives change; compare it with the last value seen.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Starts watching in the background. `on_change` runs (on the watcher's thread) with a description
/// each time the drives change.
pub fn start(on_change: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        let mut settled = Signature::now();
        let mut candidate: Option<Signature> = None;
        loop {
            std::thread::sleep(CHECK_EVERY);
            let current = Signature::now();
            if current == settled {
                candidate = None;
                continue;
            }
            if candidate.as_ref() == Some(&current) {
                let description = current.describe_change(&settled);
                settled = current;
                candidate = None;
                GENERATION.fetch_add(1, Ordering::Relaxed);
                on_change(description);
            } else {
                candidate = Some(current);
            }
        }
    });
}

fn logical_drives() -> u32 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalDrives() -> u32;
        }
        unsafe { GetLogicalDrives() }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Physical drive numbers, stopping after eight missing numbers in a row (as the health monitor does).
fn physical_drives() -> Vec<u32> {
    let mut found = Vec::new();
    let mut misses = 0;
    for index in 0..64 {
        if drive_exists(index) {
            found.push(index);
            misses = 0;
        } else {
            misses += 1;
            if misses >= 8 {
                break;
            }
        }
    }
    found
}

fn drive_exists(index: u32) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().access_mode(0).share_mode(3).open(format!(r"\\.\PhysicalDrive{index}")).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = index;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_what_changed() {
        let before = Signature { letters: 0b0100, physical: vec![0, 1] };
        let plugged = Signature { letters: 0b1000_0100, physical: vec![0, 1, 2] };
        assert_eq!(plugged.describe_change(&before), "A drive was connected, H: appeared");
        assert_eq!(before.describe_change(&plugged), "A drive was removed, H: went away");
        assert_eq!(before.describe_change(&before), "Drives changed");
    }

    #[test]
    #[ignore = "reads this computer's drives"]
    fn sees_this_computers_drives() {
        let now = Signature::now();
        println!("{now:?}");
        assert!(!now.physical.is_empty() && now.letters != 0);
        assert_eq!(now, Signature::now(), "nothing changes between two quick looks");
    }
}
