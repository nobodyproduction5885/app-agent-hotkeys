[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $repo 'SOURCE_MANIFEST.json'
$excludedDirectories = @(
    '.git',
    '.local-tools',
    '.pnpm-store',
    '.turbo',
    '.vite',
    'coverage',
    'dist',
    'LocalCache',
    'node_modules',
    'screenshots',
    'target'
)
$excludedRelativePrefixes = @(
    'fixtures/smoke-project/artifacts/',
    'src-tauri/gen/'
)
$excludedFileNames = @(
    '.agent-hotkeys.local.yaml',
    'runs.jsonl',
    'state.json'
)
$excludedFilePatterns = @(
    '*.log',
    '*.msi',
    '*.reg',
    '*-setup.exe',
    '*-source.zip',
    '*-source.zip.sha256',
    'host-audit*.json'
)

$files = Get-ChildItem -LiteralPath $repo -Recurse -Force -File | ForEach-Object {
    $file = $_
    $relative = [System.IO.Path]::GetRelativePath($repo, $_.FullName).Replace('\', '/')
    $segments = $relative.Split('/')
    if ($relative -eq 'SOURCE_MANIFEST.json' -or
        $excludedFileNames -contains $file.Name -or
        @($excludedFilePatterns | Where-Object { $file.Name -like $_ }).Count -gt 0 -or
        @($excludedRelativePrefixes | Where-Object { $relative.StartsWith($_, [System.StringComparison]::OrdinalIgnoreCase) }).Count -gt 0 -or
        @($segments | Where-Object { $excludedDirectories -contains $_ }).Count -gt 0) {
        return
    }

    [pscustomobject][ordered]@{
        path = $relative
        bytes = $_.Length
        sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
} | Sort-Object { $_.path }

$manifest = [ordered]@{
    product = 'Agent Hotkeys'
    source_version = '0.1.2'
    generated_at = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    file_count = @($files).Count
    total_bytes = [long](($files | Measure-Object -Property bytes -Sum).Sum)
    files = @($files)
}

$manifestJson = ($manifest | ConvertTo-Json -Depth 5).Replace("`r`n", "`n") + "`n"
Set-Content -LiteralPath $manifestPath -Value $manifestJson -Encoding utf8 -NoNewline
Write-Host "Regenerated $manifestPath with $($manifest.file_count) files."
