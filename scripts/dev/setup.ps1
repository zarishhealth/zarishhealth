#Requires -Version 5.1
# Report local development prerequisites; only install src-ui packages after explicit opt-in.
$ErrorActionPreference = 'Stop'

$installUi = $false
foreach ($argument in $args) {
    switch ($argument.ToLowerInvariant()) {
        '-installui' { $installUi = $true; continue }
        '--install-ui' { $installUi = $true; continue }
        '-help' { Write-Output 'Usage: setup.ps1 [-InstallUi] [-Help]'; Write-Output 'Default is report-only. -InstallUi asks before npm ci --prefix src-ui.'; exit 0 }
        '--help' { Write-Output 'Usage: setup.ps1 [-InstallUi] [-Help]'; Write-Output 'Default is report-only. -InstallUi asks before npm ci --prefix src-ui.'; exit 0 }
        '-h' { Write-Output 'Usage: setup.ps1 [-InstallUi] [-Help]'; Write-Output 'Default is report-only. -InstallUi asks before npm ci --prefix src-ui.'; exit 0 }
        default {
            [Console]::Error.WriteLine("Unknown option: $argument")
            [Console]::Error.WriteLine('Usage: setup.ps1 [-InstallUi] [-Help]')
            exit 2
        }
    }
}

$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$status = 0
Write-Output 'Zarish Health development preflight (report-only by default)'
Write-Output "Repository: $repoRoot"
Write-Output ''

$nodeCommand = Get-Command -Name 'node' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $nodeCommand) {
    [Console]::Error.WriteLine('ERROR: Node.js is missing (node was not found on PATH). Install it from https://nodejs.org/en/download/.')
    $status = 1
} else {
    $nodeOutput = & $nodeCommand.Source --version 2>&1
    $nodeExitCode = $LASTEXITCODE
    $nodeText = ($nodeOutput | Out-String).Trim()
    Write-Output "Node.js: $nodeText"
    $nodeMatch = [regex]::Match($nodeText, 'v?(?<Major>\d+)\.(?<Minor>\d+)\.(?<Patch>\d+)')
    if ($nodeExitCode -ne 0 -or -not $nodeMatch.Success) {
        [Console]::Error.WriteLine('ERROR: Could not read or parse the Node.js version.')
        $status = 1
    } else {
        $nodeMajor = [int]$nodeMatch.Groups['Major'].Value
        $nodeMinor = [int]$nodeMatch.Groups['Minor'].Value
        $nodeSupported = (($nodeMajor -eq 20 -and $nodeMinor -ge 19) -or ($nodeMajor -eq 22 -and $nodeMinor -ge 12) -or ($nodeMajor -gt 22))
        if ($nodeSupported) {
            Write-Output 'Node.js version requirement: satisfied (20.19+, 22.12+, or a later major).'
        } else {
            [Console]::Error.WriteLine("ERROR: Node.js $nodeText is below the supported floor; use 20.19+ or 22.12+ (later majors qualify).")
            $status = 1
        }
    }
}

$npmCommand = Get-Command -Name 'npm' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $npmCommand) {
    [Console]::Error.WriteLine('ERROR: npm was not found on PATH; install the Node.js distribution that includes npm.')
    $status = 1
} else {
    Write-Output 'npm: available (version command is not run in report-only mode).'
}

$rustcCommand = Get-Command -Name 'rustc' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $rustcCommand) {
    [Console]::Error.WriteLine('ERROR: rustc was not found on PATH. Install Rust using https://www.rust-lang.org/tools/install/.')
    $status = 1
} else {
    $rustOutput = & $rustcCommand.Source --version 2>&1
    $rustExitCode = $LASTEXITCODE
    $rustText = ($rustOutput | Out-String).Trim()
    Write-Output "Rust compiler: $rustText"
    $rustMatch = [regex]::Match($rustText, 'rustc\s+(?<Major>\d+)\.(?<Minor>\d+)\.(?<Patch>\d+)')
    if ($rustExitCode -ne 0 -or -not $rustMatch.Success) {
        [Console]::Error.WriteLine('ERROR: Could not read or parse the rustc version.')
        $status = 1
    } else {
        $rustMajor = [int]$rustMatch.Groups['Major'].Value
        $rustMinor = [int]$rustMatch.Groups['Minor'].Value
        if ($rustMajor -gt 1 -or ($rustMajor -eq 1 -and $rustMinor -ge 78)) {
            Write-Output 'Rust minimum version: satisfied (1.78, as declared by src-tauri/Cargo.toml).'
        } else {
            [Console]::Error.WriteLine("ERROR: Rust $rustText is below the declared minimum 1.78.")
            $status = 1
        }
    }
}

