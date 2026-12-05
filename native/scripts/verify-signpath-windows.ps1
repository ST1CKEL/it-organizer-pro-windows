param([Parameter(Mandatory)][string]$Directory)

$ErrorActionPreference = 'Stop'
$programs = @(Get-ChildItem -LiteralPath $Directory -Filter '*.exe' -File)
if ($programs.Count -ne 5) {
    throw 'Expected all five Windows programs.'
}
foreach ($program in $programs) {
    $signature = Get-AuthenticodeSignature -LiteralPath $program.FullName
    if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode') {
        throw "Missing or invalid embedded Authenticode signature on $($program.Name): $($signature.Status)"
    }
    $publisher = $signature.SignerCertificate.GetNameInfo(
        [System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)
    if ($publisher -cne 'SignPath Foundation' -or $null -eq $signature.TimeStamperCertificate) {
        throw "Unexpected publisher or missing timestamp on $($program.Name)."
    }
    Write-Output "$($program.Name): valid timestamped Authenticode signature from $publisher"
}
