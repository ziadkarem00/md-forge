# Reproducible staging script for MD Forge v1.1.0 bundled local OCR & PDFium assets.
# NOTE: This script is a build/dev helper only; it is NOT bundled in the desktop app.
# End users receive the staged binaries inside resources/ocr and resources/pdfium directly.

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$ocrDir = Join-Path $repoRoot "src-tauri\resources\ocr"
$tessdataDir = Join-Path $ocrDir "tessdata"
$pdfiumDir = Join-Path $repoRoot "src-tauri\resources\pdfium"

$tmpRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("mdforge-ocr-stage-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force -Path $tmpRoot, $ocrDir, $tessdataDir, $pdfiumDir | Out-Null

try {
    # 1. Tesseract OCR 5.5.6 Windows x64 (Apache-2.0)
    $tessUrl = "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe"
    $tessSetup = Join-Path $tmpRoot "tesseract-setup.exe"
    $tessExtract = Join-Path $tmpRoot "tesseract-installed"

    Write-Host "Downloading Tesseract 5.5.6 Windows x64 setup..."
    Invoke-WebRequest -Uri $tessUrl -OutFile $tessSetup -UseBasicParsing

    Write-Host "Unpacking Tesseract to temporary directory..."
    $proc = Start-Process -FilePath $tessSetup -ArgumentList "/S", "/D=$tessExtract" -Wait -PassThru
    if ($proc.ExitCode -ne 0) {
        throw "Tesseract installer exited with code $($proc.ExitCode)"
    }
    Start-Sleep -Seconds 2

    if (-not (Test-Path (Join-Path $tessExtract "tesseract.exe"))) {
        throw "tesseract.exe not found at $tessExtract"
    }

    Write-Host "Copying tesseract.exe, runtime DLLs, and license into $ocrDir..."
    Copy-Item -Path (Join-Path $tessExtract "tesseract.exe") -Destination $ocrDir -Force
    Get-ChildItem -Path $tessExtract -Filter "*.dll" -File | Copy-Item -Destination $ocrDir -Force
    foreach ($lic in @("LICENSE", "LICENSE.txt", "doc\LICENSE", "AUTHORS")) {
        $cand = Join-Path $tessExtract $lic
        if (Test-Path $cand) {
            Copy-Item -Path $cand -Destination (Join-Path $ocrDir ([System.IO.Path]::GetFileName($cand))) -Force
        }
    }

    # Clean up temporary Tesseract install cleanly via its uninstaller if present
    $uninst = Join-Path $tessExtract "uninstall.exe"
    if (Test-Path $uninst) {
        Write-Host "Cleaning up temporary Tesseract installation..."
        Start-Process -FilePath $uninst -ArgumentList "/S", "_?=$tessExtract" -Wait | Out-Null
        Start-Sleep -Seconds 1
    }

    # 2. tessdata_fast models: English + Arabic (Apache-2.0)
    $models = @(
        @{ name = "eng.traineddata"; url = "https://github.com/tesseract-ocr/tessdata_fast/raw/main/eng.traineddata" },
        @{ name = "ara.traineddata"; url = "https://github.com/tesseract-ocr/tessdata_fast/raw/main/ara.traineddata" }
    )
    foreach ($m in $models) {
        $dest = Join-Path $tessdataDir $m.name
        Write-Host "Downloading $($m.name)..."
        Invoke-WebRequest -Uri $m.url -OutFile $dest -UseBasicParsing
    }

    # 3. Verify staged Tesseract runs standalone WITHOUT host PATH
    $stagedExe = Join-Path $ocrDir "tesseract.exe"
    $origPath = $env:PATH
    $env:PATH = "C:\Windows\System32;C:\Windows"
    try {
        Write-Host "=== Verifying staged Tesseract standalone ==="
        $ver = & $stagedExe --version 2>&1
        if ($LASTEXITCODE -ne 0) { throw "Staged tesseract --version failed: $ver" }
        Write-Host ($ver | Select-Object -First 3 | Out-String)

        $langs = & $stagedExe --tessdata-dir $tessdataDir --list-langs 2>&1
        if ($LASTEXITCODE -ne 0) { throw "Staged tesseract --list-langs failed: $langs" }
        Write-Host ($langs | Out-String)
    } finally {
        $env:PATH = $origPath
    }

    # 4. PDFium Windows x64 (bblanchon/pdfium-binaries chromium/8230, MIT/BSD)
    $pdfiumUrl = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8230/pdfium-win-x64.tgz"
    $pdfiumTgz = Join-Path $tmpRoot "pdfium-win-x64.tgz"
    $pdfiumExtract = Join-Path $tmpRoot "pdfium-extracted"
    New-Item -ItemType Directory -Force -Path $pdfiumExtract | Out-Null

    Write-Host "Downloading PDFium chromium/8230..."
    Invoke-WebRequest -Uri $pdfiumUrl -OutFile $pdfiumTgz -UseBasicParsing

    Write-Host "Extracting pdfium.dll and LICENSE..."
    & tar.exe -xzf $pdfiumTgz -C $pdfiumExtract
    if ($LASTEXITCODE -ne 0) { throw "tar failed extracting pdfium-win-x64.tgz" }

    Copy-Item -Path (Join-Path $pdfiumExtract "bin\pdfium.dll") -Destination $pdfiumDir -Force
    if (Test-Path (Join-Path $pdfiumExtract "LICENSE")) {
        Copy-Item -Path (Join-Path $pdfiumExtract "LICENSE") -Destination $pdfiumDir -Force
    }

    # 5. Report exact sizes
    $ocrBytes = (Get-ChildItem -Path $ocrDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
    $tessBytes = (Get-ChildItem -Path $tessdataDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
    $pdfiumBytes = (Get-ChildItem -Path $pdfiumDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
    Write-Host "=== STAGING SUMMARY ==="
    Write-Output ("resources/ocr total     : {0:N0} bytes ({1:N2} MB)" -f $ocrBytes, ($ocrBytes / 1MB))
    Write-Output ("  including tessdata    : {0:N0} bytes ({1:N2} MB)" -f $tessBytes, ($tessBytes / 1MB))
    Write-Output ("resources/pdfium total  : {0:N0} bytes ({1:N2} MB)" -f $pdfiumBytes, ($pdfiumBytes / 1MB))
    Write-Output ("Combined local assets   : {0:N0} bytes ({1:N2} MB)" -f ($ocrBytes + $pdfiumBytes), (($ocrBytes + $pdfiumBytes) / 1MB))
    Get-ChildItem -Path $ocrDir -File | Select-Object Name, Length | Format-Table -AutoSize
    Get-ChildItem -Path $tessdataDir -File | Select-Object Name, Length | Format-Table -AutoSize
    Get-ChildItem -Path $pdfiumDir -File | Select-Object Name, Length | Format-Table -AutoSize
} finally {
    if (Test-Path $tmpRoot) {
        Remove-Item -Path $tmpRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
