//! Disk Analyzer scanning: a read-only walk that builds a folder tree with sizes, plus the
//! largest files and file types. Moving items to the Recycle Bin is the only change it can make,
//! and only when the person asks for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const TOP_FILES: usize = 25;
const TOP_TYPES: usize = 10;
/// Files kept by name in each folder; the rest are summed into one "smaller files" entry.
const FILES_PER_FOLDER: usize = 12;

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub size: u64,
    pub files: u64,
    pub is_dir: bool,
    /// A summary of many small files rather than a real file or folder.
    pub is_group: bool,
    /// Largest first.
    pub children: Vec<Node>,
}

impl Node {
    pub fn at(&self, path: &[usize]) -> Option<&Node> {
        let mut node = self;
        for &index in path {
            node = node.children.get(index)?;
        }
        Some(node)
    }

    /// Removes the node at `path` and takes its size and file count off every folder above it.
    pub fn remove(&mut self, path: &[usize]) -> Option<Node> {
        let (&last, parents) = path.split_last()?;
        let removed = {
            let mut node = &mut *self;
            for &index in parents {
                node = node.children.get_mut(index)?;
            }
            if last >= node.children.len() {
                return None;
            }
            node.children.remove(last)
        };
        let mut node = &mut *self;
        node.size = node.size.saturating_sub(removed.size);
        node.files = node.files.saturating_sub(removed.files);
        for &index in parents {
            node = &mut node.children[index];
            node.size = node.size.saturating_sub(removed.size);
            node.files = node.files.saturating_sub(removed.files);
        }
        Some(removed)
    }

    /// Takes one removed file of `size` off the "smaller files" summary in the folder at `folder`
    /// and off every folder above it.
    pub fn subtract_from_group(&mut self, folder: &[usize], size: u64) {
        let mut node = &mut *self;
        node.size = node.size.saturating_sub(size);
        node.files = node.files.saturating_sub(1);
        for &index in folder {
            let Some(next) = node.children.get_mut(index) else { return };
            node = next;
            node.size = node.size.saturating_sub(size);
            node.files = node.files.saturating_sub(1);
        }
        if let Some(position) = node.children.iter().position(|c| c.is_group) {
            let group = &mut node.children[position];
            group.size = group.size.saturating_sub(size);
            group.files = group.files.saturating_sub(1);
            if group.files == 0 {
                node.children.remove(position);
            }
        }
    }

    /// The full path on disk of the node at `path`, starting from `root`.
    pub fn full_path(&self, root: &Path, path: &[usize]) -> PathBuf {
        let mut out = root.to_path_buf();
        let mut node = self;
        for &index in path {
            node = &node.children[index];
            out.push(&node.name);
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanResult {
    pub root: Node,
    pub folder_count: u64,
    pub skipped: u64,
    pub largest_files: Vec<(PathBuf, u64)>,
    /// Extension (lower case, "(none)" without one), total bytes, file count.
    pub types: Vec<(String, u64, u64)>,
    pub cancelled: bool,
}

/// Shared counters the window reads while the scan runs.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
    /// The top-level folders finished so far, so the chart can grow while scanning.
    pub partial: Mutex<Vec<Node>>,
}

struct Walk<'a> {
    progress: &'a Progress,
    folders: u64,
    skipped: u64,
    largest: Vec<(PathBuf, u64)>,
    types: HashMap<String, (u64, u64)>,
}

pub fn scan(root: &Path, progress: &Arc<Progress>) -> ScanResult {
    let mut walk = Walk { progress, folders: 0, skipped: 0, largest: Vec::new(), types: HashMap::new() };
    let name = root.display().to_string();
    let mut node = walk.folder(root, name, true);
    node.is_dir = true;

    walk.largest.sort_by(|a, b| b.1.cmp(&a.1));
    let mut types: Vec<(String, u64, u64)> = walk.types.into_iter().map(|(k, (b, f))| (k, b, f)).collect();
    types.sort_by(|a, b| b.1.cmp(&a.1));
    types.truncate(TOP_TYPES);
    ScanResult {
        root: node,
        folder_count: walk.folders,
        skipped: walk.skipped,
        largest_files: walk.largest,
        types,
        cancelled: progress.cancel.load(Ordering::Relaxed),
    }
}

impl Walk<'_> {
    fn folder(&mut self, dir: &Path, name: String, top: bool) -> Node {
        let mut node = Node { name, is_dir: true, ..Default::default() };
        let Ok(entries) = std::fs::read_dir(dir) else {
            self.skipped += 1;
            return node;
        };
        let mut files: Vec<Node> = Vec::new();
        for entry in entries.flatten() {
            if self.progress.cancel.load(Ordering::Relaxed) {
                break;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                self.skipped += 1;
                continue;
            };
            let child_name = entry.file_name().to_string_lossy().to_string();
            if meta.is_dir() && !is_link(&meta) {
                self.folders += 1;
                let child = self.folder(&path, child_name, false);
                node.size += child.size;
                node.files += child.files;
                node.children.push(child);
                if top {
                    let mut partial = self.progress.partial.lock().unwrap_or_else(|e| e.into_inner());
                    partial.push(Node { children: Vec::new(), ..node.children.last().cloned().unwrap_or_default() });
                }
            } else if meta.is_file() {
                let size = meta.len();
                self.count_file(&path, size);
                node.size += size;
                node.files += 1;
                files.push(Node { name: child_name, size, files: 1, ..Default::default() });
            }
        }
        files.sort_by(|a, b| b.size.cmp(&a.size));
        if files.len() > FILES_PER_FOLDER {
            let rest = files.split_off(FILES_PER_FOLDER);
            let size: u64 = rest.iter().map(|f| f.size).sum();
            files.push(Node {
                name: format!("{} smaller files", rest.len()),
                size,
                files: rest.len() as u64,
                is_group: true,
                ..Default::default()
            });
        }
        node.children.extend(files);
        node.children.sort_by(|a, b| b.size.cmp(&a.size));
        node
    }

