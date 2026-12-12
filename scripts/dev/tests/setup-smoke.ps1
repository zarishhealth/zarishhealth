# Process-level smoke tests for scripts/dev/setup.ps1. Intended for Windows PowerShell 5.1 and PowerShell 7.
$ErrorActionPreference = 'Stop'
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = [IO.Path]::GetFullPath((Join-Path $scriptDir '..\..\..'))
$setup = Join-Path $repoRoot 'scripts\dev\setup.ps1'
if (-not (Test-Path -LiteralPath $setup -PathType Leaf)) {
    [Console]::Error.WriteLine("FAIL: setup entrypoint is missing: $setup")
    [Console]::Error.WriteLine('These smoke tests are written first; implement the entrypoint before rerunning.')
    exit 1
}
if (-not $IsWindows -and $PSVersionTable.PSVersion.Major -ge 6) {
    # The harness uses Windows .cmd shims to isolate native command execution.
    [Console]::Error.WriteLine('FAIL: this harness requires Windows for .cmd fake-command isolation.')
    exit 1
}

$temp = Join-Path ([IO.Path]::GetTempPath()) ('setup-smoke-' + [Guid]::NewGuid().ToString('N'))
$fake = Join-Path $temp 'bin'
$npmLog = Join-Path $temp 'npm.log'
New-Item -ItemType Directory -Path $fake -Force | Out-Null
$failures = 0
$invocations = 0

function Write-CmdShim([string]$name, [string]$body) {
    $path = Join-Path $fake ($name + '.cmd')
    [IO.File]::WriteAllText($path, "@echo off`r`n$body`r`n", [Text.Encoding]::ASCII)
}
function Assert-Pass([string]$message) { Write-Host "PASS: $message" }
function Assert-Fail([string]$message) { [Console]::Error.WriteLine("FAIL: $message"); $script:failures++ }
function Invoke-Setup([string[]]$arguments, [string]$version, [string]$inputText, [string[]]$hidden = @()) {
    $script:invocations++
    $outFile = Join-Path $temp ("out.$script:invocations.txt")
    $errorFile = Join-Path $temp ("err.$script:invocations.txt")
    Remove-Item -LiteralPath $npmLog -Force -ErrorAction SilentlyContinue
    $callBin = Join-Path $temp ("path.$script:invocations")
    New-Item -ItemType Directory -Path $callBin -Force | Out-Null
    foreach ($shim in Get-ChildItem -LiteralPath $fake -Filter '*.cmd') {
        if ($hidden -contains $shim.BaseName) { continue }
        Copy-Item -LiteralPath $shim.FullName -Destination $callBin
    }
    # The child PATH contains only fake shims; ComSpec and SystemRoot remain inherited
    # so Windows PowerShell can launch .cmd shims without exposing real host tools.
    $psi = New-Object Diagnostics.ProcessStartInfo
    $powerShellPath = (Get-Process -Id $PID).Path
    if ([string]::IsNullOrWhiteSpace($powerShellPath)) {
        $executableName = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh.exe' } else { 'powershell.exe' }
        $powerShellPath = Join-Path $PSHOME $executableName
    }
    if (-not (Test-Path -LiteralPath $powerShellPath -PathType Leaf)) {
        throw 'Could not locate the current PowerShell executable to run isolated setup tests.'
    }
    $psi.FileName = $powerShellPath
    $psi.Arguments = '-NoProfile -ExecutionPolicy Bypass -File "' + $setup + '" ' + (($arguments | ForEach-Object { '"' + ($_ -replace '"','\"') + '"' }) -join ' ')
    $psi.WorkingDirectory = $repoRoot
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardInput = $true
    $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['PATH'] = $callBin
    $psi.EnvironmentVariables['NODE_VERSION'] = $version
    $psi.EnvironmentVariables['NPM_LOG'] = $npmLog
    $psi.EnvironmentVariables['RUSTC_VERSION'] = 'rustc 1.78.0'
    $psi.EnvironmentVariables['CARGO_VERSION'] = 'cargo 1.78.0'
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $psi
    [void]$process.Start()
    $process.StandardInput.Write($inputText)
    $process.StandardInput.Close()
    $stdout = $process.StandardOutput.ReadToEnd()
    $stderr = $process.StandardError.ReadToEnd()
    $process.WaitForExit()
    [IO.File]::WriteAllText($outFile, $stdout + "`n" + $stderr)
    return [pscustomobject]@{ ExitCode = $process.ExitCode; Output = $stdout + "`n" + $stderr }
}
function Has-Text($result, [string]$pattern) { return [regex]::IsMatch($result.Output, $pattern, [Text.RegularExpressions.RegexOptions]::IgnoreCase) }
function Has-NoNpm { return (-not (Test-Path -LiteralPath $npmLog)) -or ((Get-Content -LiteralPath $npmLog -Raw).Length -eq 0) }

