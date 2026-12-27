# NW-ScriptId: ps-20261007-agent-hotkeys-native-acceptance
# NW-Revision: 0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$HarnessPath,
    [Parameter(Mandatory)][string]$TargetPath,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$ExpectedHarnessHead,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$ExpectedTargetHead,
    [Parameter(Mandatory)][string]$ToolkitRepoPath,
    [Parameter(Mandatory)][string]$AcceptedModulePath,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$ReviewedGuidanceRevision
)

$ErrorActionPreference = 'Stop'

# The invoking Codex stage must independently verify ReviewedGuidanceRevision
# against live GitHub, including COMMANDS.md and CHAT-HANDOFF.md.
$bootstrap = Join-Path $ToolkitRepoPath 'tools/Import-NwVerifiedToolkit.ps1'
$toolkit = & $bootstrap -ModulePath $AcceptedModulePath -SnapshotRoot $env:TEMP -GuidanceRevision $ReviewedGuidanceRevision -ObservedGuidanceRevision $ReviewedGuidanceRevision -RuntimeCompatible -RequiredCapability @{
    'Get-NwRepoState' = @('Path')
    'Assert-NwRepoState' = @('Path', 'ExpectedHead', 'RequireClean', 'ThrowOnFailure')
    'Get-NwOwnedProcess' = @('ProcessId', 'Port', 'CommandLineToken')
    'Stop-NwOwnedProcess' = @('InputObject', 'CommandLineToken', 'VerifyNoMatch')
    'Test-NwToolchain' = @('Name', 'ResolveOnly')
    'Read-NwJson' = @('Path', 'RequiredProperty')
    'Invoke-NwCli' = @('FilePath', 'ArgumentList', 'WorkingDirectory', 'TimeoutSeconds')
} -ErrorAction Stop

Assert-NwRepoState -Path $HarnessPath -RequireRepository -RequireClean -ExpectedBranch 'test/native-acceptance-harness' -ExpectedHead $ExpectedHarnessHead -ForbidDetachedHead -ForbidConflicts -ThrowOnFailure | Out-Null
Assert-NwRepoState -Path $TargetPath -RequireRepository -RequireClean -ExpectedHead $ExpectedTargetHead -ForbidConflicts -ThrowOnFailure | Out-Null

$harness = Get-NwRepoState -Path $HarnessPath
$target = Get-NwRepoState -Path $TargetPath
if ($harness.RepositoryPath -eq $target.RepositoryPath) {
    throw 'Harness and target must be separate, explicit worktrees.'
}

