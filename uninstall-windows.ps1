param(
    [switch]$Silent
)

$ErrorActionPreference = "SilentlyContinue"

$AppId = "com.amir.parspdf"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\ParsPDF"
$StartMenuShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\ParsPDF.lnk"
$DesktopShortcut = Join-Path ([Environment]::GetFolderPath("Desktop")) "ParsPDF.lnk"

# Stop running installed instance if open
Get-Process -Name "parspdf" -ErrorAction SilentlyContinue | ForEach-Object {
    try {
        if ($_.Path -and ($_.Path -ieq (Join-Path $InstallDir "parspdf.exe"))) {
            Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
        }
    } catch {}
}
Start-Sleep -Milliseconds 250

# Move CWD outside install directory before deleting files
Set-Location $env:TEMP

# Remove shortcuts
if (Test-Path -LiteralPath $StartMenuShortcut) {
    Remove-Item -LiteralPath $StartMenuShortcut -Force
}
if (Test-Path -LiteralPath $DesktopShortcut) {
    Remove-Item -LiteralPath $DesktopShortcut -Force
}

# Remove Windows Registry entries (HKCU)
$Hkcu = [Microsoft.Win32.Registry]::CurrentUser
$SubKeysToDelete = @(
    "Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId",
    "Software\Microsoft\Windows\CurrentVersion\App Paths\parspdf.exe",
    "Software\Classes\Applications\parspdf.exe",
    "Software\Classes\ParsPDF.Document",
    "Software\ParsPDF"
)

foreach ($subKey in $SubKeysToDelete) {
    try { $Hkcu.DeleteSubKeyTree($subKey, $false) } catch {}
}

try {
    $OpenWithKey = $Hkcu.OpenSubKey("Software\Classes\.pdf\OpenWithProgids", $true)
    if ($null -ne $OpenWithKey) {
        $OpenWithKey.DeleteValue("ParsPDF.Document", $false)
        $OpenWithKey.Close()
    }
} catch {}

try {
    $RegAppsKey = $Hkcu.OpenSubKey("Software\RegisteredApplications", $true)
    if ($null -ne $RegAppsKey) {
        $RegAppsKey.DeleteValue("ParsPDF", $false)
        $RegAppsKey.Close()
    }
} catch {}

# Remove installed files
if (Test-Path -LiteralPath $InstallDir) {
    Remove-Item -LiteralPath $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $InstallDir) {
        Start-Process -FilePath "cmd.exe" -ArgumentList "/c ping 127.0.0.1 -n 2 > nul & rmdir /s /q `"$InstallDir`"" -WindowStyle Hidden
    }
}

# Notify Windows Shell to refresh Start Menu, Installed Apps, and File Associations
$ShellNotifyDef = @"
using System;
using System.Runtime.InteropServices;
public static class ParsPdfShellNotifyUninstall {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
try {
    Add-Type -TypeDefinition $ShellNotifyDef -ErrorAction SilentlyContinue | Out-Null
    [ParsPdfShellNotifyUninstall]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
} catch {}

if (-not $Silent) {
    Write-Host "ParsPDF has been removed from Windows applications." -ForegroundColor Green
}
