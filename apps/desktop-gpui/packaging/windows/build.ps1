# Builds the Windows installer into dist\ at the root of the repository. Needs what
# building the app needs (see the README), and NSIS 3.
#
#   .\apps\desktop-gpui\packaging\windows\build.ps1 -Version 0.2.0 -Feed https://...
#
# Without -Feed, the address of the update feed without the track, the app never
# looks for updates. VITE_API_URL sets the default server.
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $Feed
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..\..\..").Path
$app = "$root\apps\desktop-gpui"

function Invoke-Checked([string] $Program, [string[]] $Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}

$makensis = Get-Command makensis -ErrorAction SilentlyContinue
$makensis = if ($makensis) { $makensis.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
if (-not (Test-Path $makensis)) { throw 'NSIS is missing. Install it with: winget install NSIS.NSIS' }

$env:CONDUIT_VERSION = $Version
$env:CONDUIT_UPDATE_FEED = if ($Feed) { $Feed } else { $null }
Push-Location $root
try {
    # The app ends with minutes of work for a single core, so the engine builds
    # alongside it. Each profile has a build folder of its own.
    $p2p = Start-Process cargo -NoNewWindow -PassThru -ArgumentList @('build', '--locked', '--release',
        '-p', 'conduit-p2p', '--bin', 'conduit-p2p', '--target-dir', 'apps\desktop-gpui\target')
    # Without this, PowerShell loses the exit code.
    $null = $p2p.Handle
    Invoke-Checked cargo @('build', '--locked', '--profile', 'dist', '--manifest-path', "$app\Cargo.toml")
    $p2p.WaitForExit()
    if ($p2p.ExitCode -ne 0) { throw "Building conduit-p2p failed with exit code $($p2p.ExitCode)" }
    $programs = "$app\target\installer"
    New-Item -ItemType Directory -Force $programs, "$root\dist" | Out-Null
    Copy-Item "$app\target\dist\conduit.exe", "$app\target\dist\libmpv-2.dll",
        "$app\target\release\conduit-p2p.exe" $programs
    $numbers = ($Version -split '-')[0]
    Invoke-Checked $makensis @('/V2', "/DVERSION=$Version", "/DFILE_VERSION=$numbers.0",
        "/DPROGRAMS=$programs", "/DICON=$root\apps\desktop\icons\icon.ico",
        "/DOUTPUT=$root\dist\conduit-$Version-windows-x64.exe", "$PSScriptRoot\installer.nsi")
} finally {
    Pop-Location
    Remove-Item Env:CONDUIT_VERSION, Env:CONDUIT_UPDATE_FEED -ErrorAction SilentlyContinue
}
