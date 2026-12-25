[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InstallerPath,
    [string]$ExpectedVersion,
    [switch]$RequireSidecar
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$installer = (Resolve-Path -LiteralPath $InstallerPath).Path
if (!(Test-Path -LiteralPath $installer -PathType Leaf)) { throw "Installer not found: $installer" }
if (!$ExpectedVersion) {
    $ExpectedVersion = [regex]::Match([IO.File]::ReadAllText((Join-Path $root 'app/Cargo.toml')), '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
}
if ($ExpectedVersion -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw "Invalid expected version: $ExpectedVersion" }
$leaf = Split-Path -Leaf $installer
$expectedName = "CommaDock-Setup-$ExpectedVersion-x64.exe"
if ($leaf -ne $expectedName) { throw "Installer name '$leaf' must be '$expectedName'" }
$stream = [IO.File]::OpenRead($installer)
try {
    $magic = New-Object byte[] 2
    if ($stream.Read($magic, 0, 2) -ne 2 -or $magic[0] -ne 0x4D -or $magic[1] -ne 0x5A) { throw 'Installer is not a Windows PE file' }
} finally { $stream.Dispose() }
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($installer)
if ($info.ProductVersion.Trim() -ne $ExpectedVersion) { throw "Installer ProductVersion '$($info.ProductVersion)' does not match $ExpectedVersion" }
$hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant()
if ($RequireSidecar) {
    $sidecar = "$installer.sha256"
    if (!(Test-Path -LiteralPath $sidecar -PathType Leaf)) { throw "Missing checksum file: $sidecar" }
    $text = [IO.File]::ReadAllText($sidecar).Trim()
    if ($text -notmatch '^([a-f0-9]{64})  (.+)$') { throw "Invalid checksum file: $sidecar" }
    if ($Matches[1] -ne $hash -or $Matches[2] -ne $leaf) { throw 'Checksum file does not match installer name and SHA-256' }
}
Write-Output ("INSTALLER_OK name={0} version={1} bytes={2} sha256={3}" -f $leaf, $ExpectedVersion, (Get-Item -LiteralPath $installer).Length, $hash)
