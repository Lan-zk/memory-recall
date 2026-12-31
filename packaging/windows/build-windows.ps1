#Requires -Version 5.1
<#
.SYNOPSIS
    Build and package Memory Recall for Windows (portable zip + NSIS setup installer).

.DESCRIPTION
    Must run on Windows with MSVC build tools and Windows SDK `fxc.exe` available,
    because `gpui_renderer_d3d11-0.3.0` compiles 16 HLSL shaders during release builds.
#>

[CmdletBinding()]
param(
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = (Resolve-Path (Join-Path $ScriptDir "..\..")).Path
$DistDir = Join-Path $RepoRoot "dist"
$StageRoot = Join-Path $DistDir "windows"
$StageAppDir = Join-Path $StageRoot "Memory Recall"
$IconPath = Join-Path $RepoRoot "packaging\assets\AppIcon.ico"
$SkillSrc = Join-Path $RepoRoot "skills\memory-recall\SKILL.md"
$ReadmeSrc = Join-Path $RepoRoot "README.md"
$NsiScript = Join-Path $ScriptDir "installer.nsi"
$CargoToml = Join-Path $RepoRoot "Cargo.toml"

function Get-WorkspaceVersion {
    param([string]$Path)
    $content = Get-Content -LiteralPath $Path -Raw -Encoding UTF8
    $sectionMatch = [regex]::Match($content, '(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)')
    if (-not $sectionMatch.Success) {
        throw "Could not find [workspace.package] in $Path"
    }
    $verMatch = [regex]::Match($sectionMatch.Groups[1].Value, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $verMatch.Success) {
        throw "Could not find version in [workspace.package] of $Path"
    }
    return $verMatch.Groups[1].Value
}

function ConvertTo-ViProductVersion {
    param([string]$SemVer)
    $core = ($SemVer -split '[-+]')[0]
    $parts = @($core -split '\.')
    while ($parts.Count -lt 4) { $parts += "0" }
    return ($parts[0..3] -join '.')
}

function Find-Makensis {
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($null -ne $cmd) {
        return $cmd.Source
    }
    $candidates = @(
        "C:\Program Files (x86)\NSIS\makensis.exe",
        "C:\Program Files\NSIS\makensis.exe"
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    throw "makensis.exe not found. Install NSIS via 'winget install NSIS.NSIS' or 'choco install nsis -y'."
}

$WorkspaceVersion = Get-WorkspaceVersion -Path $CargoToml
if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = $WorkspaceVersion
}
$Version = $Version.TrimStart('v')
if ($Version -ne $WorkspaceVersion) {
    throw "Version '$Version' does not match Cargo.toml [workspace.package].version '$WorkspaceVersion'. Compiled binaries embed the Cargo.toml version, so packaging a different version makes the in-app updater loop. Bump Cargo.toml first."
}
$ViProductVersion = ConvertTo-ViProductVersion -SemVer $Version

foreach ($required in @($IconPath, $SkillSrc, $NsiScript)) {
    if (-not (Test-Path -LiteralPath $required)) {
        throw "Missing required packaging input: $required"
    }
}

Write-Host "==> Packaging Memory Recall v$Version for Windows (x86_64)"

Push-Location $RepoRoot
try {
    if (-not $SkipBuild) {
        Write-Host "==> Building release binaries (memory-recall-app, mrecall)"
        & cargo build --release --bin memory-recall-app --bin mrecall
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    }

    $ReleaseDir = Join-Path $RepoRoot "target\release"
    $AppExe = Join-Path $ReleaseDir "memory-recall-app.exe"
    $CliExe = Join-Path $ReleaseDir "mrecall.exe"
    foreach ($bin in @($AppExe, $CliExe)) {
        if (-not (Test-Path -LiteralPath $bin)) {
            throw "Expected release binary not found: $bin"
        }
    }

    Write-Host "==> Staging $StageAppDir"
    if (Test-Path -LiteralPath $StageAppDir) {
        Remove-Item -LiteralPath $StageAppDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path (Join-Path $StageAppDir "skills\memory-recall") -Force | Out-Null

    Copy-Item -LiteralPath $AppExe -Destination (Join-Path $StageAppDir "memory-recall-app.exe") -Force
    Copy-Item -LiteralPath $CliExe -Destination (Join-Path $StageAppDir "mrecall.exe") -Force
    Copy-Item -LiteralPath $IconPath -Destination (Join-Path $StageAppDir "AppIcon.ico") -Force
    Copy-Item -LiteralPath $SkillSrc -Destination (Join-Path $StageAppDir "skills\memory-recall\SKILL.md") -Force
    if (Test-Path -LiteralPath $ReadmeSrc) {
        Copy-Item -LiteralPath $ReadmeSrc -Destination (Join-Path $StageAppDir "README.md") -Force
    }

    New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

    $ZipName = "Memory-Recall-$Version-windows-x86_64-portable.zip"
    $ZipPath = Join-Path $DistDir $ZipName
    if (Test-Path -LiteralPath $ZipPath) {
        Remove-Item -LiteralPath $ZipPath -Force
    }
    Write-Host "==> Creating portable archive: $ZipPath"
    Compress-Archive -Path $StageAppDir -DestinationPath $ZipPath -CompressionLevel Optimal -Force

    $SetupName = "Memory-Recall-$Version-windows-x86_64-setup.exe"
    $SetupPath = Join-Path $DistDir $SetupName
    if (Test-Path -LiteralPath $SetupPath) {
        Remove-Item -LiteralPath $SetupPath -Force
    }

    $Makensis = Find-Makensis
    Write-Host "==> Building NSIS installer with $Makensis"
    & $Makensis `
        /V2 `
        /INPUTCHARSET UTF8 `
        "/DVERSION=$Version" `
        "/DVIPRODUCTVERSION=$ViProductVersion" `
        "/DSOURCE_DIR=$StageAppDir" `
        "/DOUTFILE=$SetupPath" `
        "/DICON_PATH=$IconPath" `
        $NsiScript
    if ($LASTEXITCODE -ne 0) {
        throw "makensis failed with exit code $LASTEXITCODE"
    }

    $SumsName = "SHA256SUMS-windows-x86_64.txt"
    $SumsPath = Join-Path $DistDir $SumsName
    $lines = @(
        "$((Get-FileHash -Algorithm SHA256 -LiteralPath $ZipPath).Hash.ToLowerInvariant())  $ZipName",
        "$((Get-FileHash -Algorithm SHA256 -LiteralPath $SetupPath).Hash.ToLowerInvariant())  $SetupName"
    )
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($SumsPath, (($lines -join "`n") + "`n"), $utf8NoBom)

    Write-Host "==> Done:"
    Write-Host "    Portable: $ZipPath"
    Write-Host "    Setup:    $SetupPath"
    Write-Host "    Checksum: $SumsPath"
    $lines | ForEach-Object { Write-Host "    $_" }
}
finally {
    Pop-Location
}
