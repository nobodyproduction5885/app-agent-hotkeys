$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$artifact = Join-Path $root 'artifacts\direct.log'
$line = 'DIRECT_OK {0:o} PID={1}' -f [DateTime]::UtcNow, $PID
Add-Content -LiteralPath $artifact -Value $line -Encoding utf8
Write-Output 'NATIVE_DIRECT_OK'
