# Dual-track local dev/test helper for Memory Recall on Windows.
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.
#
# Examples:
#   .\scripts\dev-win.ps1 setup-path
#   .\scripts\dev-win.ps1 sandbox -CloneProd
#   .\scripts\dev-win.ps1 route -CloneProd -SyncSkills
#   .\scripts\dev-win.ps1 status
#   .\scripts\dev-win.ps1 restore

param(
    [Parameter(Position = 0)]
    [ValidateSet('sandbox', 'route', 'setup-path', 'status', 'restore')]
    [string]$Mode = 'sandbox',

    [switch]$CloneProd,
    [switch]$SyncSkills,
    [switch]$SkipBuild,
    [switch]$DebugBuild,
    [string]$DevHome = ''
)

$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Profile = if ($env:USERPROFILE) { $env:USERPROFILE } else { $HOME }
$ProdHome = Join-Path $Profile '.memory-recall'
$StableBinDir = Join-Path $ProdHome 'bin'
$InstDir = Join-Path $env:LOCALAPPDATA 'Programs\Memory Recall'
$DefaultDevHome = Join-Path $Profile '.memory-recall-dev'
$SkillBackupManifest = Join-Path $ProdHome '.dev-skill-backups.json'
$RepoSkillPath = Join-Path $RepoRoot 'skills\memory-recall\SKILL.md'