$node = @(Test-NwToolchain -Name Node -ResolveOnly)[0]
if (-not $node.Available) { throw 'Node executable is unavailable.' }
$corepack = (Get-Command corepack -ErrorAction Stop | Select-Object -First 1).Source
$pwsh = (Get-Command pwsh -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source

$selftest = Invoke-NwCli -FilePath $node.Path -ArgumentList @('tests/native-acceptance/selftest.mjs') -WorkingDirectory $HarnessPath -TimeoutSeconds 30 -ThrowOnFailure -Confirm:$false
$prepare = Invoke-NwCli -FilePath $node.Path -ArgumentList @('tests/native-acceptance/prepare.mjs', '--repo', $TargetPath, '--target-sha', $ExpectedTargetHead) -WorkingDirectory $HarnessPath -TimeoutSeconds 30 -ThrowOnFailure -Confirm:$false
try {
    $preparation = $prepare.StandardOutput | ConvertFrom-Json -ErrorAction Stop
} catch {
    throw 'prepare.mjs did not produce its expected JSON result.'
}
$ContextPath = [string]$preparation.contextPath
$context = @(Read-NwJson -Path $ContextPath -RequiredProperty @('runId','targetSha','receiptPath','fixtureRoot','embeddedPort','identifier','dataDirectory','tauriConfigPath','processCensusPath','hostFinalizationPath'))[0].Data
if ($context.targetSha -ne $ExpectedTargetHead) { throw 'Prepared target identity differs from expected SHA.' }

$RunId = [string]$context.runId
$EmbeddedPort = [int]$context.embeddedPort
$ReceiptPath = [string]$context.receiptPath
$FinalizationPath = [string]$context.hostFinalizationPath
$FixtureRoot = [string]$context.fixtureRoot
$AppDataPath = [string]$context.dataDirectory
$TauriConfig = [string]$context.tauriConfigPath
$AppBinary = Join-Path $TargetPath 'src-tauri\target\debug\agent-hotkeys.exe'
$EvidenceDir = Split-Path -Parent $ContextPath

# A preexisting listener belongs to an unknown owner. Never reuse or terminate it.
foreach ($port in @(1420, $EmbeddedPort)) {
    if (@(Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue).Count -gt 0) {
        throw "Port $port was already occupied before native acceptance; preserved all state."
    }
}

$originalVite = $env:VITE_AGENT_HOTKEYS_ACCEPTANCE
$env:VITE_AGENT_HOTKEYS_ACCEPTANCE = '1'
try {
    $build = Invoke-NwCli -FilePath $corepack -ArgumentList @('pnpm','exec','tauri','build','--debug','--no-bundle','--config',$TauriConfig,'--features','native-acceptance') -WorkingDirectory $TargetPath -TimeoutSeconds 1800 -ThrowOnFailure -Confirm:$false
} finally {
    if ($null -eq $originalVite) { Remove-Item Env:VITE_AGENT_HOTKEYS_ACCEPTANCE -ErrorAction SilentlyContinue }
    else { $env:VITE_AGENT_HOTKEYS_ACCEPTANCE = $originalVite }
}
if (-not (Test-Path -LiteralPath $AppBinary -PathType Leaf)) {
    throw "Acceptance binary was not built at the explicit expected path: $AppBinary"
}
$binaryDigest = (Get-FileHash -LiteralPath $AppBinary -Algorithm SHA256).Hash
[ordered]@{
    targetSha = $ExpectedTargetHead
    harnessSha = $ExpectedHarnessHead
    binaryPath = $AppBinary
    binarySha256 = $binaryDigest
    tauriConfig = $TauriConfig
} | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $EvidenceDir 'built-target.json') -Encoding utf8

$sentinelToken = 'nw-unrelated-' + [guid]::NewGuid().ToString('N')
$sentinel = Start-Process -FilePath $pwsh -ArgumentList @('-NoProfile','-Command',("Start-Sleep -Seconds 1800 # " + $sentinelToken)) -PassThru -WindowStyle Hidden
$priorContext = $env:AGENT_HOTKEYS_ACCEPTANCE_CONTEXT
$priorBinary = $env:AGENT_HOTKEYS_APP_BINARY
$env:AGENT_HOTKEYS_ACCEPTANCE_CONTEXT = $ContextPath
$env:AGENT_HOTKEYS_APP_BINARY = $AppBinary

