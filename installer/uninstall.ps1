param(
    [switch]$Silent,
    [string]$TargetDir = $PSScriptRoot
)

$ErrorActionPreference = "Stop"

$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)

if (-not $Silent) {
    Add-Type -AssemblyName System.Windows.Forms
    $ans = [System.Windows.Forms.MessageBox]::Show(
        "Remove VoxLink from:`n$TargetDir?",
        "Uninstall VoxLink",
        [System.Windows.Forms.MessageBoxButtons]::YesNo,
        [System.Windows.Forms.MessageBoxIcon]::Question
    )
    if ($ans -ne [System.Windows.Forms.DialogResult]::Yes) {
        exit 0
    }
}

# Stop running VoxLink instances if any
$running = Get-Process -Name "voxlink" -ErrorAction SilentlyContinue
if ($running) {
    $running | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 350
}

function Remove-ShortcutIfPointsTo {
    param(
        [string]$ShortcutPath,
        [string]$ExpectedExe
    )
    if (-not (Test-Path $ShortcutPath)) { return }
    try {
        $wsh = New-Object -ComObject WScript.Shell
        $sc = $wsh.CreateShortcut($ShortcutPath)
        if ($sc.TargetPath -eq $ExpectedExe) {
            Remove-Item -Path $ShortcutPath -Force -ErrorAction SilentlyContinue
        }
    } catch {
        # Ignore malformed shortcuts
    }
}

$expectedExe = Join-Path $TargetDir "voxlink.exe"
$desktopShortcut = Join-Path ([Environment]::GetFolderPath("Desktop")) "VoxLink.lnk"
$startMenuShortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "VoxLink.lnk"
Remove-ShortcutIfPointsTo -ShortcutPath $desktopShortcut -ExpectedExe $expectedExe
Remove-ShortcutIfPointsTo -ShortcutPath $startMenuShortcut -ExpectedExe $expectedExe

# Remove HKCU Uninstall registry entry only if it points to this TargetDir
$regPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\VoxLink"
if (Test-Path $regPath) {
    $regLoc = (Get-ItemProperty -Path $regPath -Name "InstallLocation" -ErrorAction SilentlyContinue).InstallLocation
    if ($regLoc -and ([System.IO.Path]::GetFullPath($regLoc) -eq $TargetDir)) {
        Remove-Item -Path $regPath -Force -ErrorAction SilentlyContinue
    }
}

# Remove payload files
foreach ($file in @("voxlink.exe", "voxlink.ico", "README.md")) {
    $p = Join-Path $TargetDir $file
    if (Test-Path $p) {
        Remove-Item -Path $p -Force -ErrorAction SilentlyContinue
    }
}

# Remove remaining files and directory cleanly (defer if script is running inside TargetDir)
$scriptDir = [System.IO.Path]::GetFullPath($PSScriptRoot)
if ($scriptDir -eq $TargetDir) {
    $escaped = $TargetDir.Replace('"', '""')
    Start-Process -FilePath "cmd.exe" -ArgumentList "/c ping -n 2 127.0.0.1 >nul & rmdir /s /q `"$escaped`"" -WindowStyle Hidden
} else {
    if (Test-Path $TargetDir) {
        Remove-Item -Path $TargetDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if (-not $Silent) {
    [System.Windows.Forms.MessageBox]::Show(
        "VoxLink has been uninstalled.",
        "Uninstall VoxLink",
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Information
    ) | Out-Null
}
