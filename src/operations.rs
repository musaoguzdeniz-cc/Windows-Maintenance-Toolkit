use crate::catalog::ToolSpec;
use crate::system::{Event, Severity, run_command, run_powershell, send_log};
use std::fs;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo,
    SetFileInformationByHandle,
};

fn command(file: &str, args: &[&str], tx: &Sender<Event>) -> Result<bool, String> {
    let display = format!("{file} {}", args.join(" "));
    let code = run_command(file, args, &display, tx)?;
    send_log(
        tx,
        if code == 0 {
            Severity::Success
        } else {
            Severity::Error
        },
        format!("{file}: exit code {code}"),
    );
    Ok(code == 0)
}

fn powershell(script: &str, label: &str, tx: &Sender<Event>) -> Result<bool, String> {
    let code = run_powershell(script, label, tx)?;
    send_log(
        tx,
        if code == 0 {
            Severity::Success
        } else {
            Severity::Error
        },
        format!("{label}: exit code {code}"),
    );
    Ok(code == 0)
}

fn launch(target: &str, tx: &Sender<Event>) -> Result<bool, String> {
    Command::new("cmd.exe")
        .args(["/C", "start", "", target])
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|error| error.to_string())?;
    send_log(tx, Severity::Success, format!("Opened: {target}"));
    Ok(true)
}

pub fn start_tool(
    tool: ToolSpec,
    auto_restore_point: bool,
    cleanup: Vec<CleanupGroup>,
    tx: Sender<Event>,
) {
    thread::spawn(move || {
        let result = (|| {
            if auto_restore_point
                && tool.id != "restore_point"
                && tool.risk != crate::catalog::Risk::Safe
            {
                send_log(&tx, Severity::Info, "Creating a safety restore point…");
                match restore_point(&tx) {
                    Ok(true) => (),
                    Ok(false) => send_log(&tx, Severity::Warning, "Restore point was not created."),
                    Err(error) => {
                        send_log(&tx, Severity::Warning, format!("Restore point: {error}"))
                    }
                }
            }
            if tool.id == "temp_cleanup" {
                clean_previewed_files(cleanup, &tx)
            } else {
                execute(tool.id, &tx)
            }
        })();
        let success = match result {
            Ok(success) => success,
            Err(error) => {
                send_log(&tx, Severity::Error, error);
                false
            }
        };
        let _ = tx.send(Event::Finished(tool.id, success));
    });
}

fn restore_point(tx: &Sender<Event>) -> Result<bool, String> {
    powershell(
        "Enable-ComputerRestore -Drive $env:SystemDrive; Checkpoint-Computer -Description 'Windows Maintenance Toolkit' -RestorePointType MODIFY_SETTINGS",
        "Create restore point",
        tx,
    )
}

