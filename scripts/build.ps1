$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$env:CARGO_TARGET_DIR=Join-Path $root 'target'
$env:CARGO_BUILD_JOBS='3'
$env:CARGO_INCREMENTAL='0'
$env:CARGO_PROFILE_DEV_DEBUG='0'
$env:PROOFLET_MODELS=Join-Path $root 'models'
$env:ORT_DYLIB_PATH=Join-Path $root 'runtime\onnxruntime.dll'
if(!(Test-Path -LiteralPath $env:ORT_DYLIB_PATH)){throw 'Missing official ONNX Runtime 1.22.0 DLL in runtime directory'}
cargo build --manifest-path (Join-Path $root 'app\Cargo.toml') --locked -j 3
if($LASTEXITCODE -ne 0){throw 'Build failed'}
Start-Process -FilePath (Join-Path $env:CARGO_TARGET_DIR 'debug\prooflet.exe') -WorkingDirectory $root
