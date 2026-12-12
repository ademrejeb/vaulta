# Remove the Vaulta binary. Data and shell integration are preserved.
param([string]$InstallDir = "$env:LOCALAPPDATA\Vaulta\bin")
$binary = Join-Path $InstallDir "vaulta.exe"
if (Test-Path $binary) { Remove-Item $binary -Force; Write-Host "Removed $binary" }
else { Write-Host "No binary at $binary" }
Write-Host "The Vaulta database/config and shell integration were left untouched."
Write-Host "Edit the PowerShell profile or use the documented uninstall step, then remove data only if intended."
