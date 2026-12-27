[CmdletBinding()]
param(
    [switch]$SkipVerify
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

if (-not $SkipVerify) {
    & "$PSScriptRoot\verify.ps1"
}

Write-Host "`n==> Building Windows installers" -ForegroundColor Cyan
& corepack pnpm tauri:build
if ($LASTEXITCODE -ne 0) {
    throw "Tauri build failed with exit code $LASTEXITCODE"
}

$bundle = Join-Path $repo 'src-tauri\target\release\bundle'
Write-Host "`nInstaller output: $bundle" -ForegroundColor Green
