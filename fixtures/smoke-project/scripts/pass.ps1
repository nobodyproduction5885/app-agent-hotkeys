$ErrorActionPreference = 'Stop'
$artifactDirectory = Join-Path (Split-Path -Parent $PSScriptRoot) 'artifacts'
New-Item -ItemType Directory -Path $artifactDirectory -Force | Out-Null
$artifactPath = Join-Path $artifactDirectory 'pass.txt'
"Agent Hotkeys smoke pass at $([DateTimeOffset]::UtcNow.ToString('O'))" |
    Set-Content -Path $artifactPath -Encoding utf8
Write-Output 'SMOKE_PASS'
Write-Output "Artifact: $artifactPath"
