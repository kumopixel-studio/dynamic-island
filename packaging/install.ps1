# Dynamic Island 一键安装脚本（含 Sparse Package 全部系统通知接管）
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\DynamicIsland",
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host "正在请求管理员权限以注册系统通知组件..." -ForegroundColor Cyan
    $argList = "-ExecutionPolicy Bypass -File `"$PSCommandPath`" -InstallDir `"$InstallDir`""
    if ($NoLaunch) { $argList += " -NoLaunch" }
    Start-Process powershell.exe -Verb RunAs -ArgumentList $argList -Wait
    exit $LASTEXITCODE
}

$src = $PSScriptRoot
Stop-Process -Name "dynamic-island" -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
Copy-Item (Join-Path $src "dynamic-island.exe") (Join-Path $InstallDir "dynamic-island.exe") -Force
Copy-Item (Join-Path $src "DynamicIsland.msix") (Join-Path $InstallDir "DynamicIsland.msix") -Force
Copy-Item (Join-Path $src "DynamicIsland-Dev.cer") (Join-Path $InstallDir "DynamicIsland-Dev.cer") -Force
Copy-Item (Join-Path $src "uninstall.ps1") (Join-Path $InstallDir "uninstall.ps1") -Force
if (Test-Path (Join-Path $src "LICENSE")) {
    Copy-Item (Join-Path $src "LICENSE") (Join-Path $InstallDir "LICENSE") -Force
}

Write-Host "正在导入应用签名证书到 TrustedPeople..." -ForegroundColor Cyan
$cerPath = Join-Path $InstallDir "DynamicIsland-Dev.cer"
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerPath)
$existing = Get-ChildItem Cert:\LocalMachine\TrustedPeople -ErrorAction SilentlyContinue |
    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } |
    Select-Object -First 1
if (-not $existing) {
    Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\TrustedPeople" | Out-Null
}

Write-Host "正在注册 Sparse Package 通知身份..." -ForegroundColor Cyan
$oldPkgs = @(Get-AppxPackage -Name "KumoPixelStudio.DynamicIsland" -ErrorAction SilentlyContinue)
foreach ($p in $oldPkgs) {
    Remove-AppxPackage -Package $p.PackageFullName -ErrorAction SilentlyContinue
}
Add-AppxPackage -Path (Join-Path $InstallDir "DynamicIsland.msix") -ExternalLocation $InstallDir -ForceApplicationShutdown

Write-Host "正在配置局域网手机同步防火墙规则（仅专用网络）..." -ForegroundColor Cyan
if (-not (Get-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -ErrorAction SilentlyContinue)) {
    New-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 19420 -Profile Private | Out-Null
}
if (-not (Get-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -ErrorAction SilentlyContinue)) {
    New-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -Direction Inbound -Action Allow -Protocol UDP -LocalPort 19421 -Profile Private | Out-Null
}

# 创建桌面与开始菜单快捷方式
$exePath = Join-Path $InstallDir "dynamic-island.exe"
$wsh = New-Object -ComObject WScript.Shell
$desktopLink = Join-Path ([Environment]::GetFolderPath("Desktop")) "灵动岛.lnk"
$startMenuDir = Join-Path ([Environment]::GetFolderPath("StartMenu")) "Programs"
$startLink = Join-Path $startMenuDir "灵动岛.lnk"

foreach ($lnkPath in @($desktopLink, $startLink)) {
    $shortcut = $wsh.CreateShortcut($lnkPath)
    $shortcut.TargetPath = $exePath
    $shortcut.WorkingDirectory = $InstallDir
    $shortcut.Description = "Dynamic Island 原生灵动岛"
    $shortcut.Save()
}

Write-Host ""
Write-Host "安装完成！安装目录: $InstallDir" -ForegroundColor Green
Write-Host "提示: 首次启动请在系统弹出的通知权限对话框中点击【允许】。" -ForegroundColor Yellow

if (-not $NoLaunch) {
    Start-Process -FilePath $exePath
}
