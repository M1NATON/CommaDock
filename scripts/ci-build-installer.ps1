[CmdletBinding()]
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$scriptRoot = $PSScriptRoot
& (Join-Path $scriptRoot 'check-release-version.ps1') -Tag $Tag
if ($LASTEXITCODE -ne 0) { throw 'Release version check failed' }
$version = [regex]::Match([IO.File]::ReadAllText((Join-Path $root 'app/Cargo.toml')), '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
if (!$version) { throw 'Version must be numeric major.minor.patch' }
& python (Join-Path $scriptRoot 'setup_assets.py') --check
if ($LASTEXITCODE -ne 0) { throw 'Pinned assets are missing or mismatched; run scripts/setup_assets.py first' }
$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ('commadock-tag-ci-' + [Guid]::NewGuid().ToString('N'))
$legal = Join-Path $tempRoot 'legal'
$innoDir = Join-Path $tempRoot 'inno'
New-Item -ItemType Directory -Force -Path $tempRoot | Out-Null
try {
    & python (Join-Path $scriptRoot 'generate-ci-notices.py') --output $legal
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath (Join-Path $legal 'dependencies.json'))) { throw 'CI notice bundle generation failed' }

    $innoUrl = 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe'
    $innoSetup = Join-Path $tempRoot 'innosetup-7.1.1-x64.exe'
    Invoke-WebRequest -Uri $innoUrl -OutFile $innoSetup -UseBasicParsing
    if ((Get-FileHash -LiteralPath $innoSetup -Algorithm SHA256).Hash.ToLowerInvariant() -ne '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0') { throw 'Inno Setup download digest mismatch' }
    $innoSig = Get-AuthenticodeSignature -LiteralPath $innoSetup
    if ($innoSig.Status -ne 'Valid' -or $innoSig.SignerCertificate.Subject -notmatch 'Pyrsys') { throw 'Inno Setup download is not an authentic Pyrsys release' }
    $setupProcess = Start-Process -FilePath $innoSetup -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/DIR=`"$innoDir`"") -WindowStyle Hidden -PassThru -Wait
    if ($setupProcess.ExitCode -ne 0) { throw "Inno Setup install failed: $($setupProcess.ExitCode)" }
    $iscc = Join-Path $innoDir 'ISCC.exe'
    if (!(Test-Path -LiteralPath $iscc -PathType Leaf)) { throw 'ISCC.exe was not extracted' }

    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (!(Test-Path -LiteralPath $vswhere -PathType Leaf)) { throw 'vswhere.exe not found; install Visual Studio C++ Build Tools' }
    $crt = $null
    foreach ($vs in @(& $vswhere -all -products * -property installationPath)) {
        $redistRoot = Join-Path $vs 'VC\Redist\MSVC'
        if (!(Test-Path -LiteralPath $redistRoot)) { continue }
        foreach ($dir in (Get-ChildItem -LiteralPath $redistRoot -Directory | Sort-Object Name -Descending)) {
            $candidate = Join-Path $dir.FullName 'x64\Microsoft.VC143.CRT'
            if (Test-Path -LiteralPath (Join-Path $candidate 'msvcp140.dll')) { $crt = $candidate; break }
        }
        if ($crt) { break }
    }
    if (!$crt) { throw 'x64 Microsoft.VC143.CRT was not found under Visual Studio' }

    & (Join-Path $scriptRoot 'build-installer.ps1') -InnoCompiler $iscc -VCRedistDir $crt -LegalDir $legal -Public
    $setup = Join-Path $root "dist/public/CommaDock-Setup-$version-x64.exe"
    if (!(Test-Path -LiteralPath $setup -PathType Leaf)) { throw "Expected installer not found: $setup" }
    & (Join-Path $scriptRoot 'check-installer.ps1') -InstallerPath $setup -ExpectedVersion $version -RequireSidecar
    & (Join-Path $scriptRoot 'smoke-installer.ps1') -InstallerPath $setup
    Write-Output "TAG_BUILD_OK tag=$Tag installer=$setup"
} finally {
    if (Test-Path -LiteralPath $tempRoot) { Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue }
}
