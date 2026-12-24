# Test-only CA. The leaf private key stays in the Node process. The signer is
# created in memory and disposed here. Only public X.509 bytes cross the pipe.
using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates
$ErrorActionPreference='Stop'
$issuerKey=[RSA]::Create(2048)
$leafKey=[RSA]::Create()
try {
    $public=[Convert]::FromBase64String([Console]::ReadLine())
    [int]$used=0
    $leafKey.ImportSubjectPublicKeyInfo($public,[ref]$used)
    if($used -ne $public.Length){throw 'Unexpected fixture public key'}
    $signer=[X509SignatureGenerator]::CreateForRSA($issuerKey,[RSASignaturePadding]::Pkcs1)
    $issuer=[X500DistinguishedName]::new("CN=SearchDBPad Loopback $([guid]::NewGuid().ToString('N'))")
    $start=[DateTimeOffset]::UtcNow.AddMinutes(-5)
    $end=$start.AddHours(2)
    function New-FixtureCertificate([bool]$Root,[bool]$Other) {
        $name=if($Root){$issuer}else{[X500DistinguishedName]::new('CN=fixture.invalid')}
        $key=if($Root){$issuerKey}else{$leafKey}
        $r=[CertificateRequest]::new($name,$key,[HashAlgorithmName]::SHA256,[RSASignaturePadding]::Pkcs1)
        $r.CertificateExtensions.Add([X509BasicConstraintsExtension]::new($Root,$Root,0,$true))
        if($Root) {
            $use=[X509KeyUsageFlags]::KeyCertSign -bor [X509KeyUsageFlags]::CrlSign
        }else{
            $use=[X509KeyUsageFlags]::DigitalSignature -bor [X509KeyUsageFlags]::KeyEncipherment
            $names=[SubjectAlternativeNameBuilder]::new()
            if($Other){$names.AddDnsName('other.invalid')}else{$names.AddIpAddress([Net.IPAddress]::Loopback)}
            $r.CertificateExtensions.Add($names.Build())
            $oids=[OidCollection]::new()
            [void]$oids.Add([Oid]::new('1.3.6.1.5.5.7.3.1'))
            $r.CertificateExtensions.Add([X509EnhancedKeyUsageExtension]::new($oids,$true))
        }
        $r.CertificateExtensions.Add([X509KeyUsageExtension]::new($use,$true))
        $r.CertificateExtensions.Add([X509SubjectKeyIdentifierExtension]::new($r.PublicKey,$false))
        $cert=$r.Create($issuer,$signer,$start,$end,[guid]::NewGuid().ToByteArray())
        try { [Convert]::ToBase64String($cert.RawData) }finally{ $cert.Dispose() }
    }
    [ordered]@{
        authority=New-FixtureCertificate $true $false
        primary=New-FixtureCertificate $false $false
        other=New-FixtureCertificate $false $true
    } | ConvertTo-Json -Compress
} finally {
    $issuerKey.Dispose()
    $leafKey.Dispose()
}
