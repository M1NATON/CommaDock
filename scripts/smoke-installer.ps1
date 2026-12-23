[CmdletBinding()]
param([Parameter(Mandatory)][string]$InstallerPath)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$installer = (Resolve-Path -LiteralPath $InstallerPath).Path
$expected = (Get-Content -LiteralPath "$installer.sha256" -Raw).Trim().Split(' ')[0]
if ($expected -notmatch '^[a-fA-F0-9]{64}$' -or (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -ne $expected) {
    throw 'Installer digest mismatch'
}
$appId = '{2027EF54-1A18-4AB6-9789-7F5CA21D3486}_is1'
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
$machineKey = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $machineKey)) { throw 'Existing installation: smoke test refused' }
if (Get-Process -Name CommaDock,prooflet -ErrorAction SilentlyContinue) { throw 'Exit CommaDock before the smoke test' }
$testRoot = Join-Path $root ('dist/smoke-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $testRoot | Out-Null
$installDir = Join-Path $testRoot 'installed'
$installLog = Join-Path $testRoot 'install.log'
$uninstallLog = Join-Path $testRoot 'uninstall.log'
$stdout = Join-Path $testRoot 'self-test.out'
$stderr = Join-Path $testRoot 'self-test.err'
$priorTemp = $env:TEMP; $priorTmp = $env:TMP
$env:TEMP = $testRoot; $env:TMP = $testRoot
try {
    $cmd = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/LANG=english',"/DIR=`"$installDir`"", "/LOG=`"$installLog`"")
    $pr = Start-Process -FilePath $installer -ArgumentList $cmd -WindowStyle Hidden -PassThru -Wait
    if ($pr.ExitCode -ne 0) { throw "Setup exit $($pr.ExitCode)" }
    if (!(Test-Path -LiteralPath $key)) { throw 'Missing uninstall registration' }
    $entry = Get-ItemProperty -LiteralPath $key
    if ($entry.DisplayName -notmatch '^CommaDock(?:\s|$)' -or $entry.InstallLocation.TrimEnd('\') -ne $installDir) { throw 'Install registration mismatch' }
    $lines = Get-Content -LiteralPath (Join-Path $installDir 'SHA256SUMS.txt')
    foreach ($line in $lines) {
        if ($line -notmatch '^([a-f0-9]{64})  (.+)$') { throw 'Invalid payload digest manifest' }
        $digest = $Matches[1]; $relative = $Matches[2]
        if ([IO.Path]::IsPathRooted($relative) -or ($relative -split '[\\/]') -contains '..') { throw 'Invalid relative path' }
        $f = Join-Path $installDir $relative
        if (!(Test-Path -LiteralPath $f -PathType Leaf) -or (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash -ne $digest) { throw "Installed file differs: $relative" }
    }
    Write-Output "Installed files verified: $($lines.Count)"
    # The installed executable must load its own adjacent runtime and models.
    $priorModels = $env:PROOFLET_MODELS
    $priorOrt = $env:ORT_DYLIB_PATH
    $priorConfig = $env:COMMADOCK_CONFIG_DIR
    Remove-Item Env:PROOFLET_MODELS, Env:ORT_DYLIB_PATH, Env:COMMADOCK_CONFIG_DIR -ErrorAction SilentlyContinue
    try {
        $test = Start-Process -FilePath (Join-Path $installDir 'CommaDock.exe') -ArgumentList '--self-test' -WorkingDirectory $testRoot -WindowStyle Hidden -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru -Wait
        if ($test.ExitCode -ne 0) { Get-Content $stderr; throw "Self-test exit $($test.ExitCode)" }
        Get-Content -LiteralPath $stdout
        if ((Get-Content -LiteralPath $stdout | Measure-Object -Line).Lines -lt 6) { throw 'Missing expected model self-test evidence' }
    } finally { $env:PROOFLET_MODELS = $priorModels; $env:ORT_DYLIB_PATH = $priorOrt; $env:COMMADOCK_CONFIG_DIR = $priorConfig }
} finally {
    $uninstaller = Join-Path $installDir 'unins000.exe'
    if ((Test-Path -LiteralPath $uninstaller -PathType Leaf) -and (Test-Path -LiteralPath $key)) {
        $entry = Get-ItemProperty -LiteralPath $key
        if ($entry.InstallLocation.TrimEnd('\') -eq $installDir) {
            $un = Start-Process -FilePath $uninstaller -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/LOG=`"$uninstallLog`"") -WindowStyle Hidden -PassThru -Wait
            if ($un.ExitCode -ne 0) { throw "Uninstall exit $($un.ExitCode)" }
        } else { throw 'Uninstall refused: registration does not match smoke test path' }
    }
    $env:TEMP = $priorTemp; $env:TMP = $priorTmp
}
for ($i=0; $i -lt 10 -and (Test-Path -LiteralPath $installDir); $i++) { Start-Sleep -Milliseconds 250 }
if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $installDir)) { throw 'Uninstall left the registration or installed directory' }
Write-Output 'Installation, model self-test, and uninstall passed.'
Write-Output "Logs: $testRoot"
