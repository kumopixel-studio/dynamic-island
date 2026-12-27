# Dynamic Island 卸载脚本
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\DynamicIsland"
)

$ErrorActionPreference = "SilentlyContinue"

Stop-Process -Name "dynamic-island" -Force
Start-Sleep -Milliseconds 300

$pkg = Get-AppxPackage -Name "KumoPixelStudio.DynamicIsland"
if ($pkg) {
    Remove-AppxPackage -Package $pkg.PackageFullName
}

Remove-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -ErrorAction SilentlyContinue
Remove-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -ErrorAction SilentlyContinue

$desktopLink = Join-Path ([Environment]::GetFolderPath("Desktop")) "灵动岛.lnk"
$startLink = Join-Path ([Environment]::GetFolderPath("StartMenu")) "Programs\灵动岛.lnk"
Remove-Item $desktopLink -Force
Remove-Item $startLink -Force

if (Test-Path $InstallDir) {
    Remove-Item $InstallDir -Recurse -Force
}

Write-Host "已卸载 Dynamic Island（灵动岛）。" -ForegroundColor Green
