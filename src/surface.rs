//! Read-only drive tests: a surface read test across the whole drive and a random seek test.
//! They only read (never write) and need administrator rights to open the drive for reading.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::health::sys::Drive;

const GENERIC_READ: u32 = 0x8000_0000;
pub const CELLS: usize = 1000;
const ALIGN: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Waiting,
    Good,
    Slow,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SurfaceMode {
    /// Reads 1 MB at the start of every block: a quick picture of the whole drive.
    Quick,
    /// Reads every byte.
    Full,
}

#[derive(Clone, Debug)]
pub struct SurfaceState {
    pub drive: u32,
    pub mode: SurfaceMode,
    pub cells: Vec<Cell>,
    /// MB/s measured for each block.
    pub speeds: Vec<f32>,
    pub bytes_read: u64,
    pub bytes_total: u64,
    pub errors: Vec<u64>,
    pub seconds: f32,
    pub finished: bool,
    pub failure: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SeekState {
    pub drive: u32,
    pub reads: u64,
    pub errors: u64,
    pub seconds: f32,
    pub latencies_us: Vec<u32>,
    pub finished: bool,
    pub failure: Option<String>,
}

impl SeekState {
    pub fn iops(&self) -> f64 {
        if self.seconds > 0.0 { self.reads as f64 / self.seconds as f64 } else { 0.0 }
    }
    /// (average, minimum, maximum, 95th percentile) in milliseconds.
    pub fn latency_ms(&self) -> Option<(f64, f64, f64, f64)> {
        if self.latencies_us.is_empty() {
            return None;
        }
        let mut sorted = self.latencies_us.clone();
        sorted.sort_unstable();
        let avg = sorted.iter().map(|&v| v as f64).sum::<f64>() / sorted.len() as f64;
        let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)] as f64;
        Some((avg / 1000.0, sorted[0] as f64 / 1000.0, *sorted.last().unwrap() as f64 / 1000.0, p95 / 1000.0))
    }
}

pub struct Running<T> {
    pub state: Arc<Mutex<T>>,
    pub cancel: Arc<AtomicBool>,
}

