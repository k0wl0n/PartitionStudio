//! Installing and removing the program. The same program file is its own installer: named
//! "…Setup.exe" (or started with `--setup`) it copies itself into a program folder and adds shortcuts,
//! the Start with Windows entry and the Apps & features entry; started with `--uninstall` (which is what
//! Apps & features does) it takes all of that away again.

use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Partition Studio";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE_NAME: &str = "partition-studio.exe";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PartitionStudio";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Partition Studio";
const SHORTCUT: &str = "Partition Studio.lnk";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// In the person's own app data; no administrator rights needed.
    CurrentUser,
    /// In Program Files for everyone on the PC; needs administrator rights.
    AllUsers,
}

impl Scope {
    pub fn folder(self) -> Option<PathBuf> {
        let base = match self {
            Scope::CurrentUser => PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs"),
            Scope::AllUsers => PathBuf::from(std::env::var_os("ProgramFiles")?),
        };
        Some(base.join(APP_NAME))
    }

    fn uninstall_key(self) -> String {
        match self {
            Scope::CurrentUser => format!(r"HKCU\{UNINSTALL_KEY}"),
            Scope::AllUsers => format!(r"HKLM\{UNINSTALL_KEY}"),
        }
    }

    pub fn needs_admin(self) -> bool {
        self == Scope::AllUsers
    }
}

/// What the installer was asked to do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub scope: Scope,
    pub start_menu: bool,
    pub desktop: bool,
    pub start_with_windows: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { scope: Scope::CurrentUser, start_menu: true, desktop: true, start_with_windows: false }
    }
}

/// An existing installation, from its Apps & features entry.
#[derive(Clone, Debug)]
pub struct Installed {
    pub scope: Scope,
    pub folder: PathBuf,
    pub version: String,
}

impl Installed {
    pub fn exe(&self) -> PathBuf {
        self.folder.join(EXE_NAME)
    }
}

/// Whether this program file was named as an installer ("…Setup.exe", "…Install….exe").
pub fn named_as_installer() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    (stem.contains("setup") || stem.contains("install")) && !stem.contains("uninstall")
}

/// Whether this program file was named as an uninstaller.
pub fn named_as_uninstaller() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .map(|stem| stem.contains("uninstall"))
        .unwrap_or(false)
}

pub fn installed() -> Option<Installed> {
    [Scope::CurrentUser, Scope::AllUsers].into_iter().find_map(|scope| {
        let key = scope.uninstall_key();
        let folder = reg_value(&key, "InstallLocation")?;
        let version = reg_value(&key, "DisplayVersion").unwrap_or_default();
        Some(Installed { scope, folder: PathBuf::from(folder), version })
    })
}

/// The installation this uninstaller belongs to: its registered entry, or else the folder it runs from.
pub fn installation_to_remove() -> Option<Installed> {
    if let Some(found) = installed() {
        return Some(found);
    }
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?.to_path_buf();
    // Only a folder the installer made counts; never a download or build folder.
    if folder.file_name().map(|n| n != APP_NAME).unwrap_or(true) {
        return None;
    }
    let in_program_files = std::env::var_os("ProgramFiles").map(|p| folder.starts_with(p)).unwrap_or(false);
    let scope = if in_program_files { Scope::AllUsers } else { Scope::CurrentUser };
    Some(Installed { scope, folder, version: VERSION.into() })
}

pub fn program_size(source: &Path) -> u64 {
    std::fs::metadata(source).map(|m| m.len()).unwrap_or(0)
}

/// Installs this program file (`source`) as the plan says. Returns what was done, line by line.
pub fn install(plan: &Plan, source: &Path) -> Result<Vec<String>, String> {
    let folder = plan.scope.folder().ok_or("Windows didn't say where programs go.")?;
    let mut done = Vec::new();
    stop_running(&folder);
    let exe = copy_program(source, &folder)?;
    done.push(format!("Copied the program to {}", folder.display()));

    let shortcuts = shortcut_script(plan, &exe);
    if !shortcuts.is_empty() {
        powershell(&shortcuts).map_err(|e| format!("The shortcuts couldn't be made: {e}"))?;
        if plan.start_menu {
            done.push("Added Partition Studio to the Start menu".into());
        }
        if plan.desktop {
            done.push("Added a desktop shortcut".into());
        }
    }

    if plan.start_with_windows {
        let command = format!("\"{}\" --background", exe.display());
        if reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &command, "/f"]) {
            done.push("Starts with Windows, watching your drives from the notification area".into());
        }
    } else if run_entry_points_into(&folder) {
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }

    register(plan.scope, &folder, &exe)?;
    done.push("Added to Apps & features, where it can be uninstalled".into());
    Ok(done)
}

