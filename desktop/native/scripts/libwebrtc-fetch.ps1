# Fetches a stored Windows libwebrtc package, an asset of the libwebrtc-packages
# release, into a package directory, as a step output:
#
#   libwebrtc-fetch.ps1 [-OrBuild] -Key <key> -Package <package dir>    outputs found=true or found=false
#
# The rules of libwebrtc-fetch.sh, which fetches the Linux package: only a
# package with the SHA-256 that desktop/native/libwebrtc-packages.sha256 lists
# for <key>.tar.gz is taken. One that is not listed or not in the release
# fails, unless -OrBuild: then found=false, and desktop-native.yml builds it.
# Needs gh and GITHUB_REPOSITORY (GH_TOKEN in CI).
param(
  [Parameter(Mandatory)][string]$Key,
  [Parameter(Mandatory)][string]$Package,
  [switch]$OrBuild
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (-not $env:GITHUB_REPOSITORY) { throw 'GITHUB_REPOSITORY: the repository whose libwebrtc-packages release holds the package' }
$asset = "$Key.tar.gz"
# Windows' own tar takes C:\ paths, which Git's does not.
$tar = if ($IsWindows) { "$env:SystemRoot\System32\tar.exe" } else { 'tar' }

$missing = $null
$pin = Get-Content (Join-Path $PSScriptRoot '../libwebrtc-packages.sha256') |
  Where-Object { ($_ -split '\s+')[1] -ceq $asset } | Select-Object -First 1
$fetch = Join-Path $Package ".fetch.$PID"
try {
  if (-not $pin) {
    $missing = "desktop/native/libwebrtc-packages.sha256 lists no $asset"
  } else {
    New-Item -ItemType Directory -Force $fetch | Out-Null
    # Only found=... is output, which desktop-native.yml appends to $GITHUB_OUTPUT.
    gh release download libwebrtc-packages --repo $env:GITHUB_REPOSITORY --pattern $asset --dir $fetch | Out-Host
    if ($LASTEXITCODE -ne 0) { $missing = "The libwebrtc-packages release holds no $asset" }
  }
  if (-not $missing) {
    $archive = Join-Path $fetch $asset
    if ((Get-FileHash -Algorithm SHA256 $archive).Hash -ne ($pin -split '\s+')[0]) {
      throw "The stored $asset is not the one desktop/native/libwebrtc-packages.sha256 lists."
    }
    & $tar -xzf $archive -C $Package | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "The stored $asset does not unpack." }
    if (-not (Test-Path (Join-Path $Package 'lib/webrtc.lib'))) { throw "The stored $asset holds no lib/webrtc.lib." }
  }
} finally {
  if (Test-Path $fetch) { Remove-Item -Recurse -Force $fetch }
}
if ($missing -and -not $OrBuild) {
  throw "${missing}: desktop-native.yml builds it, libwebrtc-store.yml stores it after a push to a version branch."
}
if ($missing) { Write-Host "$missing, so the package is built." }
"found=$(if ($missing) { 'false' } else { 'true' })"
# Not gh's code for a package that is built instead: the step ends with it.
exit 0
