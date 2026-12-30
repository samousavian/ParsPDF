param(
    [string]$Path = ""
)

$ErrorActionPreference = "Stop"
$PortableExe = "$PSScriptRoot\bin\parspdf.exe"
$ExePath = "D:\DevTools\cargo-target\release\parspdf.exe"
$AltExePath = "D:\DevTools\cargo-target\x86_64-pc-windows-gnullvm\release\parspdf.exe"

if (Test-Path $PortableExe) {
    $ExePath = $PortableExe
} elseif ((-not (Test-Path $ExePath)) -and (Test-Path $AltExePath)) {
    $ExePath = $AltExePath
}

if (-not (Test-Path $ExePath)) {
    New-Item -ItemType Directory -Force -Path "D:\DevTools\tmp" | Out-Null
    $env:RUSTUP_HOME      = "D:\DevTools\rustup"
    $env:CARGO_HOME       = "D:\DevTools\cargo"
    $env:CARGO_TARGET_DIR = "D:\DevTools\cargo-target"
    $env:TMP              = "D:\DevTools\tmp"
    $env:TEMP             = "D:\DevTools\tmp"
    $env:PATH             = "D:\DevTools\cargo\bin;D:\DevTools\llvm-mingw\bin;$env:PATH"

    Write-Host "Building ParsPDF (--release)..." -ForegroundColor Cyan
    Push-Location "$PSScriptRoot\src-tauri"
    try {
        & cargo.exe build --release
        if ($LASTEXITCODE -ne 0) { throw "Build failed" }
        Copy-Item -Force "$PSScriptRoot\src-tauri\bin\pdfium.dll" "D:\DevTools\cargo-target\release\pdfium.dll"
    } finally {
        Pop-Location
    }
}

if ($Path -ne "") {
    Start-Process -FilePath $ExePath -ArgumentList "`"$Path`""
} else {
    Start-Process -FilePath $ExePath
}
