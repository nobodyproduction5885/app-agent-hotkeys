[CmdletBinding()]
param(
    [switch]$SkipInstall,
    [switch]$SkipClippy
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

function Invoke-Step {
    param(
        [Parameter(Mandatory)] [string]$Name,
        [Parameter(Mandatory)] [scriptblock]$Command
    )

    Write-Host "`n==> $Name" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Name failed with exit code $LASTEXITCODE"
    }
}

Invoke-Step 'Smoke fixture artifact lifecycle' {
    & .\scripts\test-smoke-fixture.ps1
}

if (-not $SkipInstall) {
    Invoke-Step 'Install JavaScript dependencies' { corepack pnpm install --frozen-lockfile }
}

Invoke-Step 'TypeScript typecheck' { corepack pnpm typecheck }
Invoke-Step 'ESLint' { corepack pnpm lint }
Invoke-Step 'Vitest' { corepack pnpm test }
Invoke-Step 'Vite production build' { corepack pnpm build }
Invoke-Step 'Rust formatting' { cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check }
Invoke-Step 'Rust check' {
    cargo check --manifest-path .\src-tauri\Cargo.toml --all-targets --all-features --locked
}

if (-not $SkipClippy) {
    Invoke-Step 'Rust clippy' {
        cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets --all-features --locked -- -D warnings
    }
}

Invoke-Step 'Rust tests' {
    cargo test --manifest-path .\src-tauri\Cargo.toml --all-features --locked
}

Write-Host "`nAll configured verification steps passed." -ForegroundColor Green