fn execute(id: &str, tx: &Sender<Event>) -> Result<bool, String> {
    match id {
        "sfc" => command("sfc.exe", &["/scannow"], tx),
        "dism_check" => command(
            "dism.exe",
            &["/Online", "/Cleanup-Image", "/CheckHealth"],
            tx,
        ),
        "dism_scan" => command(
            "dism.exe",
            &["/Online", "/Cleanup-Image", "/ScanHealth"],
            tx,
        ),
        "dism_restore" => command(
            "dism.exe",
            &["/Online", "/Cleanup-Image", "/RestoreHealth"],
            tx,
        ),
        "chkdsk" => command("chkdsk.exe", &["C:", "/scan"], tx),
        "full_health" => {
            let checks = [
                (
                    "DISM CheckHealth",
                    "dism.exe",
                    &["/Online", "/Cleanup-Image", "/CheckHealth"][..],
                ),
                (
                    "DISM ScanHealth",
                    "dism.exe",
                    &["/Online", "/Cleanup-Image", "/ScanHealth"][..],
                ),
                ("SFC", "sfc.exe", &["/scannow"][..]),
                ("CHKDSK", "chkdsk.exe", &["C:", "/scan"][..]),
            ];
            let mut failures = Vec::new();
            for (name, file, args) in checks {
                if !command(file, args, tx)? {
                    failures.push(name);
                }
            }
            if failures.is_empty() {
                send_log(
                    tx,
                    Severity::Success,
                    "HEALTHY — all real checks passed. No synthetic score is used.",
                );
            } else {
                send_log(
                    tx,
                    Severity::Warning,
                    format!(
                        "ATTENTION REQUIRED — failed: {}. No synthetic score is used.",
                        failures.join(", ")
                    ),
                );
            }
            Ok(failures.is_empty())
        }
        "disk_cleanup" => launch("cleanmgr.exe", tx),
        "flush_dns" => command("ipconfig.exe", &["/flushdns"], tx),
        "winsock" => command("netsh.exe", &["winsock", "reset"], tx),
        "ping" => command("ping.exe", &["-n", "4", "1.1.1.1"], tx),
        "trace" => command("tracert.exe", &["-d", "-h", "12", "1.1.1.1"], tx),
        "dns_test" => command("nslookup.exe", &["microsoft.com"], tx),
        "gateway" => command("ipconfig.exe", &["/all"], tx),
        "restore_point" => restore_point(tx),
        "startup_apps" => powershell(
            "Get-CimInstance Win32_StartupCommand | Select-Object Name,Command,Location,User | Format-Table -AutoSize",
            "Startup apps",
            tx,
        ),
        "services" => launch("services.msc", tx),
        "update_repair" => update_repair(tx),
        "update_settings" => launch("ms-settings:windowsupdate", tx),
        "balanced_power" => command(
            "powercfg.exe",
            &["/setactive", "381b4222-f694-41f0-9685-ff5bb260df2e"],
            tx,
        ),
        "visual_effects" => launch("SystemPropertiesPerformance.exe", tx),
        "event_viewer" => launch("eventvwr.msc", tx),
        "task_manager" => launch("taskmgr.exe", tx),
        "device_manager" => launch("devmgmt.msc", tx),
        "task_scheduler" => launch("taskschd.msc", tx),
        "defender" => launch("windowsdefender:", tx),
        "firewall" => launch("wf.msc", tx),
        "system_information" => launch("msinfo32.exe", tx),
        _ => Err(format!("Unknown tool: {id}")),
    }
}

fn update_repair(tx: &Sender<Event>) -> Result<bool, String> {
    let code = crate::system::run_repair(include_str!("update_repair.ps1"), tx)?;
    Ok(code == 0)
}

pub struct CleanupGroup {
    pub root: PathBuf,
    files: Vec<(PathBuf, fs::Metadata)>,
    pub bytes: u64,
    pub skipped: usize,
    pub selected: bool,
}

impl CleanupGroup {
    pub fn count(&self) -> usize {
        self.files.len()
    }
}

pub fn preview_cleanup(tx: Sender<Event>) {
    thread::spawn(move || {
        let mut roots = vec![std::env::temp_dir()];
        if let Some(windows) = std::env::var_os("WINDIR") {
            roots.push(PathBuf::from(windows).join("Temp"));
        }
        roots.sort_by_key(|root| root.to_string_lossy().to_lowercase());
        roots.dedup_by(|a, b| {
            a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy())
        });
        let groups = roots.iter().map(|root| scan_group(root, &roots)).collect();
        let _ = tx.send(Event::CleanupPreview(groups));
    });
}

fn scan_group(root: &Path, roots: &[PathBuf]) -> CleanupGroup {
    let mut group = CleanupGroup {
        root: root.to_path_buf(),
        files: Vec::new(),
        bytes: 0,
        skipped: 0,
        selected: true,
    };
    if !root.is_absolute() || root.parent().is_none() || !ordinary_path(root) {
        group.skipped += 1;
        return group;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if !ordinary_path(&dir) {
            group.skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            group.skipped += 1;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                group.skipped += 1;
                continue;
            };
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                group.skipped += 1;
                continue;
            };
            if is_reparse(&metadata) || !is_under(&path, root) {
                group.skipped += 1;
            } else if metadata.is_dir() {
                if !roots.iter().any(|other| {
                    path.to_string_lossy()
                        .eq_ignore_ascii_case(&other.to_string_lossy())
                }) {
                    stack.push(path);
                }
            } else if metadata.is_file() {
                group.bytes = group.bytes.saturating_add(metadata.len());
                group.files.push((path, metadata));
            }
        }
    }
    group
}

fn ordinary_path(path: &Path) -> bool {
    path.ancestors()
        .filter(|part| !part.as_os_str().is_empty())
        .all(|part| fs::symlink_metadata(part).is_ok_and(|metadata| !is_reparse(&metadata)))
}