$ProfileName = if ($DebugBuild) { 'debug' } else { 'release' }
$TargetDir = Join-Path $RepoRoot ("target\" + $ProfileName)
$AppExe = Join-Path $TargetDir 'memory-recall-app.exe'
$CliExe = Join-Path $TargetDir 'mrecall.exe'

function Broadcast-EnvChange {
    try {
        Add-Type -Namespace MemoryRecallDev -Name NativeMethods -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", SetLastError = true, CharSet = System.Runtime.InteropServices.CharSet.Auto)]
public static extern System.IntPtr SendMessageTimeout(
    System.IntPtr hWnd, uint Msg, System.UIntPtr wParam, string lParam,
    uint fuFlags, uint uTimeout, out System.UIntPtr lpdwResult);
'@ -ErrorAction SilentlyContinue
        $result = [System.UIntPtr]::Zero
        [void][MemoryRecallDev.NativeMethods]::SendMessageTimeout(
            [System.IntPtr]0xffff, 0x001A, [System.UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$result
        )
    } catch {
        # Best-effort broadcast only.
    }
}

function Ensure-UnifiedUserPath {
    $stable = $StableBinDir.Trim().TrimEnd('\')
    $inst = $InstDir.Trim().TrimEnd('\')
    $raw = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($null -eq $raw) { $raw = '' }

    $parts = @()
    foreach ($entry in ($raw -split ';')) {
        $t = $entry.Trim()
        if ($t -ne '' -and -not $t.TrimEnd('\').Equals($stable, [StringComparison]::OrdinalIgnoreCase)) {
            $parts += $t
        }
    }

    $instIdx = -1
    for ($i = 0; $i -lt $parts.Count; $i++) {
        if ($parts[$i].TrimEnd('\').Equals($inst, [StringComparison]::OrdinalIgnoreCase)) {
            $instIdx = $i
            break
        }
    }

    $out = @()
    if ($instIdx -ge 0) {
        for ($i = 0; $i -lt $parts.Count; $i++) {
            if ($i -eq $instIdx) { $out += $stable }
            $out += $parts[$i]
        }
    } else {
        $out = @() + $parts + $stable
    }

    $newRaw = ($out -join ';')
    if ($newRaw -ne $raw) {
        [Environment]::SetEnvironmentVariable('Path', $newRaw, 'User')
        Broadcast-EnvChange
        Write-Host "[OK] Updated User PATH so $stable takes priority over $inst." -ForegroundColor Green
        Write-Host "     Note: Restart already-open Orca/Agent terminals once to pick up the updated PATH." -ForegroundColor Yellow
    } else {
        Write-Host "[OK] User PATH already prioritizes $stable." -ForegroundColor Green
    }

    if (-not (Test-Path -LiteralPath $StableBinDir)) {
        New-Item -ItemType Directory -Force -Path $StableBinDir | Out-Null
    }
    $stableExe = Join-Path $StableBinDir 'mrecall.exe'
    $instExe = Join-Path $InstDir 'mrecall.exe'
    if (-not (Test-Path -LiteralPath $stableExe) -and (Test-Path -LiteralPath $instExe)) {
        Copy-Item -LiteralPath $instExe -Destination $stableExe -Force
        Write-Host "[OK] Seeded $stableExe from installed copy." -ForegroundColor Green
    }
}

function Build-DevBinaries {
    if ($SkipBuild) {
        Write-Host "[SKIP] Skipping cargo build (-SkipBuild)." -ForegroundColor DarkGray
        return
    }
    Push-Location $RepoRoot
    try {
        $buildArgs = @('build', '-p', 'memory-gui', '-p', 'memory-cli')
        if (-not $DebugBuild) { $buildArgs += '--release' }
        Write-Host "[BUILD] cargo $($buildArgs -join ' ')" -ForegroundColor Cyan
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

function Get-AgentSkillTargets {
    $candidates = @(
        (Join-Path $Profile '.claude\skills\memory-recall\SKILL.md'),
        (Join-Path $Profile '.codex\skills\memory-recall\SKILL.md'),
        (Join-Path $Profile '.gemini\skills\memory-recall\SKILL.md'),
        (Join-Path $Profile '.agents\skills\memory-recall\SKILL.md'),
        (Join-Path $Profile '.cursor\skills\memory-recall\SKILL.md'),
        (Join-Path $Profile '.zcode\skills\memory-recall\SKILL.md')
    )
    $existing = @()
    foreach ($p in $candidates) {
        if (Test-Path -LiteralPath $p) { $existing += $p }
    }
    return $existing
}

function Backup-And-SyncSkills {
    if (-not (Test-Path -LiteralPath $RepoSkillPath)) {
        Write-Host "[WARN] Repo SKILL.md not found at $RepoSkillPath" -ForegroundColor Yellow
        return
    }
    $targets = Get-AgentSkillTargets
    if ($targets.Count -eq 0) {
        Write-Host "[INFO] No installed Agent SKILL.md files found to sync." -ForegroundColor DarkGray
        return
    }
    $backupDir = Join-Path $ProdHome 'backups\dev-skill-sync'
    New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
    $records = @()
    if (Test-Path -LiteralPath $SkillBackupManifest) {
        Write-Host "[INFO] Existing skill backup manifest detected; preserving original backups." -ForegroundColor Yellow
        try {
            $records = @(Get-Content -LiteralPath $SkillBackupManifest -Raw | ConvertFrom-Json)
        } catch {
            $records = @()
        }
    } else {
        $idx = 0
        foreach ($t in $targets) {
            $bak = Join-Path $backupDir ("SKILL.$idx.bak.md")
            Copy-Item -LiteralPath $t -Destination $bak -Force
            $records += @{ target = $t; backup = $bak }
            $idx++
        }
        $records | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $SkillBackupManifest -Encoding UTF8
    }

    foreach ($t in $targets) {
        Copy-Item -LiteralPath $RepoSkillPath -Destination $t -Force
        Write-Host "[SKILL] Synced $t" -ForegroundColor Cyan
    }
}

function Restore-Skills {
    if (-not (Test-Path -LiteralPath $SkillBackupManifest)) {
        return
    }
    try {
        $records = @(Get-Content -LiteralPath $SkillBackupManifest -Raw | ConvertFrom-Json)
        foreach ($rec in $records) {
            if ($rec.backup -and (Test-Path -LiteralPath $rec.backup)) {
                $parent = Split-Path -Parent $rec.target
                if (-not (Test-Path -LiteralPath $parent)) {
                    New-Item -ItemType Directory -Force -Path $parent | Out-Null
                }
                Copy-Item -LiteralPath $rec.backup -Destination $rec.target -Force
                Remove-Item -LiteralPath $rec.backup -Force -ErrorAction SilentlyContinue
                Write-Host "[SKILL] Restored $($rec.target)" -ForegroundColor Green
            }
        }
    } finally {
        Remove-Item -LiteralPath $SkillBackupManifest -Force -ErrorAction SilentlyContinue
    }
}

function Resolve-MrecallForOps {
    if (Test-Path -LiteralPath $CliExe) { return $CliExe }
    $stable = Join-Path $StableBinDir 'mrecall.exe'
    if (Test-Path -LiteralPath $stable) { return $stable }
    $cmd = Get-Command mrecall.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Invoke-DevRestore {
    $cli = Resolve-MrecallForOps
    if ($cli) {
        & $cli dev restore
    } else {
        $overridePath = Join-Path $ProdHome '.dev-home-override'
        if (Test-Path -LiteralPath $overridePath) {
            Remove-Item -LiteralPath $overridePath -Force -ErrorAction SilentlyContinue
            Write-Host "[RESTORE] Removed $overridePath" -ForegroundColor Green
        }
        $backupExe = Join-Path $StableBinDir 'mrecall.prod-backup.exe'
        $stableExe = Join-Path $StableBinDir 'mrecall.exe'
        if (Test-Path -LiteralPath $backupExe) {
            Move-Item -LiteralPath $backupExe -Destination $stableExe -Force
            Write-Host "[RESTORE] Restored $stableExe from backup." -ForegroundColor Green
        }
    }
    Restore-Skills
}

function Show-DevStatus {
    $cli = Resolve-MrecallForOps
    if ($cli) {
        & $cli dev status
    } else {
        Write-Host "[WARN] mrecall.exe not found yet; showing raw paths only." -ForegroundColor Yellow
        Write-Host "Prod home: $ProdHome"
        Write-Host "Override:  $(Test-Path -LiteralPath (Join-Path $ProdHome '.dev-home-override'))"
        Write-Host "Backup:    $(Test-Path -LiteralPath (Join-Path $StableBinDir 'mrecall.prod-backup.exe'))"
    }
    Write-Host ""
    Write-Host "where.exe mrecall:" -ForegroundColor Cyan
    & where.exe mrecall 2>$null
    if ($LASTEXITCODE -ne 0) {
        Write-Host "  (not found on current shell PATH)" -ForegroundColor Yellow
    }
    $raw = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($null -eq $raw) { $raw = '' }
    $parts = @($raw -split ';' | ForEach-Object { $_.Trim().TrimEnd('\') } | Where-Object { $_ -ne '' })
    $stableIdx = -1
    $instIdx = -1
    for ($i = 0; $i -lt $parts.Count; $i++) {
        if ($parts[$i].Equals($StableBinDir.TrimEnd('\'), [StringComparison]::OrdinalIgnoreCase)) { $stableIdx = $i }
        if ($parts[$i].Equals($InstDir.TrimEnd('\'), [StringComparison]::OrdinalIgnoreCase)) { $instIdx = $i }
    }
    Write-Host ("User PATH index: stable={0}, installed={1}" -f $stableIdx, $instIdx)
}

switch ($Mode) {
    'setup-path' {
        Ensure-UnifiedUserPath
    }
    'status' {
        Show-DevStatus
    }
    'restore' {
        Invoke-DevRestore
    }
    'sandbox' {
        Build-DevBinaries
        $effectiveDevHome = if ($DevHome -ne '') { $DevHome } else { $DefaultDevHome }
        $appArgs = @('--dev', '--dev-home', $effectiveDevHome)
        if ($CloneProd) { $appArgs += '--clone-prod' }

        Write-Host "[SANDBOX] Launching $AppExe $($appArgs -join ' ')" -ForegroundColor Cyan
        Start-Process -FilePath $AppExe -ArgumentList $appArgs | Out-Null

        Write-Host ""
        Write-Host "Run mrecall against this sandbox in a terminal with:" -ForegroundColor Green
        Write-Host "  `$env:MEMORY_RECALL_HOME = '$effectiveDevHome'"
        Write-Host "  `$env:Path = '$TargetDir;' + `$env:Path"
        Write-Host "  mrecall context"
    }
    'route' {
        Ensure-UnifiedUserPath
        Build-DevBinaries
        $effectiveDevHome = if ($DevHome -ne '') { $DevHome } else { $DefaultDevHome }
        $appArgs = @('--dev', '--dev-home', $effectiveDevHome, '--route-agents')
        if ($CloneProd) { $appArgs += '--clone-prod' }

        if ($SyncSkills) { Backup-And-SyncSkills }

        Write-Host "[ROUTE] External Agent Skill/Hook/MCP traffic will route to: $effectiveDevHome" -ForegroundColor Magenta
        Write-Host "[ROUTE] Production DB ($ProdHome\memory.db) stays untouched." -ForegroundColor Green
        Write-Host "[ROUTE] Close the DEV window (or press Ctrl+C) to automatically restore production." -ForegroundColor Yellow

        try {
            & $AppExe @appArgs
        } finally {
            Write-Host "[ROUTE] Restoring production routing..." -ForegroundColor Cyan
            Invoke-DevRestore
        }
    }
}
