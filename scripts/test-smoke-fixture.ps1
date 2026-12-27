[CmdletBinding()]
param(
    [switch]$SimulateFailureAfterArtifact
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
$smokeRoot = [System.IO.Path]::GetFullPath((Join-Path $repo 'fixtures\smoke-project'))
$artifactDirectory = [System.IO.Path]::GetFullPath((Join-Path $smokeRoot 'artifacts'))
$artifactPath = Join-Path $artifactDirectory 'pass.txt'
$passScript = Join-Path $smokeRoot 'scripts\pass.ps1'
$smokePrefix = $smokeRoot.TrimEnd([System.IO.Path]::DirectorySeparatorChar) +
    [System.IO.Path]::DirectorySeparatorChar

if (-not $artifactDirectory.StartsWith($smokePrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to clean an artifact path outside the smoke fixture: $artifactDirectory"
}

function Remove-SmokeArtifacts {
    if (Test-Path -LiteralPath $artifactDirectory) {
        Remove-Item -LiteralPath $artifactDirectory -Recurse -Force
    }
}

try {
    Remove-SmokeArtifacts

    $output = & pwsh -NoLogo -NoProfile -ExecutionPolicy Bypass -File $passScript 2>&1
    $exitCode = $LASTEXITCODE
    $output | Write-Output

    if ($exitCode -ne 0) {
        throw "Smoke pass script failed with exit code $exitCode."
    }
    if ($output -notcontains 'SMOKE_PASS') {
        throw 'Smoke pass script did not emit SMOKE_PASS.'
    }
    if (-not (Test-Path -LiteralPath $artifactPath -PathType Leaf)) {
        throw "Smoke pass script did not create the expected artifact: $artifactPath"
    }
    if ($SimulateFailureAfterArtifact) {
        throw 'Simulated smoke fixture failure after artifact creation.'
    }
}
finally {
    Remove-SmokeArtifacts
}

if (Test-Path -LiteralPath $artifactDirectory) {
    throw "Smoke artifact cleanup failed: $artifactDirectory"
}

Write-Output 'SMOKE_FIXTURE_ARTIFACT_LIFECYCLE_PASS'
