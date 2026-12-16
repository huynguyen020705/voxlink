param(
    [switch]$Silent,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Programs\VoxLink"),
    [switch]$NoShortcuts,
    [switch]$NoRegistry,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"

$AppName = "VoxLink"
$AppVersion = "0.1.0"
$Publisher = "VoxLink"
$PayloadFiles = @("voxlink.exe", "voxlink.ico", "uninstall.cmd", "uninstall.ps1", "README.md")

function Stop-RunningVoxLink {
    $running = Get-Process -Name "voxlink" -ErrorAction SilentlyContinue
    if ($running) {
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 350
    }
}

function New-Shortcut {
    param(
        [string]$ShortcutPath,
        [string]$TargetPath,
        [string]$WorkingDir,
        [string]$IconPath,
        [string]$Description
    )
    $dir = Split-Path -Parent $ShortcutPath
    if (-not (Test-Path $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
    }
    $wsh = New-Object -ComObject WScript.Shell
    $sc = $wsh.CreateShortcut($ShortcutPath)
    $sc.TargetPath = $TargetPath
    $sc.WorkingDirectory = $WorkingDir
    if ($IconPath -and (Test-Path $IconPath)) {
        $sc.IconLocation = "$IconPath,0"
    }
    $sc.Description = $Description
    $sc.Save()
}

function Invoke-VoxLinkInstall {
    param(
        [string]$TargetDir,
        [bool]$CreateDesktopShortcut,
        [bool]$CreateStartMenuShortcut,
        [bool]$WriteUninstallRegistry,
        [bool]$LaunchApp,
        [scriptblock]$OnProgress
    )

    if ([string]::IsNullOrWhiteSpace($TargetDir)) {
        throw "Install directory cannot be empty."
    }
    $TargetDir = [System.IO.Path]::GetFullPath($TargetDir.Trim())

    if ($OnProgress) { & $OnProgress 15 "Checking running processes..." }
    Stop-RunningVoxLink

    if ($OnProgress) { & $OnProgress 30 "Creating installation directory..." }
    if (-not (Test-Path $TargetDir)) {
        New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
    }

    if ($OnProgress) { & $OnProgress 55 "Copying application files..." }
    foreach ($file in $PayloadFiles) {
        $src = Join-Path $PSScriptRoot $file
        if (Test-Path $src) {
            Copy-Item -Path $src -Destination (Join-Path $TargetDir $file) -Force
        } elseif ($file -eq "voxlink.exe") {
            throw "Missing required payload file: $src"
        }
    }

    $exePath = Join-Path $TargetDir "voxlink.exe"
    $icoPath = Join-Path $TargetDir "voxlink.ico"
    $uninstCmd = Join-Path $TargetDir "uninstall.cmd"

    if ($OnProgress) { & $OnProgress 75 "Creating shortcuts..." }
    if ($CreateDesktopShortcut) {
        $desktop = [Environment]::GetFolderPath("Desktop")
        New-Shortcut -ShortcutPath (Join-Path $desktop "VoxLink.lnk") -TargetPath $exePath -WorkingDir $TargetDir -IconPath $icoPath -Description "VoxLink — P2P Gaming Voice Chat"
    }
    if ($CreateStartMenuShortcut) {
        $programs = [Environment]::GetFolderPath("Programs")
        New-Shortcut -ShortcutPath (Join-Path $programs "VoxLink.lnk") -TargetPath $exePath -WorkingDir $TargetDir -IconPath $icoPath -Description "VoxLink — P2P Gaming Voice Chat"
    }

    if ($WriteUninstallRegistry) {
        if ($OnProgress) { & $OnProgress 90 "Registering uninstaller..." }
        $regPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\VoxLink"
        New-Item -Path $regPath -Force | Out-Null
        $sizeKb = [int][Math]::Ceiling((Get-Item $exePath).Length / 1024.0)
        Set-ItemProperty -Path $regPath -Name "DisplayName" -Value $AppName
        Set-ItemProperty -Path $regPath -Name "DisplayVersion" -Value $AppVersion
        Set-ItemProperty -Path $regPath -Name "Publisher" -Value $Publisher
        Set-ItemProperty -Path $regPath -Name "InstallLocation" -Value $TargetDir
        Set-ItemProperty -Path $regPath -Name "DisplayIcon" -Value "$icoPath,0"
        Set-ItemProperty -Path $regPath -Name "UninstallString" -Value "`"$uninstCmd`""
        Set-ItemProperty -Path $regPath -Name "QuietUninstallString" -Value "`"$uninstCmd`" -Silent"
        Set-ItemProperty -Path $regPath -Name "EstimatedSize" -Value $sizeKb -Type DWord
        Set-ItemProperty -Path $regPath -Name "NoModify" -Value 1 -Type DWord
        Set-ItemProperty -Path $regPath -Name "NoRepair" -Value 1 -Type DWord
    }

    if ($OnProgress) { & $OnProgress 100 "Installation complete!" }

    if ($LaunchApp -and (Test-Path $exePath)) {
        Start-Process -FilePath $exePath -WorkingDirectory $TargetDir
    }
}

if ($Silent) {
    Invoke-VoxLinkInstall `
        -TargetDir $InstallDir `
        -CreateDesktopShortcut (-not $NoShortcuts) `
        -CreateStartMenuShortcut (-not $NoShortcuts) `
        -WriteUninstallRegistry (-not $NoRegistry) `
        -LaunchApp (-not $NoLaunch) `
        -OnProgress $null
    exit 0
}

# Interactive Dark-Mode WinForms Installer Wizard
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

$bgCanvas = [System.Drawing.Color]::FromArgb(17, 19, 24)
$bgPanel  = [System.Drawing.Color]::FromArgb(26, 29, 36)
$bgInput  = [System.Drawing.Color]::FromArgb(42, 47, 58)
$fgText   = [System.Drawing.Color]::FromArgb(235, 238, 245)
$fgMuted  = [System.Drawing.Color]::FromArgb(148, 156, 174)
$accent   = [System.Drawing.Color]::FromArgb(88, 101, 242)
$green    = [System.Drawing.Color]::FromArgb(34, 197, 94)

$form = New-Object System.Windows.Forms.Form
$form.Text = "$AppName $AppVersion Setup"
$form.Size = New-Object System.Drawing.Size(510, 360)
$form.StartPosition = "CenterScreen"
$form.FormBorderStyle = "FixedDialog"
$form.MaximizeBox = $false
$form.BackColor = $bgCanvas
$form.ForeColor = $fgText
$form.Font = New-Object System.Drawing.Font("Segoe UI", 9.5)

$icoFile = Join-Path $PSScriptRoot "voxlink.ico"
if (Test-Path $icoFile) {
    $form.Icon = New-Object System.Drawing.Icon($icoFile)
}

# Header card
$header = New-Object System.Windows.Forms.Panel
$header.Location = New-Object System.Drawing.Point(0, 0)
$header.Size = New-Object System.Drawing.Size(510, 74)
$header.BackColor = $bgPanel
$form.Controls.Add($header)

$titleLbl = New-Object System.Windows.Forms.Label
$titleLbl.Text = "VOXLINK"
$titleLbl.Font = New-Object System.Drawing.Font("Segoe UI", 16, [System.Drawing.FontStyle]::Bold)
$titleLbl.ForeColor = $accent
$titleLbl.Location = New-Object System.Drawing.Point(20, 12)
$titleLbl.AutoSize = $true
$header.Controls.Add($titleLbl)

$subLbl = New-Object System.Windows.Forms.Label
$subLbl.Text = "Pure P2P Gaming Voice Chat (v$AppVersion) — Zero External Server"
$subLbl.ForeColor = $fgMuted
$subLbl.Location = New-Object System.Drawing.Point(22, 44)
$subLbl.AutoSize = $true
$header.Controls.Add($subLbl)

# Destination folder
$dirLbl = New-Object System.Windows.Forms.Label
$dirLbl.Text = "Install Location:"
$dirLbl.Location = New-Object System.Drawing.Point(22, 92)
$dirLbl.AutoSize = $true
$form.Controls.Add($dirLbl)

$dirBox = New-Object System.Windows.Forms.TextBox
$dirBox.Text = $InstallDir
$dirBox.Location = New-Object System.Drawing.Point(22, 116)
$dirBox.Size = New-Object System.Drawing.Size(366, 26)
$dirBox.BackColor = $bgInput
$dirBox.ForeColor = $fgText
$dirBox.BorderStyle = "FixedSingle"
$form.Controls.Add($dirBox)

$browseBtn = New-Object System.Windows.Forms.Button
$browseBtn.Text = "Browse..."
$browseBtn.Location = New-Object System.Drawing.Point(396, 114)
$browseBtn.Size = New-Object System.Drawing.Size(86, 28)
$browseBtn.FlatStyle = "Flat"
$browseBtn.BackColor = $bgInput
$browseBtn.ForeColor = $fgText
$browseBtn.FlatAppearance.BorderColor = [System.Drawing.Color]::FromArgb(64, 70, 86)
$form.Controls.Add($browseBtn)

$browseBtn.Add_Click({
    $fbd = New-Object System.Windows.Forms.FolderBrowserDialog
    $fbd.Description = "Choose installation folder for VoxLink"
    $fbd.SelectedPath = $dirBox.Text
    if ($fbd.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
        $chosen = $fbd.SelectedPath
        if (-not $chosen.EndsWith("VoxLink", [System.StringComparison]::OrdinalIgnoreCase)) {
            $chosen = Join-Path $chosen "VoxLink"
        }
        $dirBox.Text = $chosen
    }
})

# Checkboxes
$chkDesktop = New-Object System.Windows.Forms.CheckBox
$chkDesktop.Text = "Create Desktop shortcut"
$chkDesktop.Checked = $true
$chkDesktop.Location = New-Object System.Drawing.Point(22, 156)
$chkDesktop.AutoSize = $true
$form.Controls.Add($chkDesktop)

$chkStartMenu = New-Object System.Windows.Forms.CheckBox
$chkStartMenu.Text = "Create Start Menu shortcut"
$chkStartMenu.Checked = $true
$chkStartMenu.Location = New-Object System.Drawing.Point(22, 182)
$chkStartMenu.AutoSize = $true
$form.Controls.Add($chkStartMenu)

$chkLaunch = New-Object System.Windows.Forms.CheckBox
$chkLaunch.Text = "Launch VoxLink after installation"
$chkLaunch.Checked = $true
$chkLaunch.Location = New-Object System.Drawing.Point(22, 208)
$chkLaunch.AutoSize = $true
$form.Controls.Add($chkLaunch)

# Status & Progress
$statusLbl = New-Object System.Windows.Forms.Label
$statusLbl.Text = "Ready to install (no administrator privileges required)."
$statusLbl.ForeColor = $fgMuted
$statusLbl.Location = New-Object System.Drawing.Point(22, 240)
$statusLbl.Size = New-Object System.Drawing.Size(460, 20)
$form.Controls.Add($statusLbl)

$progress = New-Object System.Windows.Forms.ProgressBar
$progress.Location = New-Object System.Drawing.Point(22, 264)
$progress.Size = New-Object System.Drawing.Size(460, 12)
$progress.Minimum = 0
$progress.Maximum = 100
$form.Controls.Add($progress)

# Buttons
$installBtn = New-Object System.Windows.Forms.Button
$installBtn.Text = "Install"
$installBtn.Location = New-Object System.Drawing.Point(298, 286)
$installBtn.Size = New-Object System.Drawing.Size(92, 30)
$installBtn.FlatStyle = "Flat"
$installBtn.BackColor = $accent
$installBtn.ForeColor = [System.Drawing.Color]::White
$installBtn.FlatAppearance.BorderSize = 0
$form.Controls.Add($installBtn)

$cancelBtn = New-Object System.Windows.Forms.Button
$cancelBtn.Text = "Cancel"
$cancelBtn.Location = New-Object System.Drawing.Point(398, 286)
$cancelBtn.Size = New-Object System.Drawing.Size(84, 30)
$cancelBtn.FlatStyle = "Flat"
$cancelBtn.BackColor = $bgInput
$cancelBtn.ForeColor = $fgText
$cancelBtn.FlatAppearance.BorderColor = [System.Drawing.Color]::FromArgb(64, 70, 86)
$form.Controls.Add($cancelBtn)

$cancelBtn.Add_Click({ $form.Close() })

$installBtn.Add_Click({
    $installBtn.Enabled = $false
    $cancelBtn.Enabled = $false
    $browseBtn.Enabled = $false
    $dirBox.Enabled = $false

    try {
        Invoke-VoxLinkInstall `
            -TargetDir $dirBox.Text `
            -CreateDesktopShortcut $chkDesktop.Checked `
            -CreateStartMenuShortcut $chkStartMenu.Checked `
            -WriteUninstallRegistry (-not $NoRegistry) `
            -LaunchApp $chkLaunch.Checked `
            -OnProgress {
                param($pct, $msg)
                $progress.Value = $pct
                $statusLbl.Text = $msg
                [System.Windows.Forms.Application]::DoEvents()
            }

        $statusLbl.ForeColor = $green
        [System.Windows.Forms.MessageBox]::Show(
            "VoxLink $AppVersion has been installed successfully!",
            "$AppName Setup",
            [System.Windows.Forms.MessageBoxButtons]::OK,
            [System.Windows.Forms.MessageBoxIcon]::Information
        ) | Out-Null
        $form.Close()
    } catch {
        $statusLbl.ForeColor = [System.Drawing.Color]::FromArgb(239, 68, 68)
        $statusLbl.Text = "Installation failed: $($_.Exception.Message)"
        [System.Windows.Forms.MessageBox]::Show(
            "Installation failed:`n$($_.Exception.Message)",
            "$AppName Setup Error",
            [System.Windows.Forms.MessageBoxButtons]::OK,
            [System.Windows.Forms.MessageBoxIcon]::Error
        ) | Out-Null
        $installBtn.Enabled = $true
        $cancelBtn.Enabled = $true
        $browseBtn.Enabled = $true
        $dirBox.Enabled = $true
    }
})

[void]$form.ShowDialog()
