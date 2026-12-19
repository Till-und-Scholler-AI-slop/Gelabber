# The native app's installer from installer.nsi and what stage-installer.ps1
# staged (GELABBER_INSTALLER_STAGE): writes gelabber-native-windows-x64-setup.exe
# into the current directory (the repository root). An uninstall.exe in the
# stage becomes the installed uninstaller, as it is; -ExportUninstaller (from
# stage-installer.ps1) only writes it there. NSIS from the machine, else 3.10
# from Chocolatey (CI: windows-2025 has none). DESKTOP_VERSION is the app's
# version (version.sh).
param([switch]$ExportUninstaller)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$makensis = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
if (-not (Test-Path $makensis)) {
  choco install nsis --version 3.10.0 --yes --no-progress
  $makensis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
}
& $makensis /VERSION
# desktop/packaging/native/version.sh
$version = $env:DESKTOP_VERSION
if (-not $version) { throw 'DESKTOP_VERSION is not set (desktop/packaging/native/version.sh)' }
$stage = $env:GELABBER_INSTALLER_STAGE
if (-not $stage) { throw 'GELABBER_INSTALLER_STAGE is not set (stage-installer.ps1)' }
$setup = Join-Path $PWD 'gelabber-native-windows-x64-setup.exe'
$uninstaller = Join-Path $stage 'uninstall.exe'
# cmd runs the command; makensis puts its uninstaller's path for %1.
$finalize = @()
if ($ExportUninstaller) {
  # The same build: makensis makes the uninstaller the installer will hold.
  # Without the app in it (EXPORT_UNINSTALLER), as nothing else of it is kept.
  $setup = Join-Path $env:RUNNER_TEMP 'uninstaller-export.exe'
  $finalize = @("/DUNINSTFINALIZE=copy /b /y `"%1`" `"$uninstaller`"", '/DEXPORT_UNINSTALLER')
} elseif ($env:GELABBER_AUTHENTICODE -and -not (Test-Path $uninstaller)) {
  # Without it makensis would pack the uninstaller it makes, unsigned.
  throw "a build that signs needs the signed $uninstaller (stage-installer.ps1, authenticode.ps1 sign)"
} elseif (Test-Path $uninstaller) {
  $finalize = @("/DUNINSTFINALIZE=copy /b /y `"$uninstaller`" `"%1`"")
}
# Windows wants four numbers in the file version: no pre-release part.
$numeric = "$(($version -split '[-+]')[0]).0"
& $makensis /V3 "/DVERSION=$version" "/DFILEVERSION=$numeric" "/DSOURCE=$stage" "/DOUTFILE=$setup" @finalize desktop\packaging\native\windows\installer.nsi
if ($ExportUninstaller) { Remove-Item $setup }
