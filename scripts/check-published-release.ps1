[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [string]$Repository = 'M1NATON/CommaDock'
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
& (Join-Path $PSScriptRoot 'check-release-version.ps1') -Tag $Tag
$version = $Tag.TrimStart('v')
$expectedAsset = "CommaDock-Setup-$version-x64.exe"
$expectedNotices = 'CommaDock-ThirdPartyNotices.zip'
$expectedSums = 'SHA256SUMS.txt'

$token = $env:GITHUB_TOKEN
$headers = @{ 'Accept' = 'application/vnd.github+json'; 'User-Agent' = 'CommaDock-CI' }
if ($token) { $headers['Authorization'] = "Bearer $token" }
$api = "https://api.github.com/repos/$Repository/releases/tags/$Tag"
$release = Invoke-RestMethod -Uri $api -Headers $headers -TimeoutSec 30
if ($release.draft -or $release.prerelease) { throw "Release $Tag is not published" }
if ($release.tag_name -ne $Tag) { throw "Release tag mismatch: $($release.tag_name)" }
$assets = @{}
foreach ($asset in $release.assets) { $assets[$asset.name] = $asset }
foreach ($name in $expectedAsset, $expectedNotices, $expectedSums) {
    if (!$assets.ContainsKey($name)) { throw "Published release is missing asset: $name" }
}
if ($assets.Count -ne 3) {
    $extra = ($assets.Keys | Where-Object { $_ -notin @($expectedAsset, $expectedNotices, $expectedSums) }) -join ', '
    throw "Published release has unexpected assets (expected exactly 3): $extra"
}
$digestPattern = '^sha256:([a-f0-9]{64})$'
foreach ($name in $assets.Keys) {
    $asset = $assets[$name]
    if (!$asset.digest -or $asset.digest -notmatch $digestPattern) { throw "Asset $name has no lowercase sha256 digest" }
    if ([long]$asset.size -le 0) { throw "Asset $name has invalid size" }
    if ($asset.state -ne 'uploaded') { throw "Asset $name is not uploaded ($($asset.state))" }
    $expectedUrl = "https://github.com/$Repository/releases/download/$Tag/$name"
    if ($asset.browser_download_url -ne $expectedUrl) { throw "Asset $name URL is not the release download URL" }
}

$temp = Join-Path ([IO.Path]::GetTempPath()) ('commadock-release-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    $downloaded = @{}
    foreach ($name in $assets.Keys) {
        $file = Join-Path $temp $name
        Invoke-WebRequest -Uri $assets[$name].browser_download_url -Headers @{ 'User-Agent' = 'CommaDock-CI' } -OutFile $file -UseBasicParsing -TimeoutSec 120
        $actualSize = (Get-Item -LiteralPath $file).Length
        if ($actualSize -ne [long]$assets[$name].size) { throw "Downloaded size mismatch for $name" }
        $actualHash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        $expectedHash = [regex]::Match($assets[$name].digest, $digestPattern).Groups[1].Value
        if ($actualHash -ne $expectedHash) { throw "Downloaded SHA-256 mismatch for $name" }
        $downloaded[$name] = $file
    }

    $sums = @{}
    foreach ($line in (Get-Content -LiteralPath $downloaded[$expectedSums])) {
        if ($line.Trim() -eq '') { continue }
        if ($line -notmatch '^([a-f0-9]{64})  (.+)$') { throw 'SHA256SUMS.txt contains a malformed line' }
        $hash = $Matches[1]; $name = $Matches[2]
        if ($sums.ContainsKey($name)) { throw "Duplicate SHA256SUMS.txt entry: $name" }
        $sums[$name] = $hash
    }
    if (!$sums.ContainsKey($expectedAsset)) { throw "SHA256SUMS.txt does not list $expectedAsset" }
    if (!$sums.ContainsKey($expectedNotices)) { throw "SHA256SUMS.txt does not list $expectedNotices" }
    $setupHash = (Get-FileHash -LiteralPath $downloaded[$expectedAsset] -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($sums[$expectedAsset] -ne $setupHash) { throw 'SHA256SUMS.txt installer digest disagrees with asset digest' }
    if ($sums[$expectedNotices] -ne (Get-FileHash -LiteralPath $downloaded[$expectedNotices] -Algorithm SHA256).Hash.ToLowerInvariant()) {
        throw 'SHA256SUMS.txt notices digest disagrees with asset digest'
    }
    & (Join-Path $PSScriptRoot 'check-installer.ps1') -InstallerPath $downloaded[$expectedAsset] -ExpectedVersion $version

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($downloaded[$expectedNotices])
    try {
        $entries = @{}
        foreach ($entry in $zip.Entries) { $entries[$entry.FullName] = $entry }
        foreach ($required in @('dependencies.json', 'DEPENDENCIES.md', 'LICENSE', 'MODELS/assets.lock.json', 'ONNX-RUNTIME-1.22.0/LICENSE', 'ONNX-RUNTIME-1.22.0/ThirdPartyNotices.txt', 'CommaDock-source.zip', 'source-revision.txt')) {
            if (!$entries.ContainsKey($required)) { throw "Notices archive is missing $required" }
        }
        $reader = New-Object IO.StreamReader($entries['dependencies.json'].Open(), [Text.Encoding]::UTF8)
        try { $deps = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
        $lockHash = (Get-FileHash -LiteralPath (Join-Path $root 'app/Cargo.lock') -Algorithm SHA256).Hash
        if ($deps.cargo_lock_sha256 -ne $lockHash) { throw 'Published notice manifest differs from the tagged Cargo.lock' }
        if ($deps.target -ne 'x86_64-pc-windows-msvc') { throw 'Published notices target is not x86_64-pc-windows-msvc' }
        $depsRecords = @($deps.dependencies)
        if ($depsRecords.Count -lt 100) { throw "Published dependency inventory is unexpectedly small: $($depsRecords.Count)" }
        $reader = New-Object IO.StreamReader($entries['source-revision.txt'].Open(), [Text.Encoding]::UTF8)
        try { $revision = $reader.ReadToEnd().Trim() } finally { $reader.Dispose() }
        $tagRevision = (& git -C $root rev-parse "$Tag^{commit}").Trim()
        if ($LASTEXITCODE -ne 0 -or !$tagRevision) { throw "Cannot resolve tag $Tag in the checkout" }
        if ($revision -ne $tagRevision) { throw "Published source revision '$revision' does not match tag $Tag ($tagRevision)" }
        if ($zip.GetEntry('CommaDock-source.zip').Length -le 0) { throw 'Published source archive is empty' }
    } finally { $zip.Dispose() }
    Write-Output "PUBLISHED_RELEASE_OK tag=$Tag installer=$expectedAsset sha256=$setupHash"
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue }
}
