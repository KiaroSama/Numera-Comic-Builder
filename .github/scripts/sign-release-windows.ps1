$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:SIGNING_RUNNER -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -ne 'KiaroSama/Numera-Comic-Builder' -or $env:GITHUB_REF -ne 'refs/tags/2.1') {
    throw 'Signing requires the protected 2.1 job on a disposable GitHub-hosted runner.'
}
$fingerprint = $env:CERTIFICATE_SHA256
if ($fingerprint -notmatch '^[A-Fa-f0-9]{64}$' -or
    !$env:SIGNING_PFX -or !$env:SIGNING_PASSWORD) { throw 'Signing identity is incomplete.' }
$privateDir = Join-Path $env:RUNNER_TEMP ("numera-sign-" + [Guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $privateDir
$pfx = Join-Path $privateDir 'publisher.pfx'
$newCertificates = @()
$inspection = [Security.Cryptography.X509Certificates.X509Certificate2Collection]::new()
$temporaryTrustPath = $null
try {
    Write-Host "Checking the publisher certificate and fingerprint."
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:SIGNING_PFX))
    # Inspect the certificate pin and the complete PFX without installing a private key in the user store.
    $inspection.Import($pfx, $env:SIGNING_PASSWORD, [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet)
    $candidates = @($inspection | Where-Object HasPrivateKey)
    if ($candidates.Count -ne 1 -or $candidates[0].GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $fingerprint) {
        throw 'Expected a single private signing identity matching the pinned certificate.'
    }
    $leafPath = "Cert:\CurrentUser\My\$($candidates[0].Thumbprint)"
    if (Test-Path -LiteralPath $leafPath) { throw 'The signing certificate already exists on this runner.' }
    $newCertificates = @($inspection | ForEach-Object { "Cert:\CurrentUser\My\$($_.Thumbprint)" } |
        Select-Object -Unique | Where-Object { !(Test-Path -LiteralPath $_) })
    $password = ConvertTo-SecureString $env:SIGNING_PASSWORD -AsPlainText -Force
    Write-Host "Loading the ephemeral Windows signing identity."
    $null = Import-PfxCertificate -FilePath $pfx -Password $password -CertStoreLocation Cert:\CurrentUser\My
    Remove-Item -LiteralPath $pfx
    Remove-Item Env:SIGNING_PFX, Env:SIGNING_PASSWORD
    $leaf = Get-Item -LiteralPath $leafPath
    if (!$leaf.HasPrivateKey -or $leaf.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $fingerprint) {
        throw 'The Windows signer differs from the pinned certificate.'
    }
    if ($leaf.Subject -eq $leaf.Issuer -and !(Test-Path "Cert:\LocalMachine\Root\$($leaf.Thumbprint)")) {
        # Per-user root imports prompt for desktop confirmation. Install only
        # the pinned public certificate for the lifetime of this isolated job.
        Write-Host "Preparing noninteractive verification of the pinned public certificate."
        $public = Export-Certificate -Cert $leaf -FilePath (Join-Path $privateDir 'pinned.cer')
        $temporaryTrustPath = "Cert:\LocalMachine\Root\$($leaf.Thumbprint)"
        $null = Import-Certificate -FilePath $public.FullName -CertStoreLocation Cert:\LocalMachine\Root
    }
    Write-Host "Locating Windows SDK and preparing the native layouts."
    $kit = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $tool = Get-ChildItem "$kit\*\x64\signtool.exe" | Sort-Object { [Version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$tool) { throw 'Windows SDK signtool.exe is unavailable.' }
    $layouts = Join-Path $env:RUNNER_TEMP 'native-layouts'
    $null = New-Item -ItemType Directory -Path $layouts
    tar -xf (Join-Path $env:RUNNER_TEMP 'incoming/release-layouts.tar') -C $layouts
    foreach ($target in 'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc') {
        $out = Join-Path $env:RUNNER_TEMP "signed-pe/$target"
        $null = New-Item -ItemType Directory -Path $out -Force
        $binary = Join-Path $out 'numera-comic-builder.exe'
        Copy-Item -LiteralPath (Join-Path $layouts "$target/bin/numera-comic-builder.exe") -Destination $binary
        Write-Host "Signing and timestamping $target."
        & $tool.FullName sign /s My /sha1 $leaf.Thumbprint /fd SHA256 /tr 'http://timestamp.digicert.com' /td SHA256 $binary
        Write-Host "Verifying Authenticode and timestamp for $target."
        & $tool.FullName verify /pa /all /tw $binary
        $signature = Get-AuthenticodeSignature -LiteralPath $binary
        if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
            $signature.SignerCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $fingerprint) {
            throw "Could not verify the pinned timestamped signature for $target."
        }
    }
}
finally {
    Remove-Item Env:SIGNING_PFX, Env:SIGNING_PASSWORD -ErrorAction SilentlyContinue
    Write-Host "Removing temporary certificates and signing files."
    $cleanupErrors = @()
    if ($temporaryTrustPath -and (Test-Path -LiteralPath $temporaryTrustPath)) {
        Remove-Item -LiteralPath $temporaryTrustPath -Force -Confirm:$false -ErrorAction Continue -ErrorVariable +cleanupErrors
    }
    foreach ($path in $newCertificates) {
        if (Test-Path -LiteralPath $path) {
            $imported = Get-Item -LiteralPath $path
            if ($imported.HasPrivateKey) { Remove-Item -LiteralPath $path -DeleteKey -Force -Confirm:$false -ErrorAction Continue -ErrorVariable +cleanupErrors }
            else { Remove-Item -LiteralPath $path -Force -Confirm:$false -ErrorAction Continue -ErrorVariable +cleanupErrors }
        }
    }
    foreach ($certificate in $inspection) { $certificate.Dispose() }
    Remove-Item -LiteralPath $privateDir -Recurse -Force -ErrorAction Continue -ErrorVariable +cleanupErrors
    if ($cleanupErrors.Count) { throw 'Windows signing material could not be fully removed from the runner.' }
}
