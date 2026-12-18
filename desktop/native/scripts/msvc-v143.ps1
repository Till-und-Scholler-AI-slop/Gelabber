# Makes MSVC's v143 toolset (14.44, Visual Studio 2022's) the default of this
# machine's newest Visual Studio. For CI's throwaway runners: it edits the
# Visual Studio installation.
#
# Visual Studio 2026's own C++ library wants Clang 22 or newer (STL1000).
# libwebrtc M140 brings its own Clang 21, and the runner's LLVM is 20. Chromium's
# scripts, clang-cl, rustc and Meson all read the toolset from this one file.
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
$default = Join-Path $vs 'VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt'
"MSVC toolset of ${vs}: $((Get-Content $default -TotalCount 1).Trim()) -> $($toolset.Name)"
Set-Content -Path $default -Value $toolset.Name