$firstFailure = $null
$result = $null
try {
    Start-Sleep -Milliseconds 250
    $sentinelProof = @(Get-NwOwnedProcess -ProcessId $sentinel.Id -CommandLineToken $sentinelToken)
    if ($sentinelProof.Count -ne 1 -or -not $sentinelProof[0].OwnershipVerified) {
        throw 'Unrelated-process survival sentinel could not be ownership-verified.'
    }

    # This command actually drives the isolated native WebView and real Windows hotkeys.
    # Retain logs outside source. Do not retry an unchanged failing scenario.
    $wdio = Invoke-NwCli -FilePath $corepack -ArgumentList @('pnpm','accept:native') -WorkingDirectory $HarnessPath -TimeoutSeconds 900 -Confirm:$false
    Set-Content -LiteralPath (Join-Path $EvidenceDir 'wdio-stdout.log') -Value $wdio.StandardOutput -Encoding utf8
    Set-Content -LiteralPath (Join-Path $EvidenceDir 'wdio-stderr.log') -Value $wdio.StandardError -Encoding utf8
    if (-not $wdio.Succeeded) {
        throw "Native WebDriver returned exit code $($wdio.ExitCode). Original logs and fixture retained."
    }

    $receipt = @(Read-NwJson -Path $ReceiptPath -RequiredProperty 'journeys')[0].Data
    foreach ($required in @('registration_approval','direct_global_shortcut','palette_global_shortcut','confirmation_lifecycle','stale_confirmation','tray_reopen')) {
        if ($receipt.journeys.$required.result -ne 'PASS') {
            throw "Required native journey $required did not record PASS."
        }
        if (@($receipt.journeys.$required.attempts | Where-Object { $_.result -eq 'FAIL' -or $_.result -eq 'BLOCKED' }).Count -gt 0) {
            throw "Required journey $required has a previous failed/blocked attempt; a later PASS cannot erase that history."
        }
    }
    if ($receipt.journeys.graceful_exit.quitRequested -ne $true) {
        throw 'Native UI did not request the production tray Quit path.'
    }

    $census = @(Read-NwJson -Path ([string]$context.processCensusPath) -RequiredProperty @('rootProcessId','processes'))[0].Data
    $ownedBeforeClose = @($census.processes)
    if ($ownedBeforeClose.Count -lt 1) { throw 'Pre-close process census has no owned root.' }

    # Wait boundedly for the exact observed native process tree to leave.
    $until = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $surviving = @(
            foreach ($prior in $ownedBeforeClose) {
                $live = @(Get-CimInstance Win32_Process -Filter ("ProcessId = " + [int]$prior.processId) -ErrorAction Stop)
                if ($live.Count -eq 1) {
                    $actualStart = ([datetime]$live[0].CreationDate).ToUniversalTime()
                    $knownStart = [datetime]$prior.createdUtc
                    if ([math]::Abs(($actualStart - $knownStart).TotalSeconds) -le 1) { $prior }
                }
            }
        )
        if ($surviving.Count -gt 0) { Start-Sleep -Milliseconds 250 }
    } while ($surviving.Count -gt 0 -and [DateTime]::UtcNow -lt $until)

    $tokenMatches = @(Get-NwOwnedProcess -CommandLineToken $RunId)
    $webviewMatches = @(Get-NwOwnedProcess -CommandLineToken ([string]$context.identifier) | Where-Object { $_.Name -ieq 'msedgewebview2.exe' })
    $embeddedListener = @(Get-NetTCPConnection -State Listen -LocalPort $EmbeddedPort -ErrorAction SilentlyContinue)
    $viteListener = @(Get-NetTCPConnection -State Listen -LocalPort 1420 -ErrorAction SilentlyContinue)
    $liveExactBinary = @(
        Get-CimInstance Win32_Process -ErrorAction Stop |
            Where-Object { $_.ExecutablePath -and $_.ExecutablePath -ieq $AppBinary }
    )

    $recordedChildrenAlive = @()
    $runsPath = [string]$context.runsPath
    if (Test-Path -LiteralPath $runsPath -PathType Leaf) {
        $runRecords = @(Get-Content -LiteralPath $runsPath -Encoding utf8 | Where-Object { $_.Trim() } | ForEach-Object { $_ | ConvertFrom-Json -ErrorAction Stop })
        foreach ($record in $runRecords) {
            if (-not $record.pid) { continue }
            $pidNumber = [int]$record.pid
            $live = @(Get-CimInstance Win32_Process -Filter ("ProcessId = " + $pidNumber) -ErrorAction Stop)
            if ($live.Count -eq 1) {
                $created = ([datetime]$live[0].CreationDate).ToUniversalTime()
                $started = ([datetime]$record.started_at).ToUniversalTime()
                $ended = if ($record.ended_at) { ([datetime]$record.ended_at).ToUniversalTime() } else { [DateTime]::UtcNow }
                if ($created -ge $started.AddSeconds(-2) -and $created -le $ended.AddSeconds(2)) {
                    $recordedChildrenAlive += $pidNumber
                }
            }
        }
    }

    $sentinelAlive = @(Get-NwOwnedProcess -ProcessId $sentinel.Id -CommandLineToken $sentinelToken)
    $unrelatedSurvived = ($sentinelAlive.Count -eq 1 -and $sentinelAlive[0].OwnershipVerified)

    $zero = ($surviving.Count -eq 0 -and $tokenMatches.Count -eq 0 -and $webviewMatches.Count -eq 0 -and $embeddedListener.Count -eq 0 -and $viteListener.Count -eq 0 -and $liveExactBinary.Count -eq 0 -and $recordedChildrenAlive.Count -eq 0)
    $fixtureRemoved = $false
    $dataRemoved = $false
    if ($zero -and $unrelatedSurvived) {
        $targetRoot = [IO.Path]::GetFullPath($TargetPath).TrimEnd('\')
        $fixtureFull = [IO.Path]::GetFullPath($FixtureRoot)
        if (-not $fixtureFull.StartsWith(($targetRoot + '\smoke-artifacts\native-acceptance-'), [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Fixture path escaped the exact target smoke-artifacts prefix.'
        }
        $expectedDataPath = [IO.Path]::GetFullPath((Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) ([string]$context.identifier)))
        if (-not [IO.Path]::GetFullPath($AppDataPath).Equals($expectedDataPath, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Application data path was not the isolated identifier.'
        }
        foreach ($root in @($FixtureRoot, $AppDataPath)) {
            if (Test-Path -LiteralPath $root) {
                $item = Get-Item -LiteralPath $root -Force
                if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
                    throw "Refusing cleanup of a reparse point: $root"
                }
                if (@(Get-ChildItem -LiteralPath $root -Recurse -Force -ErrorAction Stop | Where-Object { ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 }).Count -gt 0) {
                    throw "Refusing cleanup containing a reparse point: $root"
                }
                Remove-Item -LiteralPath $root -Recurse -Force
            }
        }
        $fixtureRemoved = -not (Test-Path -LiteralPath $FixtureRoot)
        $dataRemoved = -not (Test-Path -LiteralPath $AppDataPath)
    }

    [ordered]@{
        schemaVersion = 1
        runId = $RunId
        targetSha = $ExpectedTargetHead
        embeddedPort = $EmbeddedPort
        normalQuitRequested = $true
        agentHotkeysProcesses = @($liveExactBinary).Count
        ownedWebView2Processes = @($webviewMatches).Count
        fixtureOrServiceProcesses = @($tokenMatches | Where-Object { $_.Name -ieq 'pwsh.exe' }).Count
        acceptanceDevelopmentProcesses = @($tokenMatches).Count
        developmentListeners = @($embeddedListener + $viteListener).Count
        port1420Listeners = @($viteListener).Count
        embeddedWebDriverListeners = @($embeddedListener).Count
        censusedOwnedProcessesAlive = @($surviving).Count
        recordedActionChildrenAlive = @($recordedChildrenAlive | Select-Object -Unique).Count
        unrelatedSentinelSurvived = $unrelatedSurvived
        fixtureRemoved = $fixtureRemoved
        applicationDataRemoved = $dataRemoved
    } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $FinalizationPath -Encoding utf8

    if (-not $zero -or -not $unrelatedSurvived) {
        throw 'Owned process/listener finalization failed; fixture and data preserved for review.'
    }
    $final = Invoke-NwCli -FilePath $node.Path -ArgumentList @('tests/native-acceptance/finalize.mjs', $FinalizationPath) -WorkingDirectory $HarnessPath -TimeoutSeconds 30 -ThrowOnFailure -Confirm:$false
    $result = [pscustomobject]@{
        Result = 'PASS'
        RunId = $RunId
        HarnessSha = $ExpectedHarnessHead
        TargetSha = $ExpectedTargetHead
        AppBinarySha256 = $binaryDigest
        ReceiptPath = $ReceiptPath
        HostFinalizationPath = $FinalizationPath
    }
} catch {
    $firstFailure = $_.Exception
} finally {
    if ($null -eq $priorContext) { Remove-Item Env:AGENT_HOTKEYS_ACCEPTANCE_CONTEXT -ErrorAction SilentlyContinue }
    else { $env:AGENT_HOTKEYS_ACCEPTANCE_CONTEXT = $priorContext }
    if ($null -eq $priorBinary) { Remove-Item Env:AGENT_HOTKEYS_APP_BINARY -ErrorAction SilentlyContinue }
    else { $env:AGENT_HOTKEYS_APP_BINARY = $priorBinary }

    $sentinelOwned = @(Get-NwOwnedProcess -ProcessId $sentinel.Id -CommandLineToken $sentinelToken)
    if ($sentinelOwned.Count -eq 1 -and $sentinelOwned[0].OwnershipVerified) {
        try {
            $sentinelOwned | Stop-NwOwnedProcess -CommandLineToken $sentinelToken -VerifyNoMatch -Confirm:$false | Out-Null
        } catch {
            if (-not $firstFailure) { $firstFailure = $_.Exception }
        }
    }
}
if ($firstFailure) { throw $firstFailure }
$result | Format-List
