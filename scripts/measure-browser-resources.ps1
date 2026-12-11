param(
    [Parameter(Mandatory = $true)][int]$RootProcessId,
    [string]$ExpectedProcessName,
    [ValidateRange(0, 3600)][int]$Seconds = 30,
    [ValidateRange(1, 60)][int]$IntervalSeconds = 5,
    [ValidatePattern('^[a-zA-Z0-9-]+$')][string]$Label = 'sample',
    [string]$OutputDir
)
$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $OutputDir) {
    $OutputDir = Join-Path $repo ('target\performance-resources\' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + $Label)
}
New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

$rootProcess = Get-Process -Id $RootProcessId -ErrorAction Stop
try {
    if ($ExpectedProcessName -and $rootProcess.ProcessName -ne $ExpectedProcessName) {
        throw "Root process is '$($rootProcess.ProcessName)', expected '$ExpectedProcessName'."
    }
} finally {
    $rootProcess.Dispose()
}

$nativeSource = @'
using System;
using System.Runtime.InteropServices;

namespace ZephiumPerf {
    [StructLayout(LayoutKind.Sequential, Pack = 8)]
    public struct ProcessMemoryCountersEx2 {
        public uint Cb;
        public uint PageFaultCount;
        public ulong PeakWorkingSetSize;
        public ulong WorkingSetSize;
        public ulong QuotaPeakPagedPoolUsage;
        public ulong QuotaPagedPoolUsage;
        public ulong QuotaPeakNonPagedPoolUsage;
        public ulong QuotaNonPagedPoolUsage;
        public ulong PagefileUsage;
        public ulong PeakPagefileUsage;
        public ulong PrivateUsage;
        public ulong PrivateWorkingSetSize;
        public ulong SharedCommitUsage;
    }

    public static class NativeProcessMemory {
        const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
        const uint PROCESS_VM_READ = 0x0010;

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr OpenProcess(uint access, bool inheritHandle, int processId);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool CloseHandle(IntPtr handle);

        [DllImport("psapi.dll", SetLastError = true)]
        static extern bool GetProcessMemoryInfo(IntPtr process, ref ProcessMemoryCountersEx2 counters, uint size);

        public static bool TryGet(int processId, out ProcessMemoryCountersEx2 counters) {
            counters = new ProcessMemoryCountersEx2();
            counters.Cb = (uint)Marshal.SizeOf(typeof(ProcessMemoryCountersEx2));
            IntPtr handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, processId);
            if (handle == IntPtr.Zero) return false;
            try {
                return GetProcessMemoryInfo(handle, ref counters, counters.Cb);
            } finally {
                CloseHandle(handle);
            }
        }
    }
}
'@
Add-Type -TypeDefinition $nativeSource -ErrorAction Stop

function ConvertTo-FileTimeTicks($value) {
    if ($null -eq $value) { return $null }
    $date = [datetime]$value
    if ($date.Kind -eq [DateTimeKind]::Unspecified) { $date = [DateTime]::SpecifyKind($date, [DateTimeKind]::Local) }
    return $date.ToFileTimeUtc()
}

function Get-TreeSnapshot {
    $inventory = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate, Name, ExecutablePath)
    $byId = @{}
    foreach ($entry in $inventory) {
        $creation = ConvertTo-FileTimeTicks $entry.CreationDate
        $byId[[int]$entry.ProcessId] = [pscustomobject]@{
            ProcessId = [int]$entry.ProcessId
            ParentProcessId = [int]$entry.ParentProcessId
            CreationFileTime = $creation
            Name = $entry.Name
            ExecutablePath = $entry.ExecutablePath
        }
    }
    if (-not $byId.ContainsKey($RootProcessId)) { throw "Root process $RootProcessId is no longer present." }
    $seen = [Collections.Generic.HashSet[string]]::new()
    $ordered = [Collections.Generic.List[object]]::new()
    $queue = [Collections.Generic.Queue[int]]::new()
    $queue.Enqueue($RootProcessId)
    while ($queue.Count) {
        $processId = $queue.Dequeue()
        $entry = $byId[$processId]
        if ($null -eq $entry) { continue }
        $identity = "$processId/$($entry.CreationFileTime)"
        if (-not $seen.Add($identity)) { continue }
        $ordered.Add($entry)
        foreach ($child in $inventory) {
            if ([int]$child.ParentProcessId -ne $processId) { continue }
            $childEntry = $byId[[int]$child.ProcessId]
            # A real child cannot predate its current parent. This prevents a
            # reused parent PID from adopting an unrelated older tree.
            if ($null -ne $entry.CreationFileTime -and $null -ne $childEntry.CreationFileTime -and
                $childEntry.CreationFileTime -lt $entry.CreationFileTime) { continue }
            $queue.Enqueue([int]$child.ProcessId)
        }
    }
    return @($ordered)
}

