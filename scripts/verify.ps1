[CmdletBinding()]
param([switch]$Offline, [switch]$Integration)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $root 'target'
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:PROOFLET_MODELS = Join-Path $root 'models'
$env:ORT_DYLIB_PATH = Join-Path $root 'runtime\onnxruntime.dll'
$offlineArgs = if ($Offline) { @('--offline') } else { @() }
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with code $LASTEXITCODE" }
}
# Run model tests only when explicitly requested; unit tests do not need downloads.
Remove-Item Env:PROOFLET_PUNCT_MODEL -ErrorAction SilentlyContinue
if ($Integration) {
    Invoke-Checked 'python' @((Join-Path $PSScriptRoot 'setup_assets.py'), '--check')
    $env:PROOFLET_PUNCT_MODEL = Join-Path $env:PROOFLET_MODELS 'rupunct'
}
foreach ($crate in @('core', 'app')) {
    $manifest = Join-Path $root "$crate\Cargo.toml"
    Invoke-Checked 'cargo' @('fmt', '--manifest-path', $manifest, '--check')
    Invoke-Checked 'cargo' (@('test', '--manifest-path', $manifest, '--locked', '-j', '3') + $offlineArgs)
}
if ($Integration) {
    Invoke-Checked 'cargo' (@('build', '--manifest-path', (Join-Path $root 'app\Cargo.toml'), '--locked', '-j', '3') + $offlineArgs)
    Invoke-Checked (Join-Path $env:CARGO_TARGET_DIR 'debug\prooflet.exe') @('--self-test')
}