fn clean_previewed_files(groups: Vec<CleanupGroup>, tx: &Sender<Event>) -> Result<bool, String> {
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut skipped = 0u64;
    for group in groups.into_iter().filter(|group| group.selected) {
        for (path, before) in group.files {
            if is_under(&path, &group.root) && remove_previewed_file(&path, &before).is_ok() {
                count += 1;
                bytes = bytes.saturating_add(before.len());
            } else {
                skipped += 1;
            }
        }
    }
    send_log(
        tx,
        if skipped == 0 {
            Severity::Success
        } else {
            Severity::Warning
        },
        format!(
            "Temporary cleanup: {count} files removed, {skipped} skipped, approximately {:.1} MiB freed.",
            bytes as f64 / 1_048_576.0
        ),
    );
    Ok(skipped == 0)
}

fn remove_previewed_file(path: &Path, before: &fs::Metadata) -> std::io::Result<()> {
    let open = |path: &Path, access, flags| {
        fs::OpenOptions::new().access_mode(access).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(flags | FILE_FLAG_OPEN_REPARSE_POINT).open(path)
    };
    let changed = || std::io::Error::other("The previewed path changed.");
    let directories: Vec<_> = path.ancestors().skip(1).filter(|part| part.parent().is_some()).collect();
    let mut guards = Vec::with_capacity(directories.len());
    // Hold directory handles without delete sharing so a parent cannot be replaced during removal.
    for directory in directories.into_iter().rev() {
        let handle = open(directory, FILE_READ_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS)?;
        let metadata = handle.metadata()?;
        if !metadata.is_dir() || is_reparse(&metadata) { return Err(changed()); }
        guards.push(handle);
    }
    let file = open(path, DELETE | FILE_READ_ATTRIBUTES, 0)?;
    let now = file.metadata()?;
    if !now.is_file() || is_reparse(&now) || now.len() != before.len()
        || now.last_write_time() != before.last_write_time() || now.creation_time() != before.creation_time()
    { return Err(changed()); }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    let removed = unsafe {
        SetFileInformationByHandle(file.as_raw_handle().cast(), FileDispositionInfo,
            (&raw const disposition).cast(), std::mem::size_of_val(&disposition) as u32)
    };
    if removed == 0 { return Err(std::io::Error::last_os_error()); }
    Ok(())
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_attributes() & 0x400 != 0
}

fn is_under(path: &Path, root: &Path) -> bool {
    path.starts_with(root) && path != root
}

use std::os::windows::process::CommandExt;

#[cfg(test)]
mod tests {
    use super::{clean_previewed_files, fs, is_under, scan_group};
    use std::path::Path;
    #[test]
    fn cleanup_path_must_stay_under_selected_root() {
        assert!(is_under(
            Path::new(r"C:\Temp\foo.tmp"),
            Path::new(r"C:\Temp")
        ));
        assert!(!is_under(
            Path::new(r"C:\TempElse\foo.tmp"),
            Path::new(r"C:\Temp")
        ));
    }

    #[test]
    fn cleanup_only_removes_unchanged_files_in_selected_preview() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("wmt-cleanup-test-{}-{nonce}", std::process::id()));
        let keep = root.join("keep");
        let clean = root.join("clean");
        fs::create_dir_all(&keep).unwrap();
        fs::create_dir_all(&clean).unwrap();
        let remove = clean.join("delete.tmp");
        let changed = clean.join("changed.tmp");
        let retained = keep.join("retained.tmp");
        fs::write(&remove, b"preview").unwrap();
        fs::write(&changed, b"before").unwrap();
        fs::write(&retained, b"other folder").unwrap();
        let roots = [keep, clean];
        let mut groups: Vec<_> = roots.iter().map(|root| scan_group(root, &roots)).collect();
        assert_eq!((groups[0].count(), groups[1].count()), (1, 2));
        groups[0].selected = false;
        fs::write(&changed, b"changed length").unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        assert!(!clean_previewed_files(groups, &tx).unwrap());
        let outcome = (remove.exists(), changed.exists(), retained.exists());
        fs::remove_file(changed).unwrap();
        fs::remove_file(retained).unwrap();
        if remove.exists() { fs::remove_file(remove).unwrap(); }
        for dir in roots { fs::remove_dir(dir).unwrap(); }
        fs::remove_dir(root).unwrap();
        assert_eq!(outcome, (false, true, true));
    }
}
