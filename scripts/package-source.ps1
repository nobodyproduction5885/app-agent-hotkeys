[CmdletBinding()]
param(
    [string]$Destination = (Join-Path (Split-Path -Parent $PSScriptRoot) '..\app-agent-hotkeys-source.zip')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
$repoName = Split-Path -Leaf $repo
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("agent-hotkeys-package-" + [guid]::NewGuid())
$stage = Join-Path $tempRoot $repoName
$tempParent = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd(
    [System.IO.Path]::DirectorySeparatorChar
) + [System.IO.Path]::DirectorySeparatorChar
$tempRoot = [System.IO.Path]::GetFullPath($tempRoot)
if (-not $tempRoot.StartsWith($tempParent, [System.StringComparison]::OrdinalIgnoreCase) -or
    [System.IO.Path]::GetFileName($tempRoot) -notmatch '^agent-hotkeys-package-[0-9a-f-]{36}$') {
    throw 'Refusing to use a source-package staging path outside the task temporary directory.'
}

try {
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    $sourceManifestPath = Join-Path $repo 'SOURCE_MANIFEST.json'
    $sourceManifest = Get-Content -LiteralPath $sourceManifestPath -Raw | ConvertFrom-Json

    foreach ($entry in $sourceManifest.files) {
        $sourcePath = Join-Path $repo $entry.path
        if (-not (Test-Path -LiteralPath $sourcePath -PathType Leaf)) {
            throw "Source manifest entry is missing: $($entry.path)"
        }

        $actualHash = (Get-FileHash -LiteralPath $sourcePath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actualHash -ne $entry.sha256) {
            throw "Source manifest hash mismatch: $($entry.path)"
        }

        $stagedPath = Join-Path $stage $entry.path
        New-Item -ItemType Directory -Path (Split-Path -Parent $stagedPath) -Force | Out-Null
        Copy-Item -LiteralPath $sourcePath -Destination $stagedPath -Force
    }

    Copy-Item -LiteralPath $sourceManifestPath -Destination (Join-Path $stage 'SOURCE_MANIFEST.json') -Force

    $destinationPath = [System.IO.Path]::GetFullPath($Destination)
    New-Item -ItemType Directory -Path (Split-Path -Parent $destinationPath) -Force | Out-Null
    if (Test-Path $destinationPath) {
        Remove-Item -LiteralPath $destinationPath -Force
    }

    Compress-Archive -Path $stage -DestinationPath $destinationPath -CompressionLevel Optimal
    $hash = Get-FileHash -Path $destinationPath -Algorithm SHA256
    "$($hash.Hash.ToLowerInvariant())  $([System.IO.Path]::GetFileName($destinationPath))" |
        Set-Content -Path "$destinationPath.sha256" -Encoding utf8

    Write-Host "Created $destinationPath" -ForegroundColor Green
    Write-Host "SHA-256: $($hash.Hash.ToLowerInvariant())"
}
finally {
    if (Test-Path $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
