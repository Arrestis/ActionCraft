# ActionCraft Windows build + packaging.
#
#   pwsh scripts/build.ps1                                # x64: portable .zip (+ .msi / .exe if WiX / NSIS are installed)
#   pwsh scripts/build.ps1 -Target i686-pc-windows-msvc   # 32-bit x86
#   pwsh scripts/build.ps1 -Target aarch64-pc-windows-msvc  # ARM64
#   pwsh scripts/build.ps1 -Formats zip                   # only the portable zip
#
# Output goes to dist/. Needs Rust (rustup target add <target>), and optionally
# WiX Toolset v4/v5 (`dotnet tool install --global wix`) for .msi and NSIS (makensis) for the .exe installer.
# Blender is bundled only with -BundleBlender (or -BlenderDir); otherwise ActionCraft finds the user's own.
param(
    [string]$Target = "x86_64-pc-windows-msvc",
    [string[]]$Formats = @("zip", "msi", "exe"),
    [switch]$BundleBlender,
    [string]$BlenderSeries = "4.5",
    [string]$BlenderDir = ""
)
$ErrorActionPreference = "Stop"
# accept "zip,msi" as well as zip,msi (powershell -File passes a single string)
$Formats = @($Formats | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim().ToLower() } | Where-Object { $_ })
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$Arch = switch -Wildcard ($Target) {
    "x86_64-*"  { "x64" }
    "i686-*"    { "x86" }
    "aarch64-*" { "arm64" }
    default     { throw "Unsupported Windows target: $Target" }
}
$Name = "ActionCraft-v$Version-windows-$Arch"
$Dist = Join-Path $Root "dist"
$Stage = Join-Path $Dist $Name
New-Item -ItemType Directory -Force -Path $Dist | Out-Null

Write-Host "==> Building ActionCraft $Version for $Target"
rustup target add $Target | Out-Null
cargo build --release --locked --features manifold --target $Target
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item "target\$Target\release\actioncraft.exe" (Join-Path $Stage "ActionCraft.exe")
Copy-Item LICENSE (Join-Path $Stage "LICENSE.txt")
Copy-Item README.md $Stage
Copy-Item USER_MANUAL.md $Stage
# Optional: put Blender inside the package (a complete one-package install). Off unless asked for:
#   -BundleBlender                 download the newest Blender of -BlenderSeries (default 4.5 LTS) for this CPU
#   -BlenderDir <folder>           or use a Blender folder you already have (offline builds)
# Blender keeps its own GPL licence and notices inside its bundled folder.
$BlenderStatus = "not bundled"
if ($BundleBlender -or $BlenderDir) {
    $BlenderPlat = switch ($Arch) { "x64" { "windows-x64" } "arm64" { "windows-arm64" } default { $null } }
    $dest = Join-Path $Stage "blender"
    if ($BlenderDir) {
        Write-Host "==> Bundling Blender from $BlenderDir"
        Copy-Item -Recurse -Force $BlenderDir $dest
        $BlenderStatus = "bundled from $BlenderDir"
    } elseif (-not $BlenderPlat) {
        Write-Warning "Blender has no 32-bit Windows build: the $Arch package uses the user's own Blender."
    } else {
        $index = "https://download.blender.org/release/Blender$BlenderSeries/"
        $files = (Invoke-WebRequest -UseBasicParsing $index).Content | Select-String -AllMatches "blender-$([regex]::Escape($BlenderSeries))\.(\d+)-$BlenderPlat\.zip" |
            ForEach-Object { $_.Matches } | ForEach-Object { [pscustomobject]@{ File = $_.Value; Patch = [int]$_.Groups[1].Value } } | Sort-Object Patch -Unique
        if (-not $files) { throw "No Blender $BlenderSeries download found for $BlenderPlat at $index" }
        $file = ($files | Select-Object -Last 1).File
        $cache = Join-Path $Dist "cache"
        New-Item -ItemType Directory -Force -Path $cache | Out-Null
        $zipPath = Join-Path $cache $file
        if (-not (Test-Path $zipPath)) {
            Write-Host "==> Downloading $file"
            Invoke-WebRequest -UseBasicParsing "$index$file" -OutFile $zipPath
        }
        $unz = Join-Path $cache ($file -replace '\.zip$', '')
        if (-not (Test-Path $unz)) { Expand-Archive -Path $zipPath -DestinationPath $cache -Force }
        Copy-Item -Recurse -Force $unz $dest
        $BlenderStatus = "bundled ($file)"
    }
    if (Test-Path $dest) {
        Set-Content -Encoding utf8 (Join-Path $dest "BUNDLED_WITH_ACTIONCRAFT.txt") @"
This folder is Blender (https://www.blender.org), included unchanged so ActionCraft works out of the box.
Blender is free software under the GNU GPL; its licence and notices are in this folder (copyright.txt,
license/). Source code: https://download.blender.org/source/ . ActionCraft uses it in the background;
pick another Blender any time with 'Find Blender…' in ActionCraft's top bar.
"@
    }
}

if ($Formats -contains "zip") {
    $zip = Join-Path $Dist "$Name-portable.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $zip
    Write-Host "    portable zip: $zip"
}

if ($Formats -contains "msi") {
    if (Get-Command wix -ErrorAction SilentlyContinue) {
        $msi = Join-Path $Dist "$Name.msi"
        $bl = if (Test-Path (Join-Path $Stage "blender")) { "yes" } else { "no" }
        wix build packaging\windows\actioncraft.wxs -pdbtype none -arch $Arch -d "Version=$Version" -d "BinDir=$Stage" -d "RepoDir=$Root" -d "Blender=$bl" -o $msi
        if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
        Write-Host "    msi: $msi"
    } else {
        Write-Warning "WiX not found (dotnet tool install --global wix) - skipping .msi"
    }
}

if ($Formats -contains "exe") {
    $nsis = Get-Command makensis -ErrorAction SilentlyContinue
    if (-not $nsis -and (Test-Path "${env:ProgramFiles(x86)}\NSIS\makensis.exe")) { $nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
    if ($nsis) {
        $setup = Join-Path $Dist "$Name-setup.exe"
        $nsArgs = @("/V2", "/DVERSION=$Version", "/DARCH=$Arch", "/DBINDIR=$Stage", "/DREPODIR=$Root", "/DOUTFILE=$setup")
        if (Test-Path (Join-Path $Stage "blender")) { $nsArgs += "/DBLENDER" }
        & $nsis @nsArgs packaging\windows\actioncraft.nsi
        if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
        Write-Host "    setup exe: $setup"
    } else {
        Write-Warning "NSIS (makensis) not found - skipping the .exe installer"
    }
}
Write-Host "==> Blender: $BlenderStatus"
Write-Host "==> Done: $Dist"
