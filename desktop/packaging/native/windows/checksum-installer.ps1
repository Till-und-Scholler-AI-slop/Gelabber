# gelabber-native-windows-x64-setup.exe.sha256 next to the installer in the
# current directory, and both in GITHUB_STEP_SUMMARY. After signing, which
# changes the file.
$ErrorActionPreference = 'Stop'
$name = 'gelabber-native-windows-x64-setup.exe'
$hash = (Get-FileHash $name -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $PWD "$name.sha256"), "$hash  $name`n")
@(
  '### Native app (Windows x64)', '',
  '| file | size | sha256 |', '|---|---|---|',
  "| $name | $([math]::Round((Get-Item $name).Length / 1MB, 1)) MiB | $hash |"
) | Add-Content $env:GITHUB_STEP_SUMMARY
