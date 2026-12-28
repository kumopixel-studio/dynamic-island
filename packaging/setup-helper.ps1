param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("InstallAdmin", "InstallUser", "UninstallAdmin", "UninstallUser", "RepairAndRestart")]
    [string]$Action,
    [Parameter(Mandatory = $true)]
    [string]$InstallDir,
    [switch]$ConfigureFirewall
)

$ErrorActionPreference = "Continue"
$InstallDir = $InstallDir.Trim().Trim('"').TrimEnd('\')

function Write-SetupLog([string]$Message) {
    try {
        $logDir = Join-Path $env:LOCALAPPDATA "DynamicIsland"
        if (-not (Test-Path $logDir)) { New-Item -ItemType Directory -Path $logDir -Force | Out-Null }
        $logFile = Join-Path $logDir "setup.log"
        $ts = Get-Date -Format "yyyy-MM-dd HH:mm:ss"
        Add-Content -Path $logFile -Value "[$ts] [$Action] $Message" -Encoding UTF8
    } catch {}
}

function Remove-OldSparsePackages([switch]$AllUsers) {
    try {
        $pkgs = @(Get-AppxPackage -Name "KumoPixelStudio.DynamicIsland" -ErrorAction SilentlyContinue)
        foreach ($pkg in $pkgs) {
            Write-SetupLog "Removing existing package: $($pkg.PackageFullName)"
            Remove-AppxPackage -Package $pkg.PackageFullName -ErrorAction SilentlyContinue
        }
        if ($AllUsers) {
            $allPkgs = @(Get-AppxPackage -AllUsers -Name "KumoPixelStudio.DynamicIsland" -ErrorAction SilentlyContinue)
            foreach ($pkg in $allPkgs) {
                Write-SetupLog "Removing existing all-users package: $($pkg.PackageFullName)"
                Remove-AppxPackage -Package $pkg.PackageFullName -AllUsers -ErrorAction SilentlyContinue
            }
        }
    } catch {
        Write-SetupLog "Remove-OldSparsePackages error: $($_.Exception.Message)"
    }
}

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
                    Write-SetupLog "Imported cert $($cert.Thumbprint) to LocalMachine\TrustedPeople"
                } else {
                    Write-SetupLog "Cert $($cert.Thumbprint) already in LocalMachine\TrustedPeople"
                }
            } catch {
                Write-SetupLog "Cert import to LocalMachine\TrustedPeople failed: $($_.Exception.Message)"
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
                Write-SetupLog "Firewall rules ensured (Private TCP 19420 / UDP 19421)"
            } catch {
                Write-SetupLog "Firewall rule configuration failed: $($_.Exception.Message)"
            }
        }
    }

    "InstallUser" {
        $cerPath = Join-Path $InstallDir "DynamicIsland-Dev.cer"
        if (Test-Path $cerPath) {
            try {
                $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerPath)
                $existingUser = Get-ChildItem Cert:\CurrentUser\TrustedPeople -ErrorAction SilentlyContinue |
                    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } |
                    Select-Object -First 1
                if (-not $existingUser) {
                    Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\CurrentUser\TrustedPeople" | Out-Null
                    Write-SetupLog "Imported cert $($cert.Thumbprint) to CurrentUser\TrustedPeople"
                }
            } catch {
                Write-SetupLog "Cert import to CurrentUser\TrustedPeople skipped/failed: $($_.Exception.Message)"
            }
        }

        $msixPath = Join-Path $InstallDir "DynamicIsland.msix"
        if (Test-Path $msixPath) {
            Remove-OldSparsePackages
            try {
                Add-AppxPackage -Path $msixPath -ExternalLocation $InstallDir -ForceApplicationShutdown -ErrorAction Stop
                Write-SetupLog "Registered Sparse Package successfully (ExternalLocation=$InstallDir)"
            } catch {
                Write-SetupLog "Add-AppxPackage FAILED: $($_.Exception.Message)"
            }
        } else {
            Write-SetupLog "MSIX not found at $msixPath"
        }
    }

    "RepairAndRestart" {
        Write-SetupLog "Starting RepairAndRestart for $InstallDir"
        $selfScript = $PSCommandPath
        try {
            $argList = "-NoProfile -ExecutionPolicy Bypass -File `"$selfScript`" -Action InstallAdmin -InstallDir `"$InstallDir`""
            Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -ArgumentList $argList -Wait
        } catch {
            Write-SetupLog "Admin elevation canceled or failed: $($_.Exception.Message)"
        }

        # Register Sparse Package under the current non-elevated interactive user context
        $cerPath = Join-Path $InstallDir "DynamicIsland-Dev.cer"
        if (Test-Path $cerPath) {
            try {
                $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerPath)
                $existingUser = Get-ChildItem Cert:\CurrentUser\TrustedPeople -ErrorAction SilentlyContinue |
                    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } |
                    Select-Object -First 1
                if (-not $existingUser) {
                    Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\CurrentUser\TrustedPeople" | Out-Null
                }
            } catch {}
        }

        $msixPath = Join-Path $InstallDir "DynamicIsland.msix"
        if (Test-Path $msixPath) {
            Remove-OldSparsePackages
            try {
                Add-AppxPackage -Path $msixPath -ExternalLocation $InstallDir -ForceApplicationShutdown -ErrorAction Stop
                Write-SetupLog "RepairAndRestart: Add-AppxPackage OK"
            } catch {
                Write-SetupLog "RepairAndRestart: Add-AppxPackage FAILED: $($_.Exception.Message)"
            }
        }

        Stop-Process -Name "dynamic-island" -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 350
        $exePath = Join-Path $InstallDir "dynamic-island.exe"
        if (Test-Path $exePath) {
            Start-Process -FilePath $exePath -WorkingDirectory $InstallDir
            Write-SetupLog "Restarted $exePath"
        }
    }

    "UninstallUser" {
        Stop-Process -Name "dynamic-island" -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 250
        Remove-OldSparsePackages -AllUsers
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
