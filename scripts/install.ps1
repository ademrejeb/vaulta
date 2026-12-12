# Install Vaulta on Windows from this checkout or a GitHub release.
# Never edits profiles; run `vaulta init` explicitly after installation.
[CmdletBinding()]
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\Vaulta\bin",
    [switch]$AddToPath,
    [switch]$SkipBuild,
    [switch]$FromRelease,
    [string]$Version = "",
    [switch]$InstallDependencies,
    [switch]$DryRun
)
$ErrorActionPreference = "Stop"
$RepoSlug = if ($env:VAULTA_REPO) { $env:VAULTA_REPO } else { "ademrejeb/vaulta" }
$Root = Split-Path -Parent $PSScriptRoot
$Asset = "vaulta-windows-x64.zip"

function Have([string]$command) { return $null -ne (Get-Command $command -ErrorAction SilentlyContinue) }
function Run([string]$program, [string[]]$arguments) {
    if ($DryRun) { Write-Host "DRY-RUN: $program $($arguments -join ' ')" -ForegroundColor DarkGray; return }
    & $program @arguments
    if ($LASTEXITCODE -ne 0) { throw "$program exited with $LASTEXITCODE" }
}
function Get-LatestVersion {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$RepoSlug/releases/latest" -Headers @{ "User-Agent" = "vaulta-installer" }
    if (-not $release.tag_name) { throw "Could not resolve the latest Vaulta release." }
    return $release.tag_name
}
function Install-FromRelease {
    $tag = if ($Version) { $Version } else { Get-LatestVersion }
    $version = $tag.TrimStart("v")
    $base = if ($env:VAULTA_RELEASE_BASE) { $env:VAULTA_RELEASE_BASE } else { "https://github.com/$RepoSlug/releases/download/v$version" }
    $tmp = Join-Path $env:TEMP ("vaulta-install-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    try {
        $archive = Join-Path $tmp $Asset
        Write-Host "Downloading $base/$Asset"
        if (-not $DryRun) {
            Invoke-WebRequest -Uri "$base/$Asset" -OutFile $archive -UseBasicParsing
            try {
                $sums = Join-Path $tmp "SHA256SUMS"
                Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile $sums -UseBasicParsing
                $line = Get-Content $sums | Where-Object { $_ -match [regex]::Escape($Asset) } | Select-Object -First 1
                if ($line) {
                    $expected = ($line -split '\s+')[0].ToLower()
                    $actual = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLower()
                    if ($expected -ne $actual) { throw "Checksum mismatch for $Asset" }
                }
            } catch {
                if ($_.Exception.Message -like "Checksum*") { throw }
            }
            Expand-Archive -Path $archive -DestinationPath $tmp -Force
        }
        $binary = Get-ChildItem -Path $tmp -Recurse -Filter vaulta.exe -File | Select-Object -First 1
        if (-not $binary) { throw "vaulta.exe was not found in the release archive." }
        # The extraction directory is removed by finally, so stage the binary
        # outside it before returning to the installer.
        $staged = Join-Path $env:TEMP ("vaulta-release-" + [guid]::NewGuid().ToString("N") + ".exe")
        Copy-Item $binary.FullName $staged -Force
        return $staged
    } finally {
        if (-not $DryRun) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue }
    }
}
if ($InstallDependencies) {
    $depArgs = @(); if ($DryRun) { $depArgs += "-DryRun" }
    & (Join-Path $PSScriptRoot "install-deps.ps1") @depArgs
}
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) { $env:Path = "$cargoBin;$env:Path" }
if ($FromRelease) { $binary = Install-FromRelease }
else {
    if (-not $SkipBuild) {
        if (-not (Have cargo)) { throw "cargo is not installed. Rerun with -InstallDependencies or install Rust from https://rustup.rs" }
        Write-Host "Building Vaulta (release)..."
        Run cargo @("build", "--release", "--locked", "-p", "vaulta-cli", "--manifest-path", (Join-Path $Root "Cargo.toml"))
    }
    $binary = Join-Path $Root "target\release\vaulta.exe"
}
if ($DryRun) { Write-Host "DRY-RUN: install $binary -> $(Join-Path $InstallDir 'vaulta.exe')"; return }
if (-not (Test-Path $binary)) { throw "Binary not found at $binary. Build failed?" }
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item $binary (Join-Path $InstallDir "vaulta.exe") -Force
if ($stagedBinary) { Remove-Item $stagedBinary -Force -ErrorAction SilentlyContinue }
& (Join-Path $InstallDir "vaulta.exe") --version
Write-Host "Installed: $(Join-Path $InstallDir 'vaulta.exe')" -ForegroundColor Green
$userPath = [Environment]::GetEnvironmentVariable("Path", "User"); $parts = @()
if ($userPath) { $parts = $userPath.Split(';') | Where-Object { $_ } }
if ($parts -notcontains $InstallDir) {
    if ($AddToPath) {
        [Environment]::SetEnvironmentVariable("Path", ((@($parts) + $InstallDir) -join ';'), "User")
        Write-Host "Added $InstallDir to the user PATH. Open a new terminal."
    } else { Write-Host "Add this directory to PATH: $InstallDir" }
}
Write-Host ""
Write-Host "Next:"
Write-Host "  vaulta doctor       # verify database/config/clipboard"
Write-Host "  vaulta init         # install shell integration (asks first)"
Write-Host "  vaulta              # open the TUI"
Write-Host "Capture is opt-in: vaulta capture enable"
