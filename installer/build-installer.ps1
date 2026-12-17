param(
    [switch]$Rebuild
)

$ErrorActionPreference = "Stop"

$installerDir = $PSScriptRoot
$rootDir = Split-Path -Parent $installerDir
$exePath = Join-Path $rootDir "target\release\voxlink.exe"
$iconPath = Join-Path $installerDir "voxlink.ico"
$sfxDir = Join-Path $installerDir "sfx"
$payloadDir = Join-Path $sfxDir "payload"
$outputDir = Join-Path $installerDir "output"
$targetSetup = Join-Path $outputDir "VoxLink-Setup-0.2.0.exe"

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) {
    $env:Path = "$cargoBin;C:\msys64\mingw64\bin;" + $env:Path
}

if ($Rebuild -or -not (Test-Path $exePath)) {
    Write-Host "Building release executable..."
    Push-Location $rootDir
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

if (-not (Test-Path $exePath)) {
    throw "Release executable not found: $exePath"
}

# Generate multi-res icon
& (Join-Path $installerDir "generate-icon.ps1") -OutPath $iconPath

# Prepare SFX payload directory
if (Test-Path $payloadDir) {
    Remove-Item -Path $payloadDir -Recurse -Force
}
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null
New-Item -ItemType Directory -Path $outputDir -Force | Out-Null

# Compress voxlink.exe -> payload/voxlink.exe.gz
$gzPath = Join-Path $payloadDir "voxlink.exe.gz"
Write-Host "Compressing voxlink.exe..."
$srcStream = [System.IO.File]::OpenRead($exePath)
$dstStream = [System.IO.File]::Create($gzPath)
$gzip = New-Object System.IO.Compression.GZipStream($dstStream, [System.IO.Compression.CompressionLevel]::Optimal)
try {
    $srcStream.CopyTo($gzip)
} finally {
    $gzip.Dispose()
    $dstStream.Dispose()
    $srcStream.Dispose()
}

$copyMap = @(
    @{ Src = $iconPath;                                      Name = "voxlink.ico" },
    @{ Src = (Join-Path $installerDir "install.ps1");        Name = "install.ps1" },
    @{ Src = (Join-Path $installerDir "uninstall.cmd");      Name = "uninstall.cmd" },
    @{ Src = (Join-Path $installerDir "uninstall.ps1");      Name = "uninstall.ps1" },
    @{ Src = (Join-Path $rootDir "README.md");               Name = "README.md" }
)

foreach ($item in $copyMap) {
    if (-not (Test-Path $item.Src)) {
        throw "Missing payload file: $($item.Src)"
    }
    Copy-Item -Path $item.Src -Destination (Join-Path $payloadDir $item.Name) -Force
}

Write-Host "Building self-extracting installer..."
Push-Location $sfxDir
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "SFX cargo build --release failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

$sfxExe = Join-Path $sfxDir "target\release\voxlink-setup.exe"
if (-not (Test-Path $sfxExe)) {
    throw "SFX executable not found: $sfxExe"
}

Copy-Item -Path $sfxExe -Destination $targetSetup -Force

$info = Get-Item $targetSetup
$mb = [Math]::Round($info.Length / 1MB, 2)
Write-Host "Successfully created installer: $($info.FullName) ($($info.Length) bytes / $mb MiB)"