function Get-ProcessMetrics($snapshot, [ref]$cpuByIdentity) {
    $details = [Collections.Generic.List[object]]::new()
    foreach ($entry in $snapshot) {
        $process = Get-Process -Id $entry.ProcessId -ErrorAction SilentlyContinue
        if ($null -eq $process) { continue }
        try {
            $identity = "$($entry.ProcessId)/$($entry.CreationFileTime)"
            $privateWorkingSet = $null
            $privateBytes = $null
            $workingSet = $null
            $counters = New-Object ZephiumPerf.ProcessMemoryCountersEx2
            if ([ZephiumPerf.NativeProcessMemory]::TryGet($entry.ProcessId, [ref]$counters)) {
                $privateBytes = [long]$counters.PrivateUsage
                $privateWorkingSet = [long]$counters.PrivateWorkingSetSize
                $workingSet = [long]$counters.WorkingSetSize
            } else {
                $privateBytes = $process.PrivateMemorySize64
                $workingSet = $process.WorkingSet64
            }
            $cpuSeconds = $process.TotalProcessorTime.TotalSeconds
            $details.Add([pscustomobject]@{
                identity = $identity
                processId = $entry.ProcessId
                parentProcessId = $entry.ParentProcessId
                creationFileTime = $entry.CreationFileTime
                processName = $entry.Name
                executablePath = $entry.ExecutablePath
                privateWorkingSetBytes = $privateWorkingSet
                privateBytes = $privateBytes
                workingSetBytes = $workingSet
                cpuSeconds = $cpuSeconds
            })
            $cpuByIdentity.Value[$identity] = $cpuSeconds
        } catch {
            # A process can exit between inventory and metric reads. The next
            # snapshot is the authoritative inventory; do not fabricate 0.
        } finally {
            $process.Dispose()
        }
    }
    return @($details.ToArray())
}

function Get-StatValues($values) {
    $clean = @($values | Where-Object { $null -ne $_ } | ForEach-Object { [double]$_ })
    if (-not $clean.Count) {
        return [pscustomobject]@{ count = 0; mean = $null; median = $null; max = $null; last = $null }
    }
    $sorted = @($clean | Sort-Object)
    $middle = [int][Math]::Floor($sorted.Count / 2)
    $median = if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
    return [pscustomobject]@{
        count = $clean.Count
        mean = [Math]::Round(($clean | Measure-Object -Average).Average, 3)
        median = [Math]::Round($median, 3)
        max = [Math]::Round($sorted[-1], 3)
        last = [Math]::Round($clean[-1], 3)
    }
}

$samplesPath = Join-Path $OutputDir 'samples.csv'
$detailsPath = Join-Path $OutputDir 'processes.jsonl'
$previousCpu = @{}
$firstCpu = @{}
$aggregates = [Collections.Generic.List[object]]::new()
$clock = [Diagnostics.Stopwatch]::StartNew()
$logical = [Environment]::ProcessorCount