$cargoCommand = Get-Command -Name 'cargo' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $cargoCommand) {
    [Console]::Error.WriteLine('ERROR: cargo was not found on PATH. Install Rust using https://www.rust-lang.org/tools/install/.')
    $status = 1
} else {
    $cargoOutput = & $cargoCommand.Source --version 2>&1
    $cargoExitCode = $LASTEXITCODE
    $cargoText = ($cargoOutput | Out-String).Trim()
    Write-Output "Cargo: $cargoText"
    $cargoMatch = [regex]::Match($cargoText, 'cargo\s+(?<Major>\d+)\.(?<Minor>\d+)\.(?<Patch>\d+)')
    if ($cargoExitCode -ne 0 -or -not $cargoMatch.Success) {
        [Console]::Error.WriteLine('ERROR: Could not read or parse the cargo version.')
        $status = 1
    } else {
        $cargoMajor = [int]$cargoMatch.Groups['Major'].Value
        $cargoMinor = [int]$cargoMatch.Groups['Minor'].Value
        if ($cargoMajor -gt 1 -or ($cargoMajor -eq 1 -and $cargoMinor -ge 78)) {
            Write-Output 'Cargo minimum version: satisfied.'
        } else {
            [Console]::Error.WriteLine("ERROR: Cargo $cargoText is below the declared Rust toolchain minimum 1.78.")
            $status = 1
        }
    }
}

$uiManifest = Join-Path $repoRoot 'src-ui\package.json'
$uiLockfile = Join-Path $repoRoot 'src-ui\package-lock.json'
if (Test-Path -LiteralPath $uiManifest -PathType Leaf) {
    Write-Output 'Tauri-facing frontend manifest: found (src-ui/package.json).'
} else {
    [Console]::Error.WriteLine('ERROR: src-ui/package.json is missing; the expected UI project was not found.')
    $status = 1
}
if (Test-Path -LiteralPath $uiLockfile -PathType Leaf) {
    Write-Output 'Locked UI dependency manifest: found (src-ui/package-lock.json).'
} else {
    [Console]::Error.WriteLine('ERROR: src-ui/package-lock.json is missing; a locked UI install is unavailable.')
    $status = 1
}

Write-Output ''
Write-Output 'Native desktop prerequisites are not checked or installed by this script. Review the official Tauri v2 guide: https://v2.tauri.app/start/prerequisites/'
Write-Output 'This script does not install OS packages, request administrator access, start the app, or access a database.'
if ($status -ne 0) {
    [Console]::Error.WriteLine('Preflight found prerequisite issues; no package installation was run.')
    exit 1
}
Write-Output ''
Write-Output 'Preflight result: required toolchains and the locked src-ui project are present.'

if (-not $installUi) {
    Write-Output 'No packages were installed. To opt in, rerun with -InstallUi.'
    exit 0
}

[Console]::Write("`nThis will run: npm ci --prefix src-ui`n")
[Console]::Write('npm ci can replace src-ui/node_modules, download dependencies, and run package lifecycle scripts. Continue? [y/N] ')
$answer = [Console]::ReadLine()
if ($null -eq $answer -or $answer -notmatch '^(y|yes)$') {
    Write-Output 'Cancelled; no UI packages were installed.'
    exit 0
}

$installStatus = 1
Push-Location -LiteralPath $repoRoot
try {
    Write-Output 'Installing the locked src-ui dependencies only...'
    & $npmCommand.Source ci --prefix src-ui
    $installStatus = $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine("ERROR: Could not start npm ci --prefix src-ui: $_")
    $installStatus = 1
} finally {
    Pop-Location
}
if ($installStatus -eq 0) {
    Write-Output 'UI dependency installation completed.'
} else {
    [Console]::Error.WriteLine("ERROR: npm ci --prefix src-ui failed with status $installStatus.")
}
exit $installStatus
