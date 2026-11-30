$ErrorActionPreference = 'Stop'

$binary = Join-Path bin $env:EXECUTABLE_NAME
New-Item -ItemType Directory -Force bin | Out-Null
Move-Item "target/$env:MATRIX_TARGET/release/$env:EXECUTABLE_NAME" $binary

& "./$binary" --version
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

& "./$binary" --json verify-plugins
exit $LASTEXITCODE
