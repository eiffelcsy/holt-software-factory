param([string]$Destination)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $vswhere)) { throw 'Install Microsoft C++ Build Tools with Desktop development with C++ first.' }
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'The MSVC C++ toolchain is missing.' }
& (Join-Path $vs 'Common7\Tools\Launch-VsDevShell.ps1') -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Null
Set-Location $repo
$env:CARGO_BUILD_JOBS = '4'
# Keep local preview rebuilds short; no effect on runtime features.
$env:CARGO_PROFILE_RELEASE_LTO = 'false'
$ErrorActionPreference = 'Continue'
& cargo +stable-x86_64-pc-windows-msvc build --release --workspace
if ($LASTEXITCODE -ne 0) { throw 'Backend build failed.' }
& cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path app/src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed.' }
$ErrorActionPreference = 'Stop'
if (-not $Destination) { $Destination = Join-Path $repo 'dist\windows' }
New-Item -ItemType Directory -Force -Path (Join-Path $destination 'bin') | Out-Null
Copy-Item -LiteralPath (Join-Path $repo 'app\src-tauri\target\release\holt-ui.exe') -Destination (Join-Path $destination 'Holt.exe') -Force
Get-ChildItem -LiteralPath (Join-Path $repo 'target\release') -Filter 'holt*.exe' -File | Copy-Item -Destination (Join-Path $destination 'bin') -Force
Write-Output "Built $destination\Holt.exe"
