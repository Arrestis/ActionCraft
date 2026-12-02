# ActionCraft Windows build + packaging.
#
#   pwsh scripts/build.ps1                                # x64: portable .zip (+ .msi / .exe if WiX / NSIS are installed)
#   pwsh scripts/build.ps1 -Target i686-pc-windows-msvc   # 32-bit x86
#   pwsh scripts/build.ps1 -Target aarch64-pc-windows-msvc  # ARM64
#   pwsh scripts/build.ps1 -Formats zip                   # only the portable zip
#
# Output goes to dist/. Needs Rust (rustup target add <target>), and optionally
# WiX Toolset v4/v5 (`dotnet tool install --global wix`) for .msi and NSIS (makensis) for the .exe installer.
# Blender is never bundled: ActionCraft finds the user's own Blender at start-up.
param(
    [string]$Target = "x86_64-pc-windows-msvc",
    [string[]]$Formats = @("zip", "msi", "exe")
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
cargo build --release --locked --target $Target
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item "target\$Target\release\actioncraft.exe" (Join-Path $Stage "ActionCraft.exe")
Copy-Item LICENSE (Join-Path $Stage "LICENSE.txt")
Copy-Item README.md $Stage
Copy-Item USER_MANUAL.md $Stage

if ($Formats -contains "zip") {
    $zip = Join-Path $Dist "$Name-portable.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $zip
    Write-Host "    portable zip: $zip"
}

if ($Formats -contains "msi") {
    if (Get-Command wix -ErrorAction SilentlyContinue) {
        $msi = Join-Path $Dist "$Name.msi"
        wix build packaging\windows\actioncraft.wxs -pdbtype none -arch $Arch -d "Version=$Version" -d "BinDir=$Stage" -d "RepoDir=$Root" -o $msi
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
        & $nsis /V2 "/DVERSION=$Version" "/DARCH=$Arch" "/DBINDIR=$Stage" "/DREPODIR=$Root" "/DOUTFILE=$setup" packaging\windows\actioncraft.nsi
        if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
        Write-Host "    setup exe: $setup"
    } else {
        Write-Warning "NSIS (makensis) not found - skipping the .exe installer"
    }
}
Write-Host "==> Done: $Dist"
