param(
    [switch]$DesktopShortcut
)

$ErrorActionPreference = "Stop"

$AppName = "ParsPDF"
# UTF-8 BOM-independent Persian labels (works identically in Windows PowerShell 5.1 and pwsh 7+)
$PersianSubtitle = [regex]::Unescape("\u0648\u06CC\u0631\u0627\u06CC\u0634\u06AF\u0631 \u0641\u0648\u0642\u200C\u0633\u0631\u06CC\u0639 PDF \u0641\u0627\u0631\u0633\u06CC")
$AppDisplayDesc = "ParsPDF - $PersianSubtitle"
$DocTypeDesc = [regex]::Unescape("\u0633\u0646\u062F PDF (ParsPDF)")
$AppId = "com.amir.parspdf"
$AppVersion = "0.1.1"
$Publisher = "ParsPDF"

$RepoRoot = $PSScriptRoot
$BinDir = if (Test-Path -LiteralPath (Join-Path $RepoRoot "parspdf.exe")) { $RepoRoot } else { Join-Path $RepoRoot "bin" }
$SourceExe = Join-Path $BinDir "parspdf.exe"
$SourcePdfium = Join-Path $BinDir "pdfium.dll"
$SourceWv2 = Join-Path $BinDir "WebView2Loader.dll"
$SourceIcon = if (Test-Path -LiteralPath (Join-Path $RepoRoot "icon.ico")) { Join-Path $RepoRoot "icon.ico" } else { Join-Path $RepoRoot "src-tauri\icons\icon.ico" }
$SourceUninstaller = Join-Path $RepoRoot "uninstall-windows.ps1"

if (-not (Test-Path -LiteralPath $SourceExe)) {
    throw "Executable not found at '$SourceExe'. Run .\ParsPDF\run-app.ps1 first."
}
if (-not (Test-Path -LiteralPath $SourcePdfium)) {
    throw "pdfium.dll not found at '$SourcePdfium'."
}

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\ParsPDF"
$InstalledExe = Join-Path $InstallDir "parspdf.exe"
$InstalledIcon = Join-Path $InstallDir "icon.ico"
$InstalledUninstaller = Join-Path $InstallDir "uninstall.ps1"

# Stop running installed instance if upgrading in-place
Get-Process -Name "parspdf" -ErrorAction SilentlyContinue | ForEach-Object {
    try {
        if ($_.Path -and ($_.Path -ieq $InstalledExe)) {
            Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 250
        }
    } catch {}
}

# 1. Copy standalone binaries & assets into %LOCALAPPDATA%\Programs\ParsPDF
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $SourceExe -Destination $InstalledExe -Force
Copy-Item -LiteralPath $SourcePdfium -Destination (Join-Path $InstallDir "pdfium.dll") -Force

if (Test-Path -LiteralPath $SourceWv2) {
    Copy-Item -LiteralPath $SourceWv2 -Destination (Join-Path $InstallDir "WebView2Loader.dll") -Force
}
if (Test-Path -LiteralPath $SourceIcon) {
    Copy-Item -LiteralPath $SourceIcon -Destination $InstalledIcon -Force
}
if (Test-Path -LiteralPath $SourceUninstaller) {
    Copy-Item -LiteralPath $SourceUninstaller -Destination $InstalledUninstaller -Force
}

$IconRef = if (Test-Path -LiteralPath $InstalledIcon) { "$InstalledIcon,0" } else { "$InstalledExe,0" }

# 2. Create Start Menu shortcut (Start Menu -> All apps + Windows Search)
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-Item -ItemType Directory -Force -Path $StartMenuDir | Out-Null
$StartMenuLnk = Join-Path $StartMenuDir "ParsPDF.lnk"

$WshShell = New-Object -ComObject WScript.Shell
$Shortcut = $WshShell.CreateShortcut($StartMenuLnk)
$Shortcut.TargetPath = $InstalledExe
$Shortcut.WorkingDirectory = $InstallDir
$LnkTooltip = "ParsPDF - Fast Native Persian PDF Editor"
$Shortcut.IconLocation = $IconRef
$Shortcut.Description = $LnkTooltip
$Shortcut.Save()

if ($DesktopShortcut) {
    $DesktopLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "ParsPDF.lnk"
    $DShortcut = $WshShell.CreateShortcut($DesktopLnk)
    $DShortcut.TargetPath = $InstalledExe
    $DShortcut.WorkingDirectory = $InstallDir
    $DShortcut.IconLocation = $IconRef
    $DShortcut.Description = $LnkTooltip
    $DShortcut.Save()
}

