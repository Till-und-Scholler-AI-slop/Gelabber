# gelabber-native-windows-x64-setup.exe (current directory) as a user runs it,
# then as the app's updater does (shortcuts kept, the app restarted with its
# arguments), then its uninstaller, silent and by hand with the sign-in deleted;
# each time it checks what is installed and what is left. Installs into this
# account: run it on a test machine only.
# $CARGO_TARGET_DIR\release\gelabber.exe is the binary the installer must hold;
# in a build that signs (GELABBER_AUTHENTICODE) the signed files of the stage are
# (GELABBER_INSTALLER_STAGE), and Windows must accept their signatures.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$id = 'io.github.till-und-scholler-ai-slop.gelabber'
$install = Join-Path $env:LOCALAPPDATA 'Gelabber'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Gelabber.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Gelabber.lnk'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Gelabber'
# gelabber:// links (GEL-312).
$schemeKey = 'HKCU:\Software\Classes\gelabber'
# desktop/packaging/native/version.sh
$version = $env:DESKTOP_VERSION
if (-not $version) { throw 'DESKTOP_VERSION is not set (desktop/packaging/native/version.sh)' }
$signed = [bool]$env:GELABBER_AUTHENTICODE
if ($signed -and -not $env:GELABBER_INSTALLER_STAGE) { throw 'GELABBER_AUTHENTICODE is set, but not GELABBER_INSTALLER_STAGE: the signed files to compare with are in the stage (stage-installer.ps1)' }
$authenticode = Join-Path $PSScriptRoot 'authenticode.ps1'
$built = Join-Path $env:CARGO_TARGET_DIR 'release\gelabber.exe'
$packed = if ($signed) { 'gelabber.exe', 'uninstall.exe' | ForEach-Object { Join-Path $env:GELABBER_INSTALLER_STAGE $_ } } else { $built }
# $while runs with the process started, before the wait for its end.
function Run($file, [string[]]$arguments, $minutes, [scriptblock]$while) {
  $process = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
  # Without the handle taken now, the exit code is gone once the process ends.
  $null = $process.Handle
  if ($while) { & $while $process }
  if (-not $process.WaitForExit($minutes * 60 * 1000)) {
    $process.Kill()
    throw "$file $arguments did not end within $minutes minutes"
  }
  if ($process.ExitCode -ne 0) { throw "$file $arguments ended with exit code $($process.ExitCode)" }
}
# The app this setup installed, with the shortcuts that lead to it.
function Installed($shortcuts) {
  foreach ($file in 'gelabber.exe', 'gelabber_media.dll', 'icon.png', 'icon.ico', 'README.txt', 'THIRD-PARTY-NOTICES.txt', 'uninstall.exe') {
    if (-not (Test-Path (Join-Path $install $file))) { throw "missing after the install: $file" }
  }
  foreach ($file in $packed) {
    $name = Split-Path $file -Leaf
    if ((Get-FileHash (Join-Path $install $name)).Hash -ne (Get-FileHash $file).Hash) {
      throw "the installed $name is not the one built here ($file)"
    }
  }
  if ($signed) { & $authenticode verify $setup (Join-Path $install 'gelabber.exe') (Join-Path $install 'uninstall.exe') }
  $entry = Get-ItemProperty -LiteralPath $uninstallKey -ErrorAction SilentlyContinue
  if (-not $entry) { throw 'no entry among the installed apps (uninstall key of the account)' }
  if ($entry.DisplayVersion -ne $version) { throw "the installed apps list version $($entry.DisplayVersion), not $version" }
  "installed: $($entry.DisplayName) $($entry.DisplayVersion) in $install"
  $scheme = Get-ItemProperty -LiteralPath $schemeKey -ErrorAction SilentlyContinue
  if (-not $scheme -or $null -eq $scheme.'URL Protocol') { throw 'gelabber:// links are not registered' }
  $command = (Get-ItemProperty -LiteralPath "$schemeKey\shell\open\command").'(default)'
  $expected = '"{0}" "%1"' -f (Join-Path $install 'gelabber.exe')
  if ($command -ne $expected) { throw "gelabber:// links start $command, not $expected" }
  foreach ($shortcut in $shortcuts) {
    if (-not (Test-Path $shortcut)) { throw "no shortcut $shortcut" }
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath
    if ($target -ne (Join-Path $install 'gelabber.exe')) { throw "$shortcut leads to $target" }
    $item = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $shortcut)).ParseName((Split-Path $shortcut -Leaf))
    $aumid = $item.ExtendedProperty('System.AppUserModel.ID')
    if ($aumid -ne $id) { throw "$shortcut has the AppUserModelId '$aumid', not $id" }
  }
}
# The uninstaller, silent or with $answers, which presses its buttons.
function Removed([scriptblock]$answers) {
  $started = (Get-Date).ToUniversalTime()
  $uninstaller = Join-Path $install 'uninstall.exe'
  if ($answers) { Start-Process -FilePath $uninstaller; & $answers } else { Start-Process -FilePath $uninstaller -ArgumentList '/S' }
  $left = {
    @($install, $lnk, $desktop, $uninstallKey, "HKCU:\Software\Classes\AppUserModelId\$id", $schemeKey) |
      Where-Object { Test-Path -LiteralPath $_ }
  }
  $deadline = (Get-Date).AddMinutes(3)
  while ((& $left) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 1 }
  $rest = @(& $left)
  # A write after the uninstaller's start means written again; else it could not delete the file, still held or held then (GEL-374).
  foreach ($file in @($rest | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf })) {
    $item = Get-Item -LiteralPath $file
    "${file}: written $($item.LastWriteTimeUtc.ToString('o')), uninstaller started $($started.ToString('o'))"
    try { Remove-Item -LiteralPath $file -ErrorAction Stop; "${file}: deletes now" } catch { "${file}: does not delete now: $($_.Exception.Message)" }
  }
  if ($rest) { throw "left behind by the uninstaller: $($rest -join ', ')" }
  if (-not $answers -and -not (Test-Path -LiteralPath 'HKCU:\Software\Gelabber\Gelabber')) {
    throw "the uninstaller removed the installer's note of the folder without being asked"
  }
}
Add-Type -Namespace Native -Name Dialog -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string title);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int size);
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
[DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
'@
# Presses button $id of the uninstaller's dialog once it can be pressed.
function Press($id) {
  $deadline = (Get-Date).AddMinutes(1)
  while ((Get-Date) -lt $deadline) {
    $dialog = [IntPtr]::Zero
    while (($dialog = [Native.Dialog]::FindWindowEx([IntPtr]::Zero, $dialog, '#32770', [NullString]::Value)) -ne [IntPtr]::Zero) {
      $title = [Text.StringBuilder]::new(200)
      $null = [Native.Dialog]::GetWindowText($dialog, $title, 200)
      $button = [Native.Dialog]::GetDlgItem($dialog, $id)
      if ("$title" -like 'Gelabber*' -and $button -ne [IntPtr]::Zero -and [Native.Dialog]::IsWindowEnabled($button)) {
        # WM_COMMAND
        $null = [Native.Dialog]::PostMessage($dialog, 0x111, [IntPtr]$id, [IntPtr]::Zero)
        return
      }
    }
    Start-Sleep -Milliseconds 100
  }
  throw "the uninstaller showed no button $id"
}
# Sign-ins as the app keeps them (session.rs, accounts.rs), and another program's.
$signIns = 'Gelabber/https://gelabber.invalid', 'Gelabber/https://gelabber.invalid#00000000-0000-0000-0000-000000000001'
$foreign = 'NotGelabber/https://gelabber.invalid'
function Kept($targets) {
  $list = cmdkey /list | Out-String
  @($targets | Where-Object { $list -match "target=$([regex]::Escape($_))\s" })
}
$setup = (Resolve-Path gelabber-native-windows-x64-setup.exe).Path
# A check that only ever passes proves nothing: the app before it was signed, and no timestamp.
if ($signed) { & $authenticode self-test $built $setup }
Run $setup '/S' 10
Installed @($lnk, $desktop)
# The updater's arguments (update.rs): the restarted app ends by itself once it painted (GELABBER_SMOKE).
$env:GELABBER_SMOKE = '10'
# The desktop link as the Tauri app left it, held open by another program (the
# shell, a virus scanner) when the update writes it: the update must still
# point it at gelabber.exe (GEL-432). The size is written just before the links.
Remove-Item -LiteralPath $desktop
$tauri = (New-Object -ComObject WScript.Shell).CreateShortcut($desktop)
$tauri.TargetPath = Join-Path $install 'gelabber-desktop.exe'
$tauri.Save()
Remove-ItemProperty -LiteralPath $uninstallKey -Name EstimatedSize
$held = [IO.File]::Open($desktop, 'Open', 'Read', 'None')
try {
  Run $setup '/P', '/UPDATE', '/R', '/ARGS', '--server', '"https://gelabber.invalid"' 10 {
    param($process)
    while (-not (Get-ItemProperty -LiteralPath $uninstallKey -Name EstimatedSize -ErrorAction SilentlyContinue)) {
      if ($process.HasExited) { throw 'the update ended before it wrote its size' }
      Start-Sleep -Milliseconds 50
    }
    # The fault: held 2 s past that point, within the installer's 5 s of retries.
    Start-Sleep -Seconds 2
    $held.Dispose()
  }
} finally { $held.Dispose() }
$restarted = @(Get-Process -Name gelabber -ErrorAction SilentlyContinue)
if (-not $restarted) { throw 'the update did not start gelabber.exe (/R)' }
foreach ($process in $restarted) { $null = $process.Handle }
foreach ($process in $restarted) {
  if (-not $process.WaitForExit(120 * 1000)) { throw 'the restarted gelabber.exe did not end within 2 minutes' }
  if ($process.ExitCode -ne 0) { throw "the restarted gelabber.exe ended with exit code $($process.ExitCode), not 0 (painted)" }
}
Remove-Item Env:GELABBER_SMOKE
Installed @($lnk, $desktop)
foreach ($target in @($signIns) + $foreign) { $null = cmdkey "/generic:$target" /user:install-test /pass:install-test }
Removed
if ((Kept $signIns).Count -ne 2) { throw 'the silent uninstaller deleted the sign-in' }
# Removed by hand, "Also delete Gelabber's settings and sign-in" answered with
# Yes (GEL-816): Uninstall, Yes, Close.
Run $setup '/S' 10
Removed { Press 1; Press 6; Press 1 }
$rest = @(Kept $signIns)
if ($rest) { throw "the uninstaller left the sign-in behind: $($rest -join ', ')" }
if (-not (Kept $foreign)) { throw "the uninstaller deleted another program's credential" }
if (Test-Path -LiteralPath 'HKCU:\Software\Gelabber\Gelabber') { throw "the uninstaller kept the installer's note of the folder" }
$null = cmdkey "/delete:$foreign"