/// Copies the program into `folder`. A copy that is still running is moved aside first, since
/// Windows won't overwrite a running program but does let it be renamed.
pub fn copy_program(source: &Path, folder: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("The folder {} couldn't be made: {e}", folder.display()))?;
    let target = folder.join(EXE_NAME);
    remove_moved_aside(folder);
    if same_file(source, &target) {
        return Ok(target);
    }
    if target.exists() && std::fs::remove_file(&target).is_err() {
        let aside = (1..1000).map(|n| folder.join(format!("partition-studio.old-{n}.exe"))).find(|p| !p.exists());
        if let Some(aside) = aside {
            std::fs::rename(&target, &aside).map_err(|_| "The installed copy is in use. Close Partition Studio (also in the notification area) and try again.".to_string())?;
        }
    }
    std::fs::copy(source, &target).map_err(|e| format!("The program couldn't be copied: {e}"))?;
    Ok(target)
}

/// Removes everything `install` added. `remove_data` also deletes settings, the event log and
/// temperature history. The program file this runs from is left for `schedule_folder_removal`.
pub fn uninstall(installation: &Installed, remove_data: bool) -> Result<Vec<String>, String> {
    let folder = &installation.folder;
    let mut done = Vec::new();
    stop_running(folder);

    let _ = powershell(&remove_shortcuts_script());
    done.push("Removed the Start menu and desktop shortcuts".into());

    if run_entry_points_into(folder) {
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
        done.push("No longer starts with Windows".into());
    }

    let key = installation.scope.uninstall_key();
    if reg(&["query", &key]) && !reg(&["delete", &key, "/f"]) {
        return Err("The Apps & features entry couldn't be removed. Try again as administrator.".into());
    }
    done.push("Removed from Apps & features".into());

    if remove_data {
        if let Some(data) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(APP_NAME)) {
            if data.exists() {
                std::fs::remove_dir_all(&data).map_err(|e| format!("Your settings folder couldn't be deleted: {e}"))?;
            }
        }
        done.push("Deleted settings, the event log and temperature history".into());
    } else {
        done.push("Kept your settings and history".into());
    }

    let keep = std::env::current_exe().ok();
    remove_program_files(folder, keep.as_deref())?;
    done.push(format!("Removed the program from {}", folder.display()));
    Ok(done)
}

/// Deletes the program's own files from `folder` (never anything else), then the folder if it's empty.
pub fn remove_program_files(folder: &Path, keep: Option<&Path>) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Ok(()) };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_program_file(&path) || keep.map(|k| same_file(k, &path)).unwrap_or(false) {
            continue;
        }
        if std::fs::remove_file(&path).is_err() {
            // A copy still running (as administrator, for example) can only be moved aside; it's removed later.
            let _ = std::fs::rename(&path, path.with_extension("delete-me"));
        }
    }
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

/// The uninstaller can't delete the file it runs from, so a short-lived command does it a moment after
/// this program has closed. Only our own program file and the then-empty folder are removed.
pub fn schedule_folder_removal(folder: &Path) {
    let Ok(exe) = std::env::current_exe() else { return };
    if !exe.starts_with(folder) || folder.file_name().map(|n| n != APP_NAME).unwrap_or(true) {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let line = format!("/C \"ping 127.0.0.1 -n 4 >NUL & del /F /Q \"{}\" & rmdir \"{}\"\"", exe.display(), folder.display());
        let _ = std::process::Command::new("cmd.exe").raw_arg(line).creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS).spawn();
    }
}

