[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InnoCompiler,
    [Parameter(Mandatory)][string]$VCRedistDir,
    [string]$LegalDir,
    [switch]$SkipBuild,
    [switch]$Public
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$compiler = (Resolve-Path -LiteralPath $InnoCompiler).Path
$crt = (Resolve-Path -LiteralPath $VCRedistDir).Path
if (!$LegalDir) { $LegalDir = Join-Path $root 'docs/binary-release' }
$legal = (Resolve-Path -LiteralPath $LegalDir).Path
$version = [regex]::Match([IO.File]::ReadAllText((Join-Path $root 'app/Cargo.toml')), '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
if (!$version) { throw 'Version must be numeric major.minor.patch' }
$sig = Get-AuthenticodeSignature -LiteralPath $compiler
if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'Pyrsys|Jordan Russell') {
    throw 'Use an authentic signed Inno Setup compiler.'
}

$dist = Join-Path $root 'dist'
if ($Public) { $dist = Join-Path $dist 'public' }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$payload = Join-Path $dist ("payload-{0}-{1}" -f $version, [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $payload | Out-Null
$env:CARGO_TARGET_DIR = Join-Path $root 'target'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$tmp = Join-Path $dist 'build-tmp'
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$env:TEMP = $tmp
$env:TMP = $tmp
if (!$SkipBuild) {
    cargo build --manifest-path (Join-Path $root 'app/Cargo.toml') --release --locked -j 3
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
}
function Copy-ExactFile([string]$Source, [string]$RelativeOutput) {
    if ([IO.Path]::IsPathRooted($RelativeOutput) -or ($RelativeOutput -split '[\\/]') -contains '..') { throw 'Invalid payload path' }
    $f = Get-Item -LiteralPath $Source
    if ($f.PSIsContainer -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Not a regular file: $Source" }
    $destination = Join-Path $payload $RelativeOutput
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
    Copy-Item -LiteralPath $f.FullName -Destination $destination
}
function Copy-VerifiedAsset($entry, [string]$relative) {
    $source = Join-Path $root $entry.path
    $info = Get-Item -LiteralPath $source
    if (!$info.FullName.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Asset outside project' }
    if ($info.Length -ne $entry.size -or (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $entry.sha256) { throw "Asset mismatch: $($entry.path)" }
    Copy-ExactFile $source $relative
}
Copy-ExactFile (Join-Path $env:CARGO_TARGET_DIR 'release/prooflet.exe') 'CommaDock.exe'
$lock = Get-Content -LiteralPath (Join-Path $root 'scripts/assets.lock.json') -Raw | ConvertFrom-Json
$downloadedManifest = @()
$issText = [IO.File]::ReadAllText((Join-Path $root 'installer/CommaDock.iss'))
foreach ($entry in $lock.models) {
    if ($Public -and $entry.path.StartsWith('models/rupunct/')) {
        if ($entry.url -notmatch '^https://huggingface\.co/ekhodzitsky/rupunct-small-onnx/resolve/[0-9a-f]{40}/[^/]+$' -or
            $entry.sha256 -notmatch '^[a-f0-9]{64}$' -or
            !$issText.Contains('Source: "' + $entry.url + '"') -or
            !$issText.Contains('Hash: "' + $entry.sha256 + '"') -or
            !$issText.Contains('ExternalSize: ' + $entry.size + ';')) { throw 'Public download specification does not match pinned asset manifest' }
        $downloadedManifest += ("{0}  {1}" -f $entry.sha256, $entry.path)
    } else { Copy-VerifiedAsset $entry $entry.path }
}
foreach ($entry in $lock.runtime.files) {
    $leaf = Split-Path -Leaf $entry.path
    if ($leaf.EndsWith('.dll')) { Copy-VerifiedAsset $entry $leaf }
    else { Copy-VerifiedAsset $entry ('notices/onnxruntime/' + $leaf) }
}
foreach ($name in 'msvcp140.dll','msvcp140_1.dll','vcruntime140.dll','vcruntime140_1.dll') {
    $source = Join-Path $crt $name
    $sig = Get-AuthenticodeSignature -LiteralPath $source
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'Microsoft') { throw "Invalid CRT signature: $name" }
    Copy-ExactFile $source $name
}
Copy-ExactFile (Join-Path $root 'LICENSE') 'LICENSE'
Copy-ExactFile (Join-Path $root 'README.md') 'README.md'
Copy-ExactFile (Join-Path $root 'installer/GETTING_STARTED.txt') 'START_HERE.txt'
if ($Public) { Copy-ExactFile (Join-Path $root 'installer/PUBLIC_INSTALL_NOTE.txt') 'INSTALL_DOWNLOAD_NOTE.txt' }
Copy-ExactFile (Join-Path $root 'scripts/assets.lock.json') 'notices/assets.lock.json'
Copy-ExactFile (Join-Path (Split-Path -Parent $compiler) 'license.txt') 'notices/InnoSetup-LICENSE.txt'
Copy-ExactFile (Join-Path $root 'installer/REDISTRIBUTABLES.md') 'notices/REDISTRIBUTABLES.md'
foreach ($f in Get-ChildItem -LiteralPath $legal -Recurse -File) {
    if (!$f.FullName.StartsWith($legal + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Notice outside designated directory' }
    Copy-ExactFile $f.FullName ('notices/third-party/' + $f.FullName.Substring($legal.Length + 1))
}

# Preserve exact corresponding project sources from the reviewed local commit.
$revision = git -C $root rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'No reviewed source commit' }
git -C $root diff --quiet HEAD -- app core installer scripts
if ($LASTEXITCODE -ne 0) { throw 'Commit the reviewed application and installer source before packaging' }
$sourceZip = Join-Path $payload 'notices/CommaDock-source.zip'
git -C $root archive --format=zip --output=$sourceZip HEAD
if ($LASTEXITCODE -ne 0) { throw 'Source archive failed' }
[IO.File]::WriteAllText((Join-Path $payload 'notices/source-revision.txt'), "$revision`n", [Text.UTF8Encoding]::new($false))
$manifest = @(Get-ChildItem -LiteralPath $payload -Recurse -File | Sort-Object FullName | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $_.FullName.Substring($payload.Length+1).Replace('\','/')
})
$manifest += $downloadedManifest
[IO.File]::WriteAllLines((Join-Path $payload 'SHA256SUMS.txt'), [string[]]$manifest, [Text.UTF8Encoding]::new($false))
$setup = Join-Path $dist ("CommaDock-Setup-{0}-x64.exe" -f $version)
if (Test-Path -LiteralPath $setup) { throw "Installer already exists: $setup. Archive it before rebuilding." }
$args = @("/DPayloadDir=$payload", "/DOutputDir=$dist", "/DAppVersion=$version")
if ($Public) { $args += '/DPublicBuild=1' }
$args += (Join-Path $root 'installer/CommaDock.iss')
& $compiler @args
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $setup)) { throw 'Installer compilation failed' }
$hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$setup.sha256", "$hash  $(Split-Path -Leaf $setup)`n", [Text.UTF8Encoding]::new($false))
Write-Output "Installer: $setup"
Write-Output "Payload: $payload"
Write-Output "SHA256: $hash"
Write-Output ("Size: {0:N1} MiB" -f ((Get-Item -LiteralPath $setup).Length / 1MB))
