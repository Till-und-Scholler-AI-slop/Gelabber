# Makes MSVC's v143 toolset (14.44, Visual Studio 2022's) the default of this
# machine's newest Visual Studio. For CI's throwaway runners: it edits the
# Visual Studio installation.
#
# Visual Studio 2026's own C++ library wants Clang 22 or newer (STL1000).
# libwebrtc M140 brings its own Clang 21, and the runner's LLVM is 20.
$ErrorActionPreference = 'Stop'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products '*' -property installationPath
if (-not $vs) { throw 'no Visual Studio installation' }
$toolset = Get-ChildItem (Join-Path $vs 'VC\Tools\MSVC') -Directory -Filter '14.44.*' |
  Where-Object { Test-Path (Join-Path $_.FullName 'lib\x64\libcmt.lib') } |
  Sort-Object { [version]$_.Name } | Select-Object -Last 1
if (-not $toolset) {
  throw "$vs has no MSVC v143 toolset (14.44) for x64: install the component Microsoft.VisualStudio.Component.VC.14.44.17.14.x86.x64"
}
# clang-cl and rustc read default.txt; vcvarsall, and with it Chromium's scripts
# and Meson, reads the newest toolset's own file (v145.default.txt) first.
$build = Join-Path $vs 'VC\Auxiliary\Build'
$before = (Get-Content (Join-Path $build 'Microsoft.VCToolsVersion.default.txt') -TotalCount 1).Trim()
Get-ChildItem $build -File -Filter 'Microsoft.VCToolsVersion.*default.txt' |
  Where-Object { (Get-Content $_.FullName -TotalCount 1).Trim() -eq $before } |
  ForEach-Object { Set-Content -Path $_.FullName -Value $toolset.Name }
# Another Visual Studio may look elsewhere: fail here, not hours into a build.
$env:VCToolsVersion = $null
$chosen = cmd /c "`"$build\vcvarsall.bat`" amd64 >nul && set VCToolsVersion"
if ($chosen -ne "VCToolsVersion=$($toolset.Name)") { throw "vcvarsall chooses '$chosen', not $($toolset.Name)" }
"MSVC toolset of ${vs}: $before -> $($toolset.Name)"
