$services = @('wuauserv', 'bits', 'cryptsvc')
$running = @()
$restore = @()
$failed = $false

function Show-Step([int]$Index, [string]$State, [string]$Detail) {
    Write-Output ("BARRACUDA_UPDATE|{0}|{1}|{2}" -f $Index, $State, ($Detail -replace '[\r\n]+', ' '))
}

try {
    Show-Step 0 running ''
    foreach ($name in $services) {
        $service = Get-Service -Name $name -ErrorAction Stop
        if ($service.Status -notin @('Running', 'Stopped')) {
            throw "$name has a pending or unsupported service state ($($service.Status))."
        }
        if ($service.Status -eq 'Running') { $running += $name }
    }
    foreach ($name in $running) {
        $restore += $name
        Stop-Service -Name $name -ErrorAction Stop
        Write-Output "Stopped $name"
    }
    Show-Step 0 done ''
} catch {
    Show-Step 0 failed "$($_.FullyQualifiedErrorId) · $($_.Exception.Message)"
    $failed = $true
}

try {
    if (-not $failed) {
        Show-Step 1 running ''
        $windows = [IO.Path]::GetFullPath($env:windir)
        $base = [IO.Path]::GetFullPath((Join-Path $windows 'SoftwareDistribution'))
        $cache = [IO.Path]::GetFullPath((Join-Path $base 'Download'))
        if (-not $cache.StartsWith(($windows.TrimEnd('\') + '\'), [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Cache path is outside Windows directory.'
        }
        foreach ($path in @($windows, $base, $cache)) {
            if (Test-Path -LiteralPath $path) {
                $item = Get-Item -LiteralPath $path -Force -ErrorAction Stop
                if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                    throw 'The update cache path is not an ordinary directory.'
                }
            }
        }
        if (Test-Path -LiteralPath $cache -PathType Container) {
            $dirs = [Collections.Generic.Stack[string]]::new()
            $dirs.Push($cache)
            $empty = [Collections.Generic.Stack[string]]::new()
            $links = 0
            while ($dirs.Count -gt 0) {
                $dir = $dirs.Pop()
                $directory = Get-Item -LiteralPath $dir -Force -ErrorAction Stop
                if ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint) { $links++; continue }
                foreach ($item in Get-ChildItem -LiteralPath $dir -Force -ErrorAction Stop) {
                    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { $links++; continue }
                    if ($item.PSIsContainer) { $dirs.Push($item.FullName); $empty.Push($item.FullName) }
                    else { Remove-Item -LiteralPath $item.FullName -Force -ErrorAction Stop }
                }
            }
            if ($links -gt 0) { throw "Skipped $links reparse point(s) in the update cache." }
            while ($empty.Count -gt 0) {
                $dir = $empty.Pop()
                if ((Get-Item -LiteralPath $dir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                    throw 'A cache directory changed during cleanup.'
                }
                [IO.Directory]::Delete($dir, $false)
            }
        }
        Show-Step 1 done ''
    } else {
        Show-Step 1 skipped ''
    }
} catch {
    Show-Step 1 failed "$($_.FullyQualifiedErrorId) · $($_.Exception.Message)"
    $failed = $true
} finally {
    Show-Step 2 running ''
    $errors = @()
    [array]::Reverse($restore)
    foreach ($name in $restore) {
        try {
            Start-Service -Name $name -ErrorAction Stop
            Write-Output "Started $name"
        } catch {
            $errors += "${name}: $($_.FullyQualifiedErrorId) · $($_.Exception.Message)"
        }
    }
    if ($errors.Count -eq 0) { Show-Step 2 done '' }
    else { Show-Step 2 failed ($errors -join ' / '); $failed = $true }
}

try {
    Show-Step 3 running ''
    $pending = (Test-Path -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired') -or
        (Test-Path -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending')
    if ($pending) { Show-Step 3 restart '' } else { Show-Step 3 done '' }
} catch {
    Show-Step 3 failed "$($_.FullyQualifiedErrorId) · $($_.Exception.Message)"
    $failed = $true
}
if ($failed) { exit 1 }
exit 0
