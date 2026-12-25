[CmdletBinding()]
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$cargo = [regex]::Match([IO.File]::ReadAllText((Join-Path $root 'app/Cargo.toml')), '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
if (!$cargo) { throw 'Version must be numeric major.minor.patch in app/Cargo.toml' }
if ($Tag -ne "v$cargo") { throw "Tag '$Tag' does not match app/Cargo.toml version v$cargo" }
$changelog = [IO.File]::ReadAllText((Join-Path $root 'CHANGELOG.md'))
if ($changelog -notmatch ('(?m)^##\s+' + [regex]::Escape($cargo) + '\b')) { throw "CHANGELOG.md has no '## $cargo' section" }
Write-Output "Release version verified: $cargo"
