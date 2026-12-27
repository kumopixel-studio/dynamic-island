# 打包、签名并注册 Dynamic Island Sparse Package（稀疏包）以开启 Windows 全部系统通知接管。
#
# 用法：
#   1. 先打包并签名（普通用户权限即可）：
#      .\packaging\register-sparse.ps1 -PackOnly
#   2. 信任开发证书并注册稀疏包（需要管理员 PowerShell 执行一次）：
#      .\packaging\register-sparse.ps1 -Build
param(
    [switch]$Build,
    [switch]$PackOnly,
    [string]$ExeDir = "$PSScriptRoot\..\target\release",
    [string]$Publisher = "CN=KumoPixel Studio Dev",
    [string]$PackageOut = "$PSScriptRoot\DynamicIsland.msix",
    [string]$CertOut = "$PSScriptRoot\DynamicIsland-Dev.cer"
)

$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path "$PSScriptRoot\..").Path
if ($Build) {
    Write-Host "正在编译启用 sparse-package 身份的 Release 版本..." -ForegroundColor Cyan
    Push-Location $repoRoot
    try {
        cargo build --release --features sparse-package
        if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }
    } finally {
        Pop-Location
    }
}

$exeDirResolved = (Resolve-Path $ExeDir).Path

# 查找 Windows 10/11 SDK 中的 makeappx.exe 与 signtool.exe
$sdkBin = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object Name -Descending |
    Select-Object -First 1

if (-not $sdkBin) {
    throw "未找到 Windows SDK bin 目录，请先安装 Windows 10/11 SDK。"
}

$makeAppx = Join-Path $sdkBin.FullName "x64\makeappx.exe"
$signTool = Join-Path $sdkBin.FullName "x64\signtool.exe"
$staging  = Join-Path $env:TEMP "dynamic-island-sparse"

if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
New-Item -ItemType Directory -Path "$staging\Assets" -Force | Out-Null
Copy-Item "$PSScriptRoot\AppxManifest.xml" "$staging\AppxManifest.xml"

# 生成简洁的灵动岛黑底胶囊占位图标
Add-Type -AssemblyName System.Drawing
foreach ($spec in @(
    @{ Name = "StoreLogo.png"; Size = 50 },
    @{ Name = "Square44x44Logo.png"; Size = 44 },
    @{ Name = "Square150x150Logo.png"; Size = 150 }
)) {
    $s = $spec.Size
    $bmp = New-Object System.Drawing.Bitmap($s, $s)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::FromArgb(255, 10, 10, 13))
    $pw = [int]($s * 0.68)
    $ph = [int]($s * 0.28)
    $px = [int](($s - $pw) / 2)
    $py = [int](($s - $ph) / 2)
    $r = [int]($ph / 2)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($px, $py, $r * 2, $r * 2, 90, 180)
    $path.AddArc($px + $pw - $r * 2, $py, $r * 2, $r * 2, 270, 180)
    $path.CloseFigure()
    $brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 240, 242, 248))
    $g.FillPath($brush, $path)
    $brush.Dispose()
    $path.Dispose()
    $g.Dispose()
    $bmp.Save((Join-Path "$staging\Assets" $spec.Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

Write-Host "正在打包 Sparse MSIX -> $PackageOut" -ForegroundColor Cyan
& $makeAppx pack /o /nv /d $staging /p $PackageOut | Out-Host
if ($LASTEXITCODE -ne 0) { throw "makeappx 打包失败" }

$cert = Get-ChildItem Cert:\CurrentUser\My |
    Where-Object { $_.Subject -eq $Publisher } |
    Select-Object -First 1

if (-not $cert) {
    Write-Host "正在创建自签名开发证书: $Publisher" -ForegroundColor Cyan
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject $Publisher `
        -KeyUsage DigitalSignature `
        -FriendlyName "Dynamic Island Dev" `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
}

Write-Host "正在签名 MSIX..." -ForegroundColor Cyan
& $signTool sign /fd SHA256 /sha1 $cert.Thumbprint $PackageOut | Out-Host
if ($LASTEXITCODE -ne 0) { throw "signtool 签名失败" }

Export-Certificate -Cert $cert -FilePath $CertOut -Force | Out-Null
Write-Host "已导出公钥证书 -> $CertOut" -ForegroundColor Green

if ($PackOnly) {
    Write-Host "打包与签名已完成 (-PackOnly)。如需注册到系统，请用管理员 PowerShell 运行本脚本（不加 -PackOnly）。" -ForegroundColor Yellow
    return
}

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$trusted = Get-ChildItem Cert:\LocalMachine\TrustedPeople -ErrorAction SilentlyContinue |
    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } |
    Select-Object -First 1

if (-not $trusted) {
    if (-not $isAdmin) {
        Write-Warning "需要将自签名证书导入 LocalMachine\TrustedPeople，请使用【管理员 PowerShell】重新运行本脚本："
        Write-Host "  powershell -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Build" -ForegroundColor Yellow
        exit 2
    }
    Write-Host "正在将开发证书导入 LocalMachine\TrustedPeople..." -ForegroundColor Cyan
    Import-Certificate -FilePath $CertOut -CertStoreLocation "Cert:\LocalMachine\TrustedPeople" | Out-Null
}

Write-Host "正在注册 Sparse Package（ExternalLocation = $exeDirResolved）..." -ForegroundColor Cyan
Add-AppxPackage -Path $PackageOut -ExternalLocation $exeDirResolved -ForceApplicationShutdown

Write-Host ""
Write-Host "注册成功！下一步：" -ForegroundColor Green
Write-Host "  1. 启动 $exeDirResolved\dynamic-island.exe，在系统弹出的通知权限对话框中点击【允许】。"
Write-Host "  2. 如不想看到 Windows 右下角重复弹窗，右键托盘图标 ->【打开勿扰 / 专注模式设置】开启勿扰模式即可（消息仍会进入灵动岛）。"