# 3. Register in Windows Settings -> Apps -> Installed apps (HKCU Uninstall)
$TotalBytes = (Get-ChildItem -LiteralPath $InstallDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
$EstimatedSizeKB = [int][Math]::Ceiling($TotalBytes / 1024.0)
$UninstallCmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$InstalledUninstaller`" -Silent"

$Hkcu = [Microsoft.Win32.Registry]::CurrentUser

$UninstallKey = $Hkcu.CreateSubKey("Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId")
try {
    $UninstallKey.SetValue("DisplayName", $AppName, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("DisplayVersion", $AppVersion, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("Publisher", $Publisher, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("DisplayIcon", $IconRef, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("InstallLocation", $InstallDir, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("InstallDate", (Get-Date -Format "yyyyMMdd"), [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("UninstallString", $UninstallCmd, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("QuietUninstallString", $UninstallCmd, [Microsoft.Win32.RegistryValueKind]::String)
    $UninstallKey.SetValue("EstimatedSize", $EstimatedSizeKB, [Microsoft.Win32.RegistryValueKind]::DWord)
    $UninstallKey.SetValue("NoModify", 1, [Microsoft.Win32.RegistryValueKind]::DWord)
    $UninstallKey.SetValue("NoRepair", 1, [Microsoft.Win32.RegistryValueKind]::DWord)
} finally {
    $UninstallKey.Close()
}

# 4. Register App Paths (Win+R -> parspdf)
$AppPathKey = $Hkcu.CreateSubKey("Software\Microsoft\Windows\CurrentVersion\App Paths\parspdf.exe")
try {
    $AppPathKey.SetValue("", $InstalledExe, [Microsoft.Win32.RegistryValueKind]::String)
    $AppPathKey.SetValue("Path", $InstallDir, [Microsoft.Win32.RegistryValueKind]::String)
} finally {
    $AppPathKey.Close()
}

# 5. Register Default Apps Capabilities & .pdf "Open with" list (non-intrusive)
$OpenCommand = "`"$InstalledExe`" `"%1`""

$AppsExeKey = $Hkcu.CreateSubKey("Software\Classes\Applications\parspdf.exe")
try {
    $AppsExeKey.SetValue("FriendlyAppName", $AppName, [Microsoft.Win32.RegistryValueKind]::String)
} finally {
    $AppsExeKey.Close()
}

$AppsIconKey = $Hkcu.CreateSubKey("Software\Classes\Applications\parspdf.exe\DefaultIcon")
try { $AppsIconKey.SetValue("", $IconRef, [Microsoft.Win32.RegistryValueKind]::String) } finally { $AppsIconKey.Close() }

$AppsTypesKey = $Hkcu.CreateSubKey("Software\Classes\Applications\parspdf.exe\SupportedTypes")
try { $AppsTypesKey.SetValue(".pdf", "", [Microsoft.Win32.RegistryValueKind]::String) } finally { $AppsTypesKey.Close() }

$AppsCmdKey = $Hkcu.CreateSubKey("Software\Classes\Applications\parspdf.exe\shell\open\command")
try { $AppsCmdKey.SetValue("", $OpenCommand, [Microsoft.Win32.RegistryValueKind]::String) } finally { $AppsCmdKey.Close() }

$ProgIdKey = $Hkcu.CreateSubKey("Software\Classes\ParsPDF.Document")
try {
    $ProgIdKey.SetValue("", $DocTypeDesc, [Microsoft.Win32.RegistryValueKind]::String)
    $ProgIdKey.SetValue("FriendlyTypeName", $DocTypeDesc, [Microsoft.Win32.RegistryValueKind]::String)
} finally {
    $ProgIdKey.Close()
}

$ProgIconKey = $Hkcu.CreateSubKey("Software\Classes\ParsPDF.Document\DefaultIcon")
try { $ProgIconKey.SetValue("", $IconRef, [Microsoft.Win32.RegistryValueKind]::String) } finally { $ProgIconKey.Close() }

$ProgCmdKey = $Hkcu.CreateSubKey("Software\Classes\ParsPDF.Document\shell\open\command")
try { $ProgCmdKey.SetValue("", $OpenCommand, [Microsoft.Win32.RegistryValueKind]::String) } finally { $ProgCmdKey.Close() }

$OpenWithKey = $Hkcu.CreateSubKey("Software\Classes\.pdf\OpenWithProgids")
try { $OpenWithKey.SetValue("ParsPDF.Document", "", [Microsoft.Win32.RegistryValueKind]::String) } finally { $OpenWithKey.Close() }

$CapKey = $Hkcu.CreateSubKey("Software\ParsPDF\Capabilities")
try {
    $CapKey.SetValue("ApplicationName", $AppName, [Microsoft.Win32.RegistryValueKind]::String)
    $CapKey.SetValue("ApplicationDescription", $AppDisplayDesc, [Microsoft.Win32.RegistryValueKind]::String)
} finally {
    $CapKey.Close()
}

$CapAssocKey = $Hkcu.CreateSubKey("Software\ParsPDF\Capabilities\FileAssociations")
try { $CapAssocKey.SetValue(".pdf", "ParsPDF.Document", [Microsoft.Win32.RegistryValueKind]::String) } finally { $CapAssocKey.Close() }

$RegAppsKey = $Hkcu.CreateSubKey("Software\RegisteredApplications")
try { $RegAppsKey.SetValue("ParsPDF", "Software\ParsPDF\Capabilities", [Microsoft.Win32.RegistryValueKind]::String) } finally { $RegAppsKey.Close() }

# 6. Notify Windows Shell & Start Menu indexer immediately
$ShellNotifyDef = @"
using System;
using System.Runtime.InteropServices;
public static class ParsPdfShellNotifyInstall {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, string dwItem2);

    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
try {
    Add-Type -TypeDefinition $ShellNotifyDef -ErrorAction SilentlyContinue | Out-Null
    # SHCNE_CREATE (0x0002) + SHCNE_UPDATEDIR (0x1000) with SHCNF_PATHW (0x0005) | SHCNF_FLUSHNOWAIT (0x3000)
    [ParsPdfShellNotifyInstall]::SHChangeNotify(0x00000002, 0x3005, $StartMenuLnk, $null)
    [ParsPdfShellNotifyInstall]::SHChangeNotify(0x00001000, 0x3005, $StartMenuDir, $null)
    # SHCNE_ASSOCCHANGED (0x08000000)
    [ParsPdfShellNotifyInstall]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
} catch {}

Write-Host "ParsPDF installed and registered in Windows!" -ForegroundColor Green
Write-Host "  Install Location : $InstallDir"
Write-Host "  Start Menu       : $StartMenuLnk"
Write-Host "  Installed Apps   : HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId"
