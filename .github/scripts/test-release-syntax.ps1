$path = Join-Path $PSScriptRoot 'sign-release-windows.ps1'
$tokens = $null
$errors = $null
$null = [Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw ($errors -join "`n") }
$signing = Get-Content -LiteralPath $path -Raw
if ($signing.Contains('Cert:\CurrentUser\Root')) {
    throw 'The per-user root store can open an interactive trust dialog.'
}
foreach ($guard in 'Cert:\LocalMachine\Root', 'github-hosted', 'CERTIFICATE_SHA256', 'TimeStamperCertificate', 'Remove-Item -LiteralPath $temporaryTrustPath') {
    if (!$signing.Contains($guard)) { throw "Missing Windows signing safeguard: $guard" }
}
