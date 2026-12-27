# Helper script to build, self-sign, and register the Sparse Package for local
# UserNotificationListener testing on Windows 10/11.
# Run in an elevated PowerShell prompt if trusting the dev certificate for the first time.
param(
    [string]$ExeDir = (Resolve-Path "$PSScriptRoot\..\target\release").Path,
    [string]$Publisher = "CN=KumoPixel Studio Dev",
    [string]$PackageOut = "$PSScriptRoot\DynamicIsland.msix"
)

$ErrorActionPreference = "Stop"

# Locate MakeAppx and SignTool from Windows 10/11 SDK.
$sdkBin = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object Name -Descending |
    Select-Object -First 1

if (-not $sdkBin) {
    throw "Windows SDK bin directory not found. Install the Windows 10/11 SDK first."
}

$makeAppx = Join-Path $sdkBin.FullName "x64\makeappx.exe"
$signTool = Join-Path $sdkBin.FullName "x64\signtool.exe"
$staging  = Join-Path $env:TEMP "dynamic-island-sparse"

if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
New-Item -ItemType Directory -Path "$staging\Assets" -Force | Out-Null
Copy-Item "$PSScriptRoot\AppxManifest.xml" "$staging\AppxManifest.xml"

# Create minimal valid PNG placeholder logos if you haven't supplied custom icons.
Add-Type -AssemblyName System.Drawing
foreach ($spec in @(
    @{ Name = "StoreLogo.png"; Size = 50 },
    @{ Name = "Square44x44Logo.png"; Size = 44 },
    @{ Name = "Square150x150Logo.png"; Size = 150 }
)) {
    $bmp = New-Object System.Drawing.Bitmap($spec.Size, $spec.Size)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::FromArgb(255, 10, 10, 13))
    $g.Dispose()
    $bmp.Save((Join-Path "$staging\Assets" $spec.Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

Write-Host "Packing sparse MSIX -> $PackageOut"
& $makeAppx pack /o /nv /d $staging /p $PackageOut

$cert = Get-ChildItem Cert:\CurrentUser\My |
    Where-Object { $_.Subject -eq $Publisher } |
    Select-Object -First 1

if (-not $cert) {
    Write-Host "Creating self-signed certificate for $Publisher"
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject $Publisher `
        -KeyUsage DigitalSignature `
        -FriendlyName "Dynamic Island Dev" `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
}

Write-Host "Signing sparse MSIX..."
& $signTool sign /fd SHA256 /sha1 $cert.Thumbprint $PackageOut

Write-Host "Registering sparse package with ExternalLocation = $ExeDir"
Add-AppxPackage -Path $PackageOut -ExternalLocation $ExeDir -ForceApplicationShutdown
Write-Host "Done! Remember to uncomment <msix ...> in packaging\app.manifest and rebuild."
