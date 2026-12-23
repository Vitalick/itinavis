# Sign the completed cabinet and MSI database before computing release digests.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$Path = (Resolve-Path -LiteralPath $Path).Path
if (-not ('InstallerSignature' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class InstallerSignature {
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern int MsiGetFileSignatureInformation(string path, uint flags, out IntPtr cert,
                                                      IntPtr hash, IntPtr size);
    [DllImport("crypt32.dll")]
    static extern bool CertFreeCertificateContext(IntPtr certificate);
    public static void Check(string path) {
        IntPtr cert;
        int hr = MsiGetFileSignatureInformation(path, 1 /* MSI_INVALID_HASH_IS_FATAL */,
                                                out cert, IntPtr.Zero, IntPtr.Zero);
        if (cert != IntPtr.Zero) CertFreeCertificateContext(cert);
        Marshal.ThrowExceptionForHR(hr);
    }
}
'@
}
$identity = $null
if ($env:ITINAVIS_CERT_THUMBPRINT) {
    $cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$env:ITINAVIS_CERT_THUMBPRINT"
} else {
    # Use a build-local identity. Never install a root or change machine trust.
    $rsa = [Security.Cryptography.RSA]::Create(3072)
    $req = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
        'CN=Itinavis', $rsa, [Security.Cryptography.HashAlgorithmName]::SHA256,
        [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $usage = [Security.Cryptography.OidCollection]::new()
    [void]$usage.Add([Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3'))
    $req.CertificateExtensions.Add([Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($usage, $true))
    $now = [DateTimeOffset]::UtcNow
    $identity = $req.CreateSelfSigned($now.AddMinutes(-5), $now.AddYears(2))
    $cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new($identity.Export('Pfx'))
}
try {
    $result = Set-AuthenticodeSignature -LiteralPath $Path -Certificate $cert -HashAlgorithm SHA256 -IncludeChain Signer
    $readback = Get-AuthenticodeSignature -LiteralPath $Path
    [InstallerSignature]::Check($Path)
    if ($readback.SignerCertificate.Thumbprint -ne $cert.Thumbprint -or
        $readback.Status -notin 'Valid','NotTrusted','UnknownError') {
        throw "MSI signature failed. $($result.StatusMessage) $($readback.StatusMessage)"
    }
} finally {
    $cert.Dispose()
    if ($identity) { $identity.Dispose(); $rsa.Dispose() }
}