/// Starts the installed program and doesn't wait for it.
pub fn launch(exe: &Path) {
    let _ = std::process::Command::new(exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn();
}

fn is_program_file(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.starts_with("partition-studio") && (name.ends_with(".exe") || name.ends_with(".delete-me"))
}

fn remove_moved_aside(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("partition-studio.old-") || name.ends_with(".delete-me") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn register(scope: Scope, folder: &Path, exe: &Path) -> Result<(), String> {
    let key = scope.uninstall_key();
    let exe_text = exe.display().to_string();
    let size_kb = (program_size(exe) / 1024).to_string();
    let uninstall = format!("\"{exe_text}\" --uninstall");
    let quiet = format!("\"{exe_text}\" --uninstall --quiet");
    let folder_text = folder.display().to_string();
    let values: [(&str, &str, &str); 9] = [
        ("DisplayName", "REG_SZ", APP_NAME),
        ("DisplayVersion", "REG_SZ", VERSION),
        ("Publisher", "REG_SZ", APP_NAME),
        ("DisplayIcon", "REG_SZ", &exe_text),
        ("InstallLocation", "REG_SZ", &folder_text),
        ("UninstallString", "REG_SZ", &uninstall),
        ("QuietUninstallString", "REG_SZ", &quiet),
        ("EstimatedSize", "REG_DWORD", &size_kb),
        ("NoModify", "REG_DWORD", "1"),
    ];
    for (name, kind, data) in values {
        if !reg(&["add", &key, "/v", name, "/t", kind, "/d", data, "/f"]) {
            return Err("Windows didn't accept the Apps & features entry. Installing for everyone needs administrator rights.".into());
        }
    }
    reg(&["add", &key, "/v", "NoRepair", "/t", "REG_DWORD", "/d", "1", "/f"]);
    Ok(())
}

fn run_entry_points_into(folder: &Path) -> bool {
    reg_value(RUN_KEY, RUN_VALUE)
        .map(|command| command.to_lowercase().contains(&folder.display().to_string().to_lowercase()))
        .unwrap_or(false)
}

fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn shortcut_script(plan: &Plan, exe: &Path) -> String {
    let (programs, desktop) = match plan.scope {
        Scope::CurrentUser => ("Programs", "Desktop"),
        Scope::AllUsers => ("CommonPrograms", "CommonDesktopDirectory"),
    };
    let mut places = Vec::new();
    if plan.start_menu {
        places.push(programs);
    }
    if plan.desktop {
        places.push(desktop);
    }
    if places.is_empty() {
        return String::new();
    }
    let exe_text = exe.display().to_string();
    let dir = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let mut script = String::from("$ErrorActionPreference = 'Stop'; $w = New-Object -ComObject WScript.Shell; ");
    for place in places {
        script.push_str(&format!(
            "$s = $w.CreateShortcut((Join-Path ([Environment]::GetFolderPath('{place}')) {link})); $s.TargetPath = {exe}; $s.WorkingDirectory = {dir}; $s.Description = 'Partitions, disk space and drive health'; $s.Save(); ",
            link = ps_quote(SHORTCUT),
            exe = ps_quote(&exe_text),
            dir = ps_quote(&dir),
        ));
    }
    script
}

fn remove_shortcuts_script() -> String {
    ["Programs", "Desktop", "CommonPrograms", "CommonDesktopDirectory"]
        .iter()
        .map(|place| format!("Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('{place}')) {}) -Force -ErrorAction SilentlyContinue; ", ps_quote(SHORTCUT)))
        .collect()
}

/// Closes copies of the program running from `folder` (other than this one) so they can be replaced.
fn stop_running(folder: &Path) {
    let mut prefix = folder.display().to_string();
    if !prefix.ends_with('\\') {
        prefix.push('\\');
    }
    let script = format!(
        "Get-Process -Name 'partition-studio' -ErrorAction SilentlyContinue | Where-Object {{ $_.Id -ne {pid} -and $_.Path -and $_.Path.StartsWith({prefix}, [StringComparison]::OrdinalIgnoreCase) }} | Stop-Process -Force -ErrorAction SilentlyContinue",
        pid = std::process::id(),
        prefix = ps_quote(&prefix),
    );
    let _ = powershell(&script);
    std::thread::sleep(std::time::Duration::from_millis(300));
}

fn powershell(script: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("PowerShell failed").trim().to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = script;
        Err("Only available on Windows.".into())
    }
}

fn reg_output(args: &[&str]) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("reg.exe").args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        None
    }
}

fn reg(args: &[&str]) -> bool {
    reg_output(args).is_some()
}

/// One value of a registry key, read with `reg query` ("    Name    REG_SZ    data").
fn reg_value(key: &str, name: &str) -> Option<String> {
    let text = reg_output(&["query", key, "/v", name])?;
    parse_reg_value(&text, name)
}

fn parse_reg_value(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix(name)?.trim_start();
        let (kind, data) = rest.split_once(char::is_whitespace)?;
        kind.starts_with("REG_").then(|| data.trim().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_reg_query_output() {
        let text = "\r\nHKEY_CURRENT_USER\\Software\\X\r\n    InstallLocation    REG_SZ    C:\\Users\\me\\AppData\\Local\\Programs\\Partition Studio\r\n\r\n";
        assert_eq!(parse_reg_value(text, "InstallLocation").as_deref(), Some(r"C:\Users\me\AppData\Local\Programs\Partition Studio"));
        assert_eq!(parse_reg_value(text, "DisplayVersion"), None);
    }

    #[test]
    fn copies_and_removes_only_its_own_files() {
        let root = std::env::temp_dir().join(format!("ps-setup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let source = root.join("PartitionStudio-Setup.exe");
        let folder = root.join(APP_NAME);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&source, b"program").unwrap();

        let exe = copy_program(&source, &folder).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"program");
        // Installing again over an existing copy replaces it.
        std::fs::write(&source, b"newer").unwrap();
        copy_program(&source, &folder).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"newer");

        std::fs::write(folder.join("someone-elses.txt"), b"keep").unwrap();
        remove_program_files(&folder, None).unwrap();
        assert!(!exe.exists());
        assert!(folder.join("someone-elses.txt").exists(), "files that aren't ours are left alone");

        std::fs::remove_file(folder.join("someone-elses.txt")).unwrap();
        remove_program_files(&folder, None).unwrap();
        assert!(!folder.exists(), "the emptied folder is removed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shortcuts_follow_the_plan() {
        let exe = Path::new(r"C:\Programs\Partition Studio\partition-studio.exe");
        let none = Plan { start_menu: false, desktop: false, ..Plan::default() };
        assert!(shortcut_script(&none, exe).is_empty());
        let everyone = Plan { scope: Scope::AllUsers, desktop: false, ..Plan::default() };
        let script = shortcut_script(&everyone, exe);
        assert!(script.contains("'CommonPrograms'") && !script.contains("Desktop"));
    }
}