    fn count_file(&mut self, path: &Path, size: u64) {
        self.progress.files.fetch_add(1, Ordering::Relaxed);
        self.progress.bytes.fetch_add(size, Ordering::Relaxed);
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
            .unwrap_or_else(|| "(none)".to_string());
        let slot = self.types.entry(ext).or_default();
        slot.0 += size;
        slot.1 += 1;

        let smallest_kept = self.largest.iter().map(|e| e.1).min().unwrap_or(0);
        if self.largest.len() < TOP_FILES || size > smallest_kept {
            self.largest.push((path.to_path_buf(), size));
            if self.largest.len() > TOP_FILES {
                if let Some(index) = self.largest.iter().enumerate().min_by_key(|(_, e)| e.1).map(|(i, _)| i) {
                    self.largest.swap_remove(index);
                }
            }
        }
    }
}

/// Junctions and symbolic links are not followed, so nothing is counted twice or loops.
fn is_link(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Places Windows itself relies on; the analyzer never offers to recycle them.
pub fn is_protected_path(path: &Path) -> bool {
    let text = path.display().to_string().to_ascii_lowercase().replace('/', "\\");
    let trimmed = text.trim_end_matches('\\');
    if trimmed.len() <= 2 {
        return true;
    }
    let after_drive = trimmed.get(2..).unwrap_or("");
    let first = after_drive.trim_start_matches('\\').split('\\').next().unwrap_or("");
    let depth = after_drive.trim_start_matches('\\').split('\\').count();
    let system_roots = ["windows", "program files", "program files (x86)", "programdata", "$recycle.bin", "system volume information", "recovery", "boot"];
    let user_roots = ["users"];
    system_roots.contains(&first) || (user_roots.contains(&first) && depth <= 2)
}

/// Moves a file or folder to the Recycle Bin, so it can still be restored.
pub fn recycle(path: &Path, is_dir: bool) -> Result<(), String> {
    if is_protected_path(path) {
        return Err(format!("{} is protected and was not moved.", path.display()));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let quoted = format!("'{}'", path.display().to_string().replace('\'', "''"));
        let call = if is_dir { "DeleteDirectory" } else { "DeleteFile" };
        let script = format!(
            "$ErrorActionPreference='Stop'; Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::{call}({quoted}, 'OnlyErrorDialogs', 'SendToRecycleBin')"
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("could not start PowerShell: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            Err(err.lines().find(|l| !l.trim().is_empty()).unwrap_or("unknown error").trim().to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = is_dir;
        Err("Only available on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_tree_with_sizes() {
        let root = std::env::temp_dir().join(format!("partition-studio-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("big/inner")).unwrap();
        std::fs::create_dir_all(root.join("small")).unwrap();
        std::fs::write(root.join("big/inner/movie.mp4"), vec![0u8; 5000]).unwrap();
        std::fs::write(root.join("big/notes.txt"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join("small/a.txt"), vec![0u8; 200]).unwrap();
        std::fs::write(root.join("loose.bin"), vec![0u8; 300]).unwrap();

        let mut result = scan(&root, &Arc::new(Progress::default()));
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(result.root.size, 6500);
        assert_eq!(result.root.files, 4);
        assert_eq!(result.root.children[0].name, "big");
        assert_eq!(result.root.at(&[0, 0]).unwrap().name, "inner");
        assert_eq!(result.largest_files[0].1, 5000);
        assert_eq!(result.types[0].0, ".mp4");

        let removed = result.root.remove(&[0, 0]).unwrap();
        assert_eq!(removed.size, 5000);
        assert_eq!(result.root.size, 1500);
        assert_eq!(result.root.children[0].size, 1000);
    }

    #[test]
    fn many_small_files_are_grouped() {
        let root = std::env::temp_dir().join(format!("partition-studio-group-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..20 {
            std::fs::write(root.join(format!("f{i}.dat")), vec![0u8; 10 + i]).unwrap();
        }
        let result = scan(&root, &Arc::new(Progress::default()));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(result.root.children.len(), FILES_PER_FOLDER + 1);
        assert!(result.root.children.iter().any(|c| c.is_group && c.files == 8));

        let mut root = result.root;
        let total = root.size;
        root.subtract_from_group(&[], 10);
        let group = root.children.iter().find(|c| c.is_group).unwrap();
        assert_eq!(group.files, 7);
        assert_eq!(root.size, total - 10);
    }

    #[test]
    fn system_places_are_protected() {
        assert!(is_protected_path(Path::new("C:\\")));
        assert!(is_protected_path(Path::new("C:\\Windows\\System32")));
        assert!(is_protected_path(Path::new("C:\\Users\\someone")));
        assert!(!is_protected_path(Path::new("C:\\Users\\someone\\Downloads")));
        assert!(!is_protected_path(Path::new("D:\\Games\\Old")));
    }
}
