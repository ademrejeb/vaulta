# Install Vaulta build dependencies on Windows.
# Rust + MSVC are required to build from source. Git is optional.
[CmdletBinding()]
param([switch]$WithGit, [switch]$InstallBuildTools, [switch]$DryRun)
$ErrorActionPreference = "Stop"
function Say([string]$m) { Write-Host $m -ForegroundColor Cyan }
function Have([string]$c) { return $null -ne (Get-Command $c -ErrorAction SilentlyContinue) }
function Run([string]$p, [string[]]$a) {
    if ($DryRun) { Write-Host "DRY-RUN: $p $($a -join ' ')" -ForegroundColor DarkGray; return }
    & $p @a; if ($LASTEXITCODE -ne 0) { throw "$p exited with $LASTEXITCODE" }
}
function Test-MsvcLinker {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $path = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($LASTEXITCODE -eq 0 -and $path) { return $true }
    }
    return $false
}
Say "Vaulta Windows dependency check"
if (-not (Have cargo)) {
    if (Have winget) { Run winget @("install", "-e", "--id", "Rustlang.Rustup", "--accept-package-agreements", "--accept-source-agreements", "--silent") }
    else {
        $target = Join-Path $env:TEMP "rustup-init.exe"
        if (-not $DryRun) { Invoke-WebRequest -Uri "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe" -OutFile $target }
        Run $target @("-y", "--profile", "minimal", "--default-toolchain", "stable")
    }
    $env:Path = "$(Join-Path $env:USERPROFILE '.cargo\bin');$env:Path"
} else { $v = (cargo --version 2>&1); Say "Rust: $v" }
if (-not (Test-MsvcLinker)) {
    if ($InstallBuildTools -and (Have winget)) {
        Say "Installing Visual Studio 2022 Build Tools (C++ workload)..."
        Run winget @("install", "-e", "--id", "Microsoft.VisualStudio.2022.BuildTools", "--accept-package-agreements", "--accept-source-agreements", "--override", "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended")
    } else {
        Write-Warning "MSVC C++ linker not detected. Install Build Tools with the C++ workload, or rerun with -InstallBuildTools."
        Write-Warning "https://visualstudio.microsoft.com/visual-cpp-build-tools/"
    }
} else { Say "MSVC C++ linker: detected" }
if ($WithGit -and -not (Have git)) {
    if (Have winget) { Run winget @("install", "-e", "--id", "Git.Git", "--accept-package-agreements", "--accept-source-agreements", "--silent") }
    else { Write-Warning "Install Git: https://git-scm.com/download/win" }
}
Say "Dependency check complete."
