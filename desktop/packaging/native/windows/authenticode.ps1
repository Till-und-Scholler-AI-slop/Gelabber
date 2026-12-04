# Authenticode signatures, as Windows checks them (the updater's minisign
# signature is sign-update.ps1's):
#
#   authenticode.ps1 test-certificate            a certificate of this CI run, trusted on this machine only
#   authenticode.ps1 sign <files>                signs them with it (GELABBER_AUTHENTICODE_THUMBPRINT)
#   authenticode.ps1 verify [-Timestamp] <files> fails unless each signature is valid (and has a timestamp)
#   authenticode.ps1 self-test <unsigned file> <file signed without a timestamp>
#                                                fails unless verify refuses both
param(
  [Parameter(Mandatory, Position = 0)]
  [ValidateSet('test-certificate', 'sign', 'verify', 'self-test')]
  [string]$Command,
  [switch]$Timestamp,
  [Parameter(ValueFromRemainingArguments)]
  [string[]]$Files
)
$ErrorActionPreference = 'Stop'

function TestCertificate {
  # It changes the machine's certificate stores: never on a developer's machine.
  if ($env:CI -in $null, '', '0', 'false') { throw 'test-certificate runs in CI only (CI is not set)' }
  # Before anything is trusted: the thumbprint must reach the steps that sign.
  if (-not $env:GITHUB_ENV) { throw 'test-certificate needs GITHUB_ENV (a step of a workflow)' }
  $made = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=Gelabber CI test (not a release)' -HashAlgorithm SHA256 -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddDays(2)
  # From the store: what the command returns may be a copy without its key
  # (Windows PowerShell's session). CurrentUser\Root would ask in a dialog.
  $certificate = Get-Item "Cert:\CurrentUser\My\$($made.Thumbprint)"
  $trusted = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
  $trusted.Open('ReadWrite')
  # Trusted without its link to the key, which stays in the account's store.
  $public = [Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate.RawData)
  try { $trusted.Add($public) } finally { $trusted.Close() }
  Add-Content $env:GITHUB_ENV "GELABBER_AUTHENTICODE_THUMBPRINT=$($certificate.Thumbprint)"
  "test certificate: $($certificate.Subject), $($certificate.Thumbprint)"
}

# Without a timestamp: CI must not depend on a timestamp server.
function Sign($paths) {
  if (-not $env:GELABBER_AUTHENTICODE_THUMBPRINT) { throw 'GELABBER_AUTHENTICODE_THUMBPRINT is not set (authenticode.ps1 test-certificate)' }
  $certificate = Get-Item "Cert:\CurrentUser\My\$($env:GELABBER_AUTHENTICODE_THUMBPRINT)"
  foreach ($path in $paths) {
    $signature = Set-AuthenticodeSignature -LiteralPath $path -Certificate $certificate -HashAlgorithm SHA256
    if ($signature.Status -ne 'Valid') { throw "${path}: signing it gave $($signature.Status): $($signature.StatusMessage)" }
    "signed: $path"
  }
}

function Verify($paths, $timestamped) {
  foreach ($path in $paths) {
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -ne 'Valid') { throw "${path}: $($signature.Status), not a valid Authenticode signature" }
    if ($timestamped -and -not $signature.TimeStamperCertificate) { throw "${path}: the Authenticode signature has no timestamp" }
    "${path}: $($signature.Status), signed by $($signature.SignerCertificate.Subject)"
  }
}

function Refused($reason, [scriptblock]$check) {
  try { $null = & $check } catch {
    if ($_.Exception.Message -notlike "*$reason*") { throw }
    "refused, as it must be: $($_.Exception.Message)"
    return
  }
  throw "verify accepted a file it must refuse ($reason)"
}

if ($Command -ne 'test-certificate' -and -not $Files) { throw "${Command}: no files given" }
switch ($Command) {
  'test-certificate' { TestCertificate }
  'sign' { Sign $Files }
  'verify' { Verify $Files $Timestamp }
  'self-test' {
    if ($Files.Count -ne 2) { throw 'self-test takes an unsigned file and one signed without a timestamp' }
    Refused 'NotSigned' { Verify $Files[0] $false }
    Refused 'no timestamp' { Verify $Files[1] $true }
  }
}
