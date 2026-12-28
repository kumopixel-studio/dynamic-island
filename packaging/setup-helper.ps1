param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("InstallAdmin", "InstallUser", "UninstallAdmin", "UninstallUser")]
    [string]$Action,
    [Parameter(Mandatory = $true)]
    [string]$InstallDir,
    [switch]$ConfigureFirewall
)

$ErrorActionPreference = "Continue"
$InstallDir = $InstallDir.Trim().Trim('"').TrimEnd('\')

switch ($Action) {
    "InstallAdmin" {
        $cerPath = Join-Path $InstallDir "DynamicIsland-Dev.cer"
        if (Test-Path $cerPath) {
            try {
                $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerPath)
                $existing = Get-ChildItem Cert:\LocalMachine\TrustedPeople -ErrorAction SilentlyContinue |
                    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } |
                    Select-Object -First 1
                if (-not $existing) {
                    Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\TrustedPeople" | Out-Null
                }
            } catch {
                Write-Warning "导入签名证书到 TrustedPeople 失败: $($_.Exception.Message)"
            }
        }

        if ($ConfigureFirewall) {
            try {
                if (-not (Get-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -ErrorAction SilentlyContinue)) {
                    New-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 19420 -Profile Private | Out-Null
                }
                if (-not (Get-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -ErrorAction SilentlyContinue)) {
                    New-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -Direction Inbound -Action Allow -Protocol UDP -LocalPort 19421 -Profile Private | Out-Null
                }
            } catch {
                Write-Warning "配置防火墙规则失败: $($_.Exception.Message)"
            }
        }
    }

    "InstallUser" {
        $msixPath = Join-Path $InstallDir "DynamicIsland.msix"
        if (Test-Path $msixPath) {
            try {
                Add-AppxPackage -Path $msixPath -ExternalLocation $InstallDir -ForceApplicationShutdown -ErrorAction Stop
            } catch {
                Write-Warning "注册 Sparse Package 失败（仍可以便携模式运行）: $($_.Exception.Message)"
            }
        }
    }

    "UninstallUser" {
        Stop-Process -Name "dynamic-island" -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 250
        try {
            $pkgs = @(Get-AppxPackage -Name "KumoPixelStudio.DynamicIsland" -ErrorAction SilentlyContinue)
            foreach ($pkg in $pkgs) {
                Remove-AppxPackage -Package $pkg.PackageFullName -ErrorAction SilentlyContinue
            }
            $allPkgs = @(Get-AppxPackage -AllUsers -Name "KumoPixelStudio.DynamicIsland" -ErrorAction SilentlyContinue)
            foreach ($pkg in $allPkgs) {
                Remove-AppxPackage -Package $pkg.PackageFullName -AllUsers -ErrorAction SilentlyContinue
            }
        } catch {}
    }

    "UninstallAdmin" {
        Stop-Process -Name "dynamic-island" -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 250
        try {
            Remove-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-TCP" -ErrorAction SilentlyContinue
            Remove-NetFirewallRule -DisplayName "DynamicIsland-PhoneSync-UDP" -ErrorAction SilentlyContinue
        } catch {}
    }
}
