<#
.SYNOPSIS
    Force-uploads the current ActionCraft source to GitHub.

.DESCRIPTION
    Replaces the old .bat/.cmd upload helpers (which did not work) with one
    tested PowerShell script. It stages everything git is told to track
    (.gitignore already excludes target/, dist/, shots/ and other build
    junk), commits if anything changed, then force-pushes to `main` on
    https://github.com/Arrestis/ActionCraft and verifies that the remote
    commit matches your local commit.

    Uses the GitHub CLI (`gh auth setup-git`) for credentials when `gh` is
    installed and signed in; otherwise falls back to your normal Git
    credential helper. No batch files are used or needed.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\upload-to-github.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\upload-to-github.ps1 -Message "My update"
    # Push without rewriting history (normal fast-forward push):
    powershell -ExecutionPolicy Bypass -File scripts\upload-to-github.ps1 -NoForce
#>
[CmdletBinding()]
param(
    [string]$Message = "ActionCraft update",
    [string]$RemoteUrl = "https://github.com/Arrestis/ActionCraft.git",
    [string]$Branch = "main",
    [switch]$NoForce
)

# NOTE: deliberately NOT "Stop" - in Windows PowerShell 5.1, git/gh write
# normal progress and harmless messages to stderr, and "Stop" would abort on
# them (this is what broke the old batch uploaders too). Every real step below
# goes through Invoke-Git, which checks $LASTEXITCODE and throws on failure.
$ErrorActionPreference = "Continue"
try { $PSNativeCommandUseErrorActionPreference = $false } catch { }

# --- Locate the repo root (this script lives in <root>/scripts) -------------
$RepoRoot = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { (Get-Location).Path }
Set-Location $RepoRoot
Write-Host "ActionCraft upload  (repo: $RepoRoot)" -ForegroundColor Cyan

function Invoke-Git {
    param([Parameter(Mandatory=$true)][string[]]$GitArgs)
    & git @GitArgs
    if ($LASTEXITCODE -ne 0) {
        throw "git $($GitArgs -join ' ') failed with exit code $LASTEXITCODE"
    }
}
function Test-GitOk {
    param([Parameter(Mandatory=$true)][string[]]$GitArgs)
    & git @GitArgs 2>$null | Out-Null
    return ($LASTEXITCODE -eq 0)
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw "Git was not found on PATH. Install Git for Windows, then run this script again."
}

# --- GitHub credentials (gh if available) -----------------------------------
if (Get-Command gh -ErrorAction SilentlyContinue) {
    & gh auth status 2>&1 | Out-Null
    if ($LASTEXITCODE -eq 0) {
        & gh auth setup-git 2>&1 | Out-Null
        Write-Host "Using GitHub CLI credentials (gh)."
    } else {
        Write-Warning "gh is installed but not signed in - run 'gh auth login'. Falling back to Git's credential helper."
    }
}

# --- Initialise / point the repo at origin ----------------------------------
if (-not (Test-Path ".git")) {
    Invoke-Git @("init", "-b", $Branch)
    Write-Host "Created a new git repository."
} else {
    # Point HEAD at the target branch even before the first commit exists.
    Invoke-Git @("symbolic-ref", "HEAD", "refs/heads/$Branch")
}

$existingRemote = & git remote get-url origin 2>$null
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($existingRemote)) {
    Invoke-Git @("remote", "add", "origin", $RemoteUrl)
} elseif ($existingRemote.Trim() -ne $RemoteUrl) {
    Invoke-Git @("remote", "set-url", "origin", $RemoteUrl)
}
Write-Host "Remote 'origin' -> $RemoteUrl"

# Commit identity (only fills in blanks; never overwrites yours)
if (-not (& git config user.name 2>$null))   { Invoke-Git @("config", "user.name", "Arrestis") }
if (-not (& git config user.email 2>$null))  { Invoke-Git @("config", "user.email", "97264905+Arrestis@users.noreply.github.com") }

# --- Stage, sanity-check, commit --------------------------------------------
Invoke-Git @("add", "-A")

$staged = @(& git diff --cached --name-only)
$forbidden = @($staged | Where-Object { $_ -match '^(target|dist|shots|checks)/' -or $_ -match '\.(bat|cmd)$' })
if ($forbidden.Count -gt 0) {
    throw "Refusing to upload build artefacts or batch files: $($forbidden -join ', '). Check .gitignore."
}

if ($staged.Count -gt 0) {
    Write-Host "Committing $($staged.Count) file(s)..."
    Invoke-Git @("commit", "-m", $Message)
} elseif (Test-GitOk @("rev-parse", "HEAD")) {
    Write-Host "Nothing new to commit - uploading the existing commit."
} else {
    throw "Nothing is staged and there is no commit to upload. Check that source files exist in $RepoRoot."
}

$localSha = (& git rev-parse HEAD).Trim()
Write-Host "Local commit: $localSha"

# --- Push (force by default, as requested) -----------------------------------
if ($NoForce) {
    Invoke-Git @("push", "origin", "HEAD:$Branch")
} else {
    Write-Host "Force-pushing to origin/$Branch (this replaces the branch on GitHub)..."
    Invoke-Git @("push", "--force", "origin", "HEAD:$Branch")
}

# --- Verify the remote really matches ----------------------------------------
$remoteLine = (& git ls-remote origin "refs/heads/$Branch" 2>$null)
$remoteSha = if ($remoteLine) { ($remoteLine -split '\s+')[0].Trim() } else { "" }
if ($remoteSha -eq $localSha) {
    Write-Host ""
    Write-Host "Uploaded OK: https://github.com/Arrestis/ActionCraft/commit/$localSha" -ForegroundColor Green
} else {
    throw "Push finished but verification failed (local=$localSha remote=$remoteSha). Check https://github.com/Arrestis/ActionCraft"
}