impl<T: Clone> Running<T> {
    pub fn snapshot(&self) -> Option<T> {
        self.state.lock().ok().map(|s| s.clone())
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A sector-aligned buffer (raw drive reads need aligned offsets, lengths and memory).
struct Aligned {
    storage: Vec<u8>,
    offset: usize,
    len: usize,
}

impl Aligned {
    fn new(len: usize) -> Aligned {
        let storage = vec![0u8; len + ALIGN];
        let offset = storage.as_ptr().align_offset(ALIGN);
        Aligned { storage, offset, len }
    }
    fn slice(&mut self, len: usize) -> &mut [u8] {
        &mut self.storage[self.offset..self.offset + len.min(self.len)]
    }
}

fn open(index: u32) -> Result<Drive, String> {
    Drive::open_access(index, GENERIC_READ).map_err(|_| "Reading the drive directly needs administrator rights. Use \"Restart as Administrator\".".to_string())
}

pub fn start_surface(index: u32, size: u64, mode: SurfaceMode, repaint: impl Fn() + Send + 'static) -> Running<SurfaceState> {
    let state = Arc::new(Mutex::new(SurfaceState {
        drive: index,
        mode,
        cells: vec![Cell::Waiting; CELLS],
        speeds: vec![0.0; CELLS],
        bytes_read: 0,
        bytes_total: size,
        errors: Vec::new(),
        seconds: 0.0,
        finished: false,
        failure: None,
    }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (shared, stop) = (state.clone(), cancel.clone());
    std::thread::spawn(move || {
        let finish = |failure: Option<String>| {
            if let Ok(mut s) = shared.lock() {
                s.finished = true;
                s.failure = failure;
            }
            repaint();
        };
        let drive = match open(index) {
            Ok(d) => d,
            Err(e) => return finish(Some(e)),
        };
        let started = Instant::now();
        let cell_size = (size / CELLS as u64) / ALIGN as u64 * ALIGN as u64;
        if cell_size == 0 {
            return finish(Some("The drive is too small to test.".into()));
        }
        let chunk = 4 * 1024 * 1024usize;
        let mut buffer = Aligned::new(chunk);
        for cell in 0..CELLS {
            if stop.load(Ordering::Relaxed) {
                return finish(Some("Stopped.".into()));
            }
            let start = cell as u64 * cell_size;
            let span = match mode {
                SurfaceMode::Quick => (1024 * 1024u64).min(cell_size),
                SurfaceMode::Full => cell_size,
            };
            let cell_started = Instant::now();
            let mut done = 0u64;
            let mut failed = false;
            while done < span {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let want = ((span - done) as usize).min(chunk);
                match drive.read_at(buffer.slice(want), start + done) {
                    Ok(n) if n > 0 => done += n as u64,
                    _ => {
                        failed = true;
                        if let Ok(mut s) = shared.lock() {
                            s.errors.push(start + done);
                        }
                        done += want as u64; // skip the unreadable piece and carry on
                    }
                }
            }
            let secs = cell_started.elapsed().as_secs_f32().max(1e-4);
            let speed = done as f32 / secs / 1024.0 / 1024.0;
            if let Ok(mut s) = shared.lock() {
                s.speeds[cell] = speed;
                s.cells[cell] = if failed { Cell::Error } else { Cell::Good };
                s.bytes_read += done;
                s.seconds = started.elapsed().as_secs_f32();
            }
            if cell % 5 == 0 {
                repaint();
            }
        }
        // Mark blocks much slower than the typical speed.
        if let Ok(mut s) = shared.lock() {
            let mut good: Vec<f32> = s.cells.iter().zip(&s.speeds).filter(|(c, _)| **c == Cell::Good).map(|(_, v)| *v).collect();
            good.sort_by(|a, b| a.total_cmp(b));
            if let Some(median) = good.get(good.len() / 2).copied() {
                for i in 0..CELLS {
                    if s.cells[i] == Cell::Good && s.speeds[i] < median / 5.0 {
                        s.cells[i] = Cell::Slow;
                    }
                }
            }
        }
        finish(None);
    });
    Running { state, cancel }
}

pub fn start_seek(index: u32, size: u64, seconds: f32, repaint: impl Fn() + Send + 'static) -> Running<SeekState> {
    let state = Arc::new(Mutex::new(SeekState { drive: index, ..Default::default() }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (shared, stop) = (state.clone(), cancel.clone());
    std::thread::spawn(move || {
        let finish = |failure: Option<String>| {
            if let Ok(mut s) = shared.lock() {
                s.finished = true;
                s.failure = failure;
            }
            repaint();
        };
        let drive = match open(index) {
            Ok(d) => d,
            Err(e) => return finish(Some(e)),
        };
        let blocks = size / ALIGN as u64;
        if blocks < 2 {
            return finish(Some("The drive is too small to test.".into()));
        }
        let mut buffer = Aligned::new(ALIGN);
        // xorshift: fast, good enough to spread reads over the drive.
        let mut seed = 0x9E37_79B9_7F4A_7C15u64 ^ size;
        let started = Instant::now();
        let mut last_report = Instant::now();
        while started.elapsed().as_secs_f32() < seconds && !stop.load(Ordering::Relaxed) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let offset = (seed % blocks) * ALIGN as u64;
            let t = Instant::now();
            let ok = matches!(drive.read_at(buffer.slice(ALIGN), offset), Ok(n) if n > 0);
            let micros = t.elapsed().as_micros().min(u32::MAX as u128) as u32;
            if let Ok(mut s) = shared.lock() {
                s.reads += 1;
                if ok {
                    s.latencies_us.push(micros);
                } else {
                    s.errors += 1;
                }
                s.seconds = started.elapsed().as_secs_f32();
            }
            if last_report.elapsed().as_millis() > 200 {
                repaint();
                last_report = Instant::now();
            }
        }
        finish(None);
    });
    Running { state, cancel }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_buffers_are_aligned() {
        let mut b = Aligned::new(8192);
        let slice = b.slice(4096);
        assert_eq!(slice.as_ptr() as usize % ALIGN, 0);
        assert_eq!(slice.len(), 4096);
    }

    #[test]
    fn seek_statistics() {
        let s = SeekState { reads: 4, seconds: 2.0, latencies_us: vec![100, 200, 300, 400], ..Default::default() };
        assert_eq!(s.iops(), 2.0);
        let (avg, min, max, _) = s.latency_ms().unwrap();
        assert!((avg - 0.25).abs() < 1e-9);
        assert_eq!((min, max), (0.1, 0.4));
    }
}
