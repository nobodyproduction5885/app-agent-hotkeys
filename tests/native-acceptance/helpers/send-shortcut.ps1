# NW-ScriptId: ps-20261007-agent-hotkeys-send-shortcut
# NW-Revision: 0
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Ctrl+Alt+9', 'Ctrl+Alt+H', 'Alt+F4')]
    [string]$Shortcut,

    [Parameter()]
    [string]$FocusExecutable,

    [Parameter()]
    [string]$CensusPath
)

$ErrorActionPreference = 'Stop'

if (-not ('AgentHotkeysAcceptanceInput' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class AgentHotkeysAcceptanceInput
{
    [StructLayout(LayoutKind.Sequential)]
    private struct INPUT
    {
        public uint type;
        public InputUnion U;
    }

    [StructLayout(LayoutKind.Explicit)]
    private struct InputUnion
    {
        [FieldOffset(0)]
        public MOUSEINPUT mi;

        [FieldOffset(0)]
        public KEYBDINPUT ki;

        [FieldOffset(0)]
        public HARDWAREINPUT hi;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MOUSEINPUT
    {
        public int dx;
        public int dy;
        public uint mouseData;
        public uint dwFlags;
        public uint time;
        public UIntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct KEYBDINPUT
    {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint time;
        public UIntPtr dwExtraInfo;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [StructLayout(LayoutKind.Sequential)]
    private struct HARDWAREINPUT
    {
        public uint uMsg;
        public ushort wParamL;
        public ushort wParamH;
    }

    private const uint INPUT_KEYBOARD = 1;
    private const uint KEYEVENTF_KEYUP = 0x0002;

    public static void SendChord(ushort[] modifiers, ushort key)
    {
        var inputs = new INPUT[(modifiers.Length * 2) + 2];
        var index = 0;

        foreach (var modifier in modifiers)
        {
            inputs[index++] = Keyboard(modifier, false);
        }

        inputs[index++] = Keyboard(key, false);
        inputs[index++] = Keyboard(key, true);

        for (var i = modifiers.Length - 1; i >= 0; i--)
        {
            inputs[index++] = Keyboard(modifiers[i], true);
        }

        var sent = SendInput((uint)inputs.Length, inputs, Marshal.SizeOf<INPUT>());
        if (sent != (uint)inputs.Length)
        {
            throw new InvalidOperationException(
                "SendInput sent " + sent + " of " + inputs.Length + " keyboard events.");
        }
    }

    private static INPUT Keyboard(ushort vk, bool keyUp)
    {
        var input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.U.ki.wVk = vk;
        input.U.ki.dwFlags = keyUp ? KEYEVENTF_KEYUP : 0;
        return input;
    }
}
'@
}

if ($FocusExecutable) {
    $resolved = (Resolve-Path -LiteralPath $FocusExecutable -ErrorAction Stop).Path
    $matches = @(
        Get-CimInstance Win32_Process -ErrorAction Stop |
            Where-Object {
                $_.ExecutablePath -and
                $_.ExecutablePath -ieq $resolved
            }
    )

    if ($matches.Count -ne 1) {
        throw "Expected exactly one acceptance app process at '$resolved'; found $($matches.Count)."
    }

    $process = Get-Process -Id ([int]$matches[0].ProcessId) -ErrorAction Stop
    if ($process.MainWindowHandle -eq 0) {
        throw "Acceptance app has no foregroundable main-window handle."
    }

    [void][AgentHotkeysAcceptanceInput]::ShowWindow($process.MainWindowHandle, 9)
    if (-not [AgentHotkeysAcceptanceInput]::SetForegroundWindow($process.MainWindowHandle)) {
        throw "Could not focus the acceptance app before sending '$Shortcut'."
    }
    Start-Sleep -Milliseconds 150
}

if ($CensusPath) {
    if (-not $FocusExecutable) {
        throw 'A process census requires the exact FocusExecutable.'
    }

    $all = @(Get-CimInstance Win32_Process -ErrorAction Stop)
    $rootPid = [int]$matches[0].ProcessId
    $known = [Collections.Generic.HashSet[int]]::new()
    $pending = [Collections.Generic.Queue[int]]::new()
    $null = $known.Add($rootPid)
    $pending.Enqueue($rootPid)

    while ($pending.Count -gt 0) {
        $parentId = $pending.Dequeue()
        foreach ($child in @($all | Where-Object { [int]$_.ParentProcessId -eq $parentId })) {
            $childId = [int]$child.ProcessId
            if ($known.Add($childId)) {
                $pending.Enqueue($childId)
            }
        }
    }

    $records = @(
        $all |
            Where-Object { $known.Contains([int]$_.ProcessId) } |
            ForEach-Object {
                [pscustomobject]@{
                    processId = [int]$_.ProcessId
                    parentProcessId = [int]$_.ParentProcessId
                    name = [string]$_.Name
                    createdUtc = ([datetime]$_.CreationDate).ToUniversalTime().ToString('o')
                }
            }
    )

    if ($records.Count -eq 0 -or -not ($records.processId -contains $rootPid)) {
        throw 'Acceptance process tree census failed to capture the owned root.'
    }
    if (Test-Path -LiteralPath $CensusPath) {
        throw 'Refusing to overwrite an existing acceptance process census.'
    }
    $censusParent = Split-Path -Parent $CensusPath
    if (-not (Test-Path -LiteralPath $censusParent -PathType Container)) {
        throw "Acceptance census parent does not exist: $censusParent"
    }
    [ordered]@{
        schemaVersion = 1
        executable = $resolved
        rootProcessId = $rootPid
        capturedUtc = [DateTime]::UtcNow.ToString('o')
        processes = $records
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $CensusPath -Encoding utf8
}

$VK_CONTROL = [ushort]0x11
$VK_MENU = [ushort]0x12
$VK_9 = [ushort]0x39
$VK_H = [ushort]0x48
$VK_F4 = [ushort]0x73

switch ($Shortcut) {
    'Ctrl+Alt+9' {
        [AgentHotkeysAcceptanceInput]::SendChord(
            [ushort[]]@($VK_CONTROL, $VK_MENU),
            $VK_9
        )
    }
    'Ctrl+Alt+H' {
        [AgentHotkeysAcceptanceInput]::SendChord(
            [ushort[]]@($VK_CONTROL, $VK_MENU),
            $VK_H
        )
    }
    'Alt+F4' {
        [AgentHotkeysAcceptanceInput]::SendChord(
            [ushort[]]@($VK_MENU),
            $VK_F4
        )
    }
}
