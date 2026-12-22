# Signs a program with the certificate that REVIN_SIGN names, and stamps the time so that the
# signature outlives the certificate.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
$certificate = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object Thumbprint -EQ $env:REVIN_SIGN
if (-not $certificate) { throw "No code signing certificate has the thumbprint $env:REVIN_SIGN." }
for ($try = 1; ; $try++) {
    try {
        $signed = Set-AuthenticodeSignature -LiteralPath $File -Certificate $certificate -HashAlgorithm SHA256 `
            -TimestampServer 'http://timestamp.digicert.com'
        break
    } catch [System.IO.IOException] {
        # Virus scanners and sync tools hold a new file for a moment.
        if ($try -ge 10) { throw }
        Start-Sleep -Seconds 2
    }
}
if (-not $signed.SignerCertificate -or -not $signed.TimeStamperCertificate -or $signed.Status -in 'HashMismatch', 'NotSigned') {
    throw "Signing failed: $($signed.StatusMessage)"
}
"Signed $File as $($certificate.Subject)"
