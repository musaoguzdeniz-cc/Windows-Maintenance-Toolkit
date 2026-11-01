use crate::catalog::ToolSpec;
use crate::system::{Event, Severity, run_command, run_powershell, send_log};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;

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

pub fn start_tool(tool: ToolSpec, auto_restore_point: bool, tx: Sender<Event>) {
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
            execute(tool.id, &tx)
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
        "temp_cleanup" => temp_cleanup(tx),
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
    let script = r#"
$services = @('wuauserv','bits','cryptsvc')
try {
  foreach ($name in $services) { Stop-Service -Name $name -Force -ErrorAction Stop; Write-Output "Stopped $name" }
  $windows = [IO.Path]::GetFullPath($env:windir)
  $cache = [IO.Path]::GetFullPath((Join-Path $windows 'SoftwareDistribution\Download'))
  if (-not $cache.StartsWith(($windows.TrimEnd('\') + '\'), [StringComparison]::OrdinalIgnoreCase)) { throw 'Cache path is outside Windows directory' }
  if (Test-Path -LiteralPath $cache -PathType Container) {
    $item = Get-Item -LiteralPath $cache -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Cache path is a reparse point' }
    Get-ChildItem -LiteralPath $cache -Force | Remove-Item -Recurse -Force -ErrorAction Stop
    Write-Output 'Windows Update download cache cleared'
  }
} finally {
  foreach ($name in @('cryptsvc','bits','wuauserv')) { try { Start-Service -Name $name -ErrorAction Stop; Write-Output "Started $name" } catch { Write-Error "Could not start ${name}: $_" } }
}
"#;
    powershell(script, "Repair Windows Update cache", tx)
}

fn temp_cleanup(tx: &Sender<Event>) -> Result<bool, String> {
    let mut roots = vec![std::env::temp_dir()];
    if let Some(windows) = std::env::var_os("WINDIR") {
        roots.push(PathBuf::from(windows).join("Temp"));
    }
    roots.sort();
    roots.dedup();
    let mut count = 0u64;
    let mut bytes = 0u64;
    for root in roots {
        let Ok(root_metadata) = fs::symlink_metadata(&root) else {
            continue;
        };
        if !root_metadata.is_dir() || is_reparse(&root_metadata) {
            continue;
        }
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => continue,
                };
                if is_reparse(&metadata) {
                    continue;
                }
                if metadata.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !metadata.is_file() {
                    continue;
                }
                if !is_under(&path, &root) {
                    continue;
                }
                if fs::remove_file(&path).is_ok() {
                    count += 1;
                    bytes += metadata.len();
                }
            }
        }
    }
    send_log(
        tx,
        Severity::Success,
        format!(
            "Temporary cleanup: {count} files, approximately {:.1} MB freed.",
            bytes as f64 / 1_048_576.0
        ),
    );
    Ok(true)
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
    use super::is_under;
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
}
