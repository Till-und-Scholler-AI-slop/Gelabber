# What the native app's installer holds, in one folder: gelabber.exe and
# gelabber_media.dll of $CARGO_TARGET_DIR\release with the icons, README and
# notices. The folder is under RUNNER_TEMP; GITHUB_ENV gets its path as
# GELABBER_INSTALLER_STAGE, for build-installer.ps1. In a build that signs
# (GELABBER_AUTHENTICODE) it also holds the uninstaller, to be signed there
# like the app. Run from the repository root.
$ErrorActionPreference = 'Stop'
$release = Join-Path $env:CARGO_TARGET_DIR 'release'
$stage = Join-Path $env:RUNNER_TEMP 'native-installer'
# An earlier run's uninstaller must not get into this installer.
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
$null = New-Item -ItemType Directory $stage
Copy-Item (Join-Path $release 'gelabber.exe'), (Join-Path $release 'gelabber_media.dll') $stage
Copy-Item desktop\packaging\icons\icon.ico, desktop\packaging\icons\icon.png, desktop\packaging\native\THIRD-PARTY-NOTICES.txt $stage
Copy-Item desktop\packaging\native\README-windows.txt (Join-Path $stage 'README.txt')
$env:GELABBER_INSTALLER_STAGE = $stage
Add-Content $env:GITHUB_ENV "GELABBER_INSTALLER_STAGE=$stage"
if ($env:GELABBER_AUTHENTICODE) { & (Join-Path $PSScriptRoot 'build-installer.ps1') -ExportUninstaller }
Get-ChildItem $stage | Format-Table Name, Length
