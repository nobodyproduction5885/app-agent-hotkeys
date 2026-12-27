$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$artifact = Join-Path $root 'artifacts\confirm.log'
$line = 'CONFIRM_OK {0:o} PID={1}' -f [DateTime]::UtcNow, $PID
Add-Content -LiteralPath $artifact -Value $line -Encoding utf8
Write-Output 'NATIVE_CONFIRM_OK'