while ($true) {
    $snapshot = Get-TreeSnapshot
    $currentCpu = @{}
    $details = Get-ProcessMetrics $snapshot ([ref]$currentCpu)
    $elapsed = $clock.Elapsed.TotalSeconds
    $cpuDelta = 0.0
    $cpuMatched = 0
    foreach ($detail in $details) {
        if ($previousCpu.ContainsKey($detail.identity)) {
            $cpuDelta += [Math]::Max([double]0, [double]($detail.cpuSeconds - $previousCpu[$detail.identity]))
            $cpuMatched++
        }
        if (-not $firstCpu.ContainsKey($detail.identity)) { $firstCpu[$detail.identity] = $detail.cpuSeconds }
    }
    $sampleIntervalSeconds = $null
    # CPU is only reported for a non-first sample. Wall-clock gaps caused by
    # CIM inventory are included in elapsed time between completed samples.
    $previousElapsed = if ($aggregates.Count) { $aggregates[$aggregates.Count - 1].elapsedSeconds } else { $null }
    if ($null -ne $previousElapsed) { $sampleIntervalSeconds = $elapsed - $previousElapsed }
    $cpuOneCore = if ($sampleIntervalSeconds -gt 0 -and $cpuMatched -gt 0) { 100 * $cpuDelta / $sampleIntervalSeconds } else { $null }
    $cpuMachine = if ($null -ne $cpuOneCore) { $cpuOneCore / $logical } else { $null }

    $stamp = [DateTime]::UtcNow.ToString('o')
    $detailLines = foreach ($detail in $details) {
        [pscustomobject]@{
            timestampUtc = $stamp
            elapsedSeconds = [Math]::Round($elapsed, 3)
            label = $Label
            rootProcessId = $RootProcessId
            identity = $detail.identity
            processId = $detail.processId
            parentProcessId = $detail.parentProcessId
            creationFileTime = $detail.creationFileTime
            processName = $detail.processName
            executablePath = $detail.executablePath
            privateWorkingSetBytes = $detail.privateWorkingSetBytes
            privateBytes = $detail.privateBytes
            workingSetBytes = $detail.workingSetBytes
            cpuSecondsCumulative = $detail.cpuSeconds
        } | ConvertTo-Json -Compress
    }
    $detailLines | Add-Content -LiteralPath $detailsPath -Encoding UTF8

    $sumPws = ($details | Where-Object { $null -ne $_.privateWorkingSetBytes } | Measure-Object -Property privateWorkingSetBytes -Sum).Sum
    $sumPrivate = ($details | Measure-Object -Property privateBytes -Sum).Sum
    $sumWorkingSet = ($details | Measure-Object -Property workingSetBytes -Sum).Sum
    if ($null -eq $sumPws) { $sumPws = 0 }
    if ($null -eq $sumPrivate) { $sumPrivate = 0 }
    if ($null -eq $sumWorkingSet) { $sumWorkingSet = 0 }
    $missingPws = @($details | Where-Object { $null -eq $_.privateWorkingSetBytes }).Count
    $row = [pscustomobject]@{
        timestampUtc = $stamp
        elapsedSeconds = [Math]::Round($elapsed, 3)
        label = $Label
        rootProcessId = $RootProcessId
        logicalProcessors = $logical
        processCount = $details.Count
        privateWorkingSetMiB = [Math]::Round($sumPws / 1MB, 3)
        privateBytesMiB = [Math]::Round($sumPrivate / 1MB, 3)
        workingSetMiB = [Math]::Round($sumWorkingSet / 1MB, 3)
        cpuOneCorePercent = if ($null -eq $cpuOneCore) { $null } else { [Math]::Round($cpuOneCore, 3) }
        cpuMachinePercent = if ($null -eq $cpuMachine) { $null } else { [Math]::Round($cpuMachine, 3) }
        cpuMatchedProcesses = $cpuMatched
        missingPrivateWorkingSetCount = $missingPws
    }
    $aggregates.Add($row)
    $row | Export-Csv -LiteralPath $samplesPath -NoTypeInformation -Append
    $previousCpu = $currentCpu

    if ($Seconds -eq 0 -or $clock.Elapsed.TotalSeconds -ge $Seconds) { break }
    $sleepFor = [Math]::Min($IntervalSeconds, $Seconds - $clock.Elapsed.TotalSeconds)
    if ($sleepFor -gt 0) { Start-Sleep -Seconds $sleepFor }
}

$summary = [pscustomobject]@{
    label = $Label
    rootProcessId = $RootProcessId
    logicalProcessors = $logical
    measuredSeconds = [Math]::Round($clock.Elapsed.TotalSeconds, 3)
    sampleCount = $aggregates.Count
    processCount = Get-StatValues $aggregates.processCount
    privateWorkingSetMiB = Get-StatValues $aggregates.privateWorkingSetMiB
    privateBytesMiB = Get-StatValues $aggregates.privateBytesMiB
    workingSetMiB = Get-StatValues $aggregates.workingSetMiB
    cpuOneCorePercent = Get-StatValues $aggregates.cpuOneCorePercent
    cpuMachinePercent = Get-StatValues $aggregates.cpuMachinePercent
    identityKey = 'PID/CreationFileTimeUtc'
    notes = @(
        'Private Working Set and Private Bytes are summed over deduplicated process identities in the root tree.',
        'Working Set is reported only for comparison and double-counts shared pages.',
        'CPU excludes processes born or exited between samples; short-lived process CPU is a lower bound.'
    )
}
$summary | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $OutputDir 'summary.json') -Encoding UTF8
Write-Output $OutputDir