try {
    # Fake tools print deterministic versions; npm only records argv and never executes a package manager.
    Write-CmdShim 'node' 'echo %NODE_VERSION%'
    Write-CmdShim 'npm' '>>"%NPM_LOG%" echo %*'
    Write-CmdShim 'rustc' 'echo %RUSTC_VERSION%'
    Write-CmdShim 'cargo' 'echo %CARGO_VERSION%'
    foreach ($tool in @('sudo','apt','apt-get','dnf','yum','pacman','brew','choco','winget')) {
        Write-CmdShim $tool (('>>"%NPM_LOG%" echo UNSAFE-COMMAND ' + $tool + ' %*') + "`r`nexit /b 97")
    }

    $r = Invoke-Setup @() 'v22.12.0' '' @('node')
    if ($r.ExitCode -ne 0 -and (Has-Text $r 'node|missing|not found|install')) { Assert-Pass 'missing Node is clearly reported with nonzero status' } else { Assert-Fail 'missing Node must be reported clearly and return nonzero' }
    if (Has-NoNpm) { Assert-Pass 'missing-Node preflight never invokes npm' } else { Assert-Fail 'npm was invoked during missing-Node preflight' }

    $r = Invoke-Setup @() 'v22.12.0' ''
    if ($r.ExitCode -eq 0 -and (Has-Text $r 'v22\.12\.0') -and (Has-Text $r 'rustc 1\.78\.0') -and (Has-Text $r 'cargo 1\.78\.0')) { Assert-Pass 'default mode reports exact Node and Rust tool versions' } else { Assert-Fail 'default mode should succeed and report exact Node, rustc, and cargo versions' }
    if (Has-NoNpm) { Assert-Pass 'default report-only mode does not call npm' } else { Assert-Fail 'default mode called npm' }

    foreach ($version in @('v20.19.0','v22.12.0','v24.0.0')) {
        $r = Invoke-Setup @() $version ''
        if ($r.ExitCode -eq 0 -and (Has-Text $r ([regex]::Escape($version)))) { Assert-Pass "supported Node $version accepted" } else { Assert-Fail "supported Node $version must be accepted" }
        if (Has-NoNpm) { Assert-Pass "Node $version report-only check does not install" } else { Assert-Fail "Node $version check called npm" }
    }
    foreach ($version in @('v20.18.1','v22.11.9')) {
        $r = Invoke-Setup @() $version ''
        $minimum = if ($version -eq 'v20.18.1') { '20\.19' } else { '22\.12' }
        if ($r.ExitCode -ne 0 -and (Has-Text $r $minimum)) { Assert-Pass "too-old Node $version rejected with its exact minimum" } else { Assert-Fail "too-old Node $version must return nonzero and report minimum $minimum" }
        if (Has-NoNpm) { Assert-Pass "unsupported Node $version never installs" } else { Assert-Fail "unsupported Node $version called npm" }
    }

    $r = Invoke-Setup @() 'v22.12.0' '' @('rustc','cargo')
    if ($r.ExitCode -ne 0 -and (Has-Text $r 'rustc|cargo')) { Assert-Pass 'missing Rust compiler/cargo is reported with nonzero status' } else { Assert-Fail 'missing Rust compiler/cargo must be reported with nonzero status' }
    if (Has-NoNpm) { Assert-Pass 'missing-Rust report-only check does not install' } else { Assert-Fail 'missing-Rust check called npm' }

    $r = Invoke-Setup @('--smoke-invalid-option') 'v22.12.0' ''
    if ($r.ExitCode -ne 0 -and (Has-Text $r 'unknown|invalid|option|usage')) { Assert-Pass 'unknown option fails clearly' } else { Assert-Fail 'unknown option must fail clearly' }
    if (Has-NoNpm) { Assert-Pass 'unknown option never installs' } else { Assert-Fail 'unknown option called npm' }

    $r = Invoke-Setup @('-InstallUi') 'v22.12.0' "n`r`n"
    if ($r.ExitCode -eq 0 -and (Has-Text $r 'cancel|declin|no|confirm|install')) { Assert-Pass '-InstallUi refusal/cancel path completes with clear prompt' } else { Assert-Fail '-InstallUi refusal should be a clear, non-error cancellation' }
    if (Has-NoNpm) { Assert-Pass 'declining -InstallUi does not call npm' } else { Assert-Fail 'declining -InstallUi called npm' }

    $r = Invoke-Setup @('-InstallUi') 'v22.12.0' "y`r`n"
    $npmCalls = if (Test-Path -LiteralPath $npmLog) { @(Get-Content -LiteralPath $npmLog) } else { @() }
    if ($r.ExitCode -eq 0 -and $npmCalls.Count -eq 1 -and $npmCalls[0].Trim() -eq 'ci --prefix src-ui') { Assert-Pass 'accepted -InstallUi calls only npm ci --prefix src-ui exactly once' } else { Assert-Fail 'acceptance must call only npm ci --prefix src-ui exactly once' }
    if ($npmCalls -notmatch 'UNSAFE-COMMAND') { Assert-Pass 'no installer/admin command was invoked' } else { Assert-Fail 'installer/admin command was invoked' }

    if ($failures -eq 0) { Write-Host "`nAll setup smoke checks passed ($invocations process invocations)."; exit 0 }
    [Console]::Error.WriteLine("`n$failures setup smoke check(s) failed ($invocations process invocations).")
    exit 1
}
finally {
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
