$ErrorActionPreference = 'Stop'

$binary = Join-Path bin $env:EXECUTABLE_NAME
New-Item -ItemType Directory -Force bin | Out-Null
Move-Item "target/$env:MATRIX_TARGET/release/$env:EXECUTABLE_NAME" $binary

& "./$binary" --version
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$metadata = Get-Content -Raw config/plugin.json | ConvertFrom-Json
$doctorOutput = & "./$binary" --project $env:RUNNER_TEMP --json doctor
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$doctor = $doctorOutput | ConvertFrom-Json
if ($doctor.source_commit -cne $env:GITHUB_SHA -or
    $doctor.version -cne $metadata.version -or
    $doctor.publisher -cne $metadata.author -or
    $doctor.source_repository -cne $metadata.repository) {
    throw 'The staged executable does not identify this source commit, package version and publisher.'
}

& "./$binary" --json verify-plugins
exit $LASTEXITCODE
