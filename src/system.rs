use base64::Engine;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy)]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Success => "SUCCESS",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

pub enum Event {
    Log(Severity, String, Option<i32>),
    Snapshot(Result<Vec<(String, String)>, String>),
    Finished(&'static str, bool),
    CleanupPreview(Vec<crate::operations::CleanupGroup>),
    RepairStep(usize, String, String),
    RepairExit(i32),
}

pub fn send_log(tx: &Sender<Event>, severity: Severity, text: impl Into<String>) {
    let _ = tx.send(Event::Log(severity, text.into(), None));
}

fn hidden_command(file: &str) -> Command {
    let mut command = Command::new(file);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn read_stream<R: Read>(stream: R, tx: Sender<Event>, severity: Severity) {
    let mut reader = BufReader::new(stream);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&buffer)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                if !text.trim().is_empty() {
                    if let Some(marker) = text.strip_prefix("BARRACUDA_UPDATE|") {
                        let parts: Vec<_> = marker.splitn(3, '|').collect();
                        if let [index, state, detail] = parts.as_slice()
                            && let Ok(index) = index.parse()
                        {
                            let _ = tx.send(Event::RepairStep(
                                index,
                                (*state).to_owned(),
                                (*detail).to_owned(),
                            ));
                            send_log(
                                &tx,
                                severity,
                                format!("Windows Update step {} · {state} {detail}", index + 1),
                            );
                            continue;
                        }
                    }
                    send_log(&tx, severity, text);
                }
            }
        }
    }
}

pub fn run_command(
    file: &str,
    args: &[&str],
    display: &str,
    tx: &Sender<Event>,
) -> Result<i32, String> {
    send_log(tx, Severity::Info, format!("> {display}"));
    let mut child = hidden_command(file)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{file}: {error}"))?;
    let stdout = child.stdout.take().ok_or("stdout pipe unavailable")?;
    let stderr = child.stderr.take().ok_or("stderr pipe unavailable")?;
    thread::scope(|scope| {
        let output_tx = tx.clone();
        scope.spawn(move || read_stream(stdout, output_tx, Severity::Info));
        let error_tx = tx.clone();
        scope.spawn(move || read_stream(stderr, error_tx, Severity::Warning));
        child
            .wait()
            .map_err(|error| error.to_string())
            .map(|status| status.code().unwrap_or(-1))
    })
}

fn encode_ps(script: &str) -> String {
    let preamble = "$OutputEncoding=[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ErrorActionPreference='Stop';";
    let bytes: Vec<u8> = (preamble.to_owned() + script)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn run_powershell(script: &str, display: &str, tx: &Sender<Event>) -> Result<i32, String> {
    let encoded = encode_ps(script);
    run_command(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded],
        display,
        tx,
    )
}

pub fn run_repair(script: &str, tx: &Sender<Event>) -> Result<i32, String> {
    let code = run_powershell(script, "Repair Windows Update cache", tx)?;
    let _ = tx.send(Event::RepairExit(code));
    let _ = tx.send(Event::Log(
        if code == 0 {
            Severity::Success
        } else {
            Severity::Error
        },
        "Windows Update repair".to_owned(),
        Some(code),
    ));
    Ok(code)
}

pub fn start_snapshot(tx: Sender<Event>) {
    thread::spawn(move || {
        let _ = tx.send(Event::Snapshot(snapshot()));
    });
}

fn snapshot() -> Result<Vec<(String, String)>, String> {
    let script = r#"
function Safe([scriptblock]$s) { try { & $s } catch { 'Unavailable' } }
$cv = Safe { Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' }
$build = Safe { [int]$cv.CurrentBuildNumber }
$windows = Safe { $n=$cv.ProductName; if($build -ge 22000){$n=$n -replace 'Windows 10','Windows 11'}; "$n · $($cv.DisplayVersion) · build $($cv.CurrentBuildNumber).$($cv.UBR)" }
$result = [ordered]@{
  Computer = $env:COMPUTERNAME
  User = "$env:USERDOMAIN\$env:USERNAME"
  CPU = Safe { (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name) }
  GPU = Safe { ((Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join ', ') }
  RAM = Safe { '{0:N1} GB' -f ((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory/1GB) }
  Windows = $windows
  Uptime = Safe { [TimeSpan]::FromMilliseconds([Environment]::TickCount64).ToString('d\.hh\:mm\:ss') }
  Motherboard = Safe { $b=Get-CimInstance Win32_BaseBoard; "$($b.Manufacturer) $($b.Product)" }
  'BIOS / UEFI' = Safe { $b=Get-CimInstance Win32_BIOS | Select-Object -First 1; "$($b.Manufacturer) $($b.SMBIOSBIOSVersion)" }
  'Secure Boot' = Safe { if(Confirm-SecureBootUEFI){'Enabled'}else{'Disabled'} }
  TPM = Safe { $t=Get-Tpm; if($t.TpmPresent){if($t.TpmReady){'Present · Ready'}else{'Present · Not ready'}}else{'Not present'} }
  Virtualization = Safe { if((Get-CimInstance Win32_ComputerSystem).HypervisorPresent){'Hypervisor active'}else{'Hypervisor not active'} }
  Storage = Safe { ((Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { "$($_.DeviceID) $([math]::Round($_.FreeSpace/1GB,1)) GB free / $([math]::Round($_.Size/1GB,1)) GB" }) -join ' · ') }
  Network = Safe { if(Get-NetAdapter | Where-Object Status -eq Up){'Connected'}else{'Disconnected'} }
  Defender = Safe { $s=Get-MpComputerStatus; if($s.AntivirusEnabled -and $s.RealTimeProtectionEnabled){'Enabled · Real-time protection on'}else{'Attention required'} }
  Firewall = Safe { $p=Get-NetFirewallProfile; if(($p | Where-Object Enabled).Count -eq $p.Count){'All profiles enabled'}else{'Attention required'} }
}

$result | ConvertTo-Json -Compress -Depth 4
"#;
    let output = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            &encode_ps(script),
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}').trim())
        .map_err(|error| format!("System snapshot JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or("System snapshot is not an object")?;
    let order = [
        "Computer",
        "User",
        "CPU",
        "GPU",
        "RAM",
        "Windows",
        "Uptime",
        "Motherboard",
        "BIOS / UEFI",
        "Secure Boot",
        "TPM",
        "Virtualization",
        "Storage",
        "Network",
        "Defender",
        "Firewall",
    ];
    Ok(order
        .into_iter()
        .map(|key| {
            let item = &object[key];
            let text = item
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| item.to_string());
            (key.to_owned(), text)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::snapshot;

    #[test]
    fn read_only_system_snapshot_has_expected_fields() {
        let fields = snapshot().expect("Windows system query should return JSON");
        assert!(
            fields
                .iter()
                .any(|(name, value)| name == "CPU" && !value.is_empty())
        );
        assert!(
            fields
                .iter()
                .any(|(name, value)| name == "RAM" && !value.is_empty())
        );
    }
}
