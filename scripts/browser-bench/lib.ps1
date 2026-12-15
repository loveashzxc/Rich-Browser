# Shared by run.ps1 and self-check.ps1. Windows PowerShell 5.1.
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$BenchIdentity = 'app.richbrowser.benchmark'
$BenchProduct = 'Rich Browser Benchmark'
$BenchMeasure = Join-Path (Split-Path $PSScriptRoot) 'measure-browser-resources.ps1'
Add-Type -Path (Join-Path $PSScriptRoot 'Native.cs')

# --- Processes ---------------------------------------------------------------

function Get-ProcessTable {
    foreach ($entry in Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate, Name, ExecutablePath, CommandLine) {
        [pscustomobject]@{
            ProcessId = [int]$entry.ProcessId
            ParentProcessId = [int]$entry.ParentProcessId
            Created = if ($entry.CreationDate) { $entry.CreationDate.ToFileTimeUtc() } else { $null }
            Name = $entry.Name
            Path = $entry.ExecutablePath
            CommandLine = $entry.CommandLine
        }
    }
}

# WMI keeps microseconds of a creation time, the process itself ten times more.
function Test-SameMoment($a, $b) { $null -ne $a -and $null -ne $b -and [Math]::Abs([long]$a - [long]$b) -lt 20 }

# The process and what it started. A parent's number can be given to a newer
# process, so nothing older than its parent is taken for a child.
function Get-Tree([int]$RootId, [long]$RootCreated, $Table = (Get-ProcessTable)) {
    $root = $Table | Where-Object { $_.ProcessId -eq $RootId -and (Test-SameMoment $_.Created $RootCreated) }
    if (-not $root) { return }
    $children = $Table | Group-Object ParentProcessId -AsHashTable
    $seen = @{}
    $queue = New-Object Collections.Queue
    $queue.Enqueue(@($root)[0])
    while ($queue.Count) {
        $entry = $queue.Dequeue()
        if ($seen.ContainsKey($entry.ProcessId)) { continue }
        $seen[$entry.ProcessId] = $true
        $entry
        if (-not $children -or -not $children.ContainsKey($entry.ProcessId)) { continue }
        foreach ($child in $children[$entry.ProcessId]) {
            if ($null -ne $child.Created -and $child.Created -ge $entry.Created) { $queue.Enqueue($child) }
        }
    }
}

# Ends exactly the process that was recorded. The handle is taken first and the
# creation time read through it, so the number cannot change hands in between.
function Stop-Recorded([int]$ProcessId, [long]$Created) {
    $process = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    if (-not $process) { return 'gone' }
    try {
        [void]$process.Handle
        if (-not (Test-SameMoment $process.StartTime.ToFileTimeUtc() $Created)) { return 'foreign' }
        $process.Kill()
        [void]$process.WaitForExit(10000)
        return 'stopped'
    } catch {
        if ($process.HasExited) { return 'gone' }
        throw
    } finally { $process.Dispose() }
}

# Asks the window to close and ends what is still there afterwards. Says
# whether the program managed by itself.
function Close-Tree([int]$RootId, [long]$RootCreated, [int]$Seconds = 20) {
    $tree = @(Get-Tree $RootId $RootCreated)
    if (-not $tree.Count) { return $true }
    $table = $null
    if ([BrowserBench.Native]::Close($RootId)) {
        $until = (Get-Date).AddSeconds($Seconds)
        do {
            Start-Sleep -Milliseconds 500
            $table = @(Get-ProcessTable)
        } while (@(Select-Living $tree $table).Count -and (Get-Date) -lt $until)
    } else { $table = @(Get-ProcessTable) }
    $left = @(Select-Living $tree $table)
    if (-not $left.Count) { return $true }
    # With the helpers that came since the first look. The root goes first so
    # that it cannot start them again.
    $left = @(Get-Tree $RootId $RootCreated $table) + $left
    foreach ($entry in $left) { [void](Stop-Recorded $entry.ProcessId $entry.Created) }
    $false
}

function Select-Living($Recorded, $Table) {
    $now = @{}
    foreach ($entry in $Table) { $now[$entry.ProcessId] = $entry.Created }
    $Recorded | Where-Object { $now.ContainsKey($_.ProcessId) -and (Test-SameMoment $now[$_.ProcessId] $_.Created) }
}

# --- Numbers -----------------------------------------------------------------

function Get-Median($Values) {
    $sorted = @($Values | Where-Object { $null -ne $_ } | ForEach-Object { [double]$_ } | Sort-Object)
    if (-not $sorted.Count) { return $null }
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
}

# Fewer than `Least` readings are no result: the cell says so.
function Format-Spread($Values, [int]$Least = 3, [int]$Digits = 0) {
    $clean = @($Values | Where-Object { $null -ne $_ } | ForEach-Object { [double]$_ })
    if ($clean.Count -lt $Least) { return 'не измерено' }
    $range = $clean | Measure-Object -Minimum -Maximum
    $culture = [Globalization.CultureInfo]::InvariantCulture
    $text = { param($value) ([double]$value).ToString("F$Digits", $culture) }
    '{0} ({1}–{2})' -f (& $text (Get-Median $clean)), (& $text $range.Minimum), (& $text $range.Maximum)
}

# One reading of a process tree, taken by the repository's own sampler.
function Measure-Tree([int]$RootId, [string]$Folder, [int]$Seconds, [int]$Interval) {
    $said = & "$PSHOME\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $BenchMeasure -RootProcessId $RootId -Seconds $Seconds -IntervalSeconds $Interval -Label (Split-Path $Folder -Leaf) -OutputDir $Folder
    if ($LASTEXITCODE -ne 0) { throw "Замер процесса $RootId не получился: он закрылся? $said" }
    $summary = Read-Json (Join-Path $Folder 'summary.json')
    $unread = @(Import-Csv -LiteralPath (Join-Path $Folder 'samples.csv') | Where-Object { [int]$_.missingPrivateWorkingSetCount -gt 0 }).Count
    @{
        # A sum with a process missing from it is not a smaller sum.
        privateWorkingSetMiB = if ($unread) { $null } else { $summary.privateWorkingSetMiB.median }
        privateBytesMiB = $summary.privateBytesMiB.median
        processes = $summary.processCount.median
        # The mean: a tree at rest works in bursts, and a median hides them.
        cpuPercent = $summary.cpuOneCorePercent.mean
    }
}

# --- The report --------------------------------------------------------------

function Format-Report($Results, [int[]]$Steps, [int]$Starts, [int]$Repeats, [string[]]$Footprint) {
    $cell = { param($browser, $kind, $step, $field, $least, $digits)
        # A session that was cut short and done again counts once, the last time.
        $values = @($Results | Where-Object { $_.browser -eq $browser -and $_.kind -eq $kind -and $_.step -eq $step } |
                Group-Object repeat | ForEach-Object { $_.Group[-1].$field })
        Format-Spread $values $least $digits }
    $row = { param($title, $kind, $step, $field, $least, $digits)
        "| $title | $(& $cell 'rich' $kind $step $field $least $digits) | $(& $cell 'comet' $kind $step $field $least $digits) |" }
    '# Rich Browser и Comet: замеры'
    ''
    'В ячейке медиана, в скобках наименьшее и наибольшее значение.'
    ''
    '| Старт, мс | Rich Browser | Comet |'
    '|---|---|---|'
    & $row 'Холодный, окно видно' 'cold' 'start' 'shownMs' $Starts 0
    & $row 'Холодный, окно готово' 'cold' 'start' 'readyMs' $Starts 0
    & $row 'Тёплый, окно видно' 'warm' 'start' 'shownMs' $Starts 0
    & $row 'Тёплый, окно готово' 'warm' 'start' 'readyMs' $Starts 0
    foreach ($metric in @(
            @('privateWorkingSetMiB', 'Private Working Set, МиБ', 0), @('privateBytesMiB', 'Private Bytes, МиБ', 0),
            @('cpuPercent', 'CPU, % одного ядра', 1), @('processes', 'Процессы', 0))) {
        ''
        "| $($metric[1]) | Rich Browser | Comet |"
        '|---|---|---|'
        & $row 'Пустая вкладка' 'tabs' '0' $metric[0] $Repeats $metric[2]
        foreach ($step in $Steps) { & $row "Вкладок: $step" 'tabs' "$step" $metric[0] $Repeats $metric[2] }
        & $row '30 вкладок, 10 минут простоя' 'idle' '30' $metric[0] $Repeats $metric[2]
        & $row 'Закрытие: до открытия 30 вкладок' 'closing' 'empty' $metric[0] $Repeats $metric[2]
        & $row 'Закрытие: 30 вкладок открыты' 'closing' 'before' $metric[0] $Repeats $metric[2]
        & $row 'Закрытие: через 90 секунд' 'closing' 'after' $metric[0] $Repeats $metric[2]
    }
    ''
    '## Оговорки'
    ''
    $sizes = @($Results | Where-Object { $_.PSObject.Properties['window'] -and $_.window } | ForEach-Object { "$($_.browser) $($_.window)" } | Sort-Object -Unique)
    "- Размеры окон: $(if ($sizes.Count) { $sizes -join ', ' } else { 'не измерено' })."
    foreach ($reason in @($Results | ForEach-Object { $_.reason } | Where-Object { $_ } | Sort-Object -Unique)) { "- $reason." }
    $beside = @($Results | Where-Object { $_.ownerComet }).Count
    if ($beside) { "- Обычный Comet владельца работал рядом: замеров $beside из $(@($Results).Count)." }
    '- Сколько страниц Comet выгрузил из памяти: не измерено, снаружи этого не видно.'
    ''
    '## Следы Comet в системе'
    ''
    $Footprint
}

# --- What is allowed ---------------------------------------------------------

function Get-RichProfilePaths {
    @(
        (Join-Path $env:APPDATA $BenchIdentity)
        (Join-Path $env:LOCALAPPDATA $BenchIdentity)
        (Join-Path $env:USERPROFILE ".richbrowser-native-v1\$BenchIdentity")
    )
}

# A profile that was there before the bench belongs to somebody else.
function Assert-NoForeignProfile([string[]]$Paths, [bool]$Ours) {
    if ($Ours) { return }
    foreach ($path in $Paths) {
        if (Test-Path -LiteralPath $path) { throw "Профиль уже существует и создан не стендом: $path. Стенд его не использует и не удаляет." }
    }
}

# Nothing may be running from the same profile, whoever started it.
function Assert-NoForeignProcess([string]$Program, [string[]]$Profiles, $Table = (Get-ProcessTable), [switch]$SharedProgram) {
    foreach ($entry in $Table) {
        if ($entry.ProcessId -eq $PID) { continue }
        $same = -not $SharedProgram -and $entry.Path -and $entry.Path -ieq $Program
        foreach ($path in $Profiles) {
            if ($entry.Name -notmatch '^(powershell|pwsh|node)\.exe$' -and $entry.CommandLine -and
                $entry.CommandLine.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $same = $true }
        }
        if ($same) { throw "Уже работает чужой процесс $($entry.Name), PID $($entry.ProcessId). Стенд его не закрывает: закройте его сами и повторите." }
    }
}

function Assert-RichProgram([string]$Program) {
    if (-not (Test-Path -LiteralPath $Program -PathType Leaf)) { throw "Нет файла $Program. Соберите стендовый EXE, команда есть в README.md." }
    $name = (Get-Item -LiteralPath $Program).VersionInfo.ProductName
    if ($name -ne $BenchProduct) { throw "Это не стендовая сборка: у $Program имя '$name', а нужно '$BenchProduct'." }
}

# --- Comet's marks on the system, only read ----------------------------------

function Get-CometFootprint {
    $mark = 'comet|perplexity'
    $run = 'Software\Microsoft\Windows\CurrentVersion'
    foreach ($key in "HKCU:\$run\Run", "HKCU:\$run\RunOnce", "HKLM:\$run\Run", "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        "HKCU:\$run\Explorer\StartupApproved\Run", "HKCU:\$run\Explorer\StartupApproved\StartupFolder", "HKLM:\$run\Explorer\StartupApproved\Run") {
        $item = Get-Item -LiteralPath $key -ErrorAction SilentlyContinue
        if (-not $item) { continue }
        foreach ($name in $item.GetValueNames()) {
            $value = $item.GetValue($name)
            if ($value -is [byte[]]) { $value = [BitConverter]::ToString($value) }
            if ("$name $value" -match $mark) { [pscustomobject]@{ kind = 'автозапуск'; place = "$key\$name"; detail = "$value" } }
        }
    }
    $shell = New-Object -ComObject WScript.Shell
    $folders = @('Startup', 'CommonStartup', 'Programs', 'CommonPrograms', 'DesktopDirectory', 'CommonDesktopDirectory') |
        ForEach-Object { [Environment]::GetFolderPath($_) }
    $folders += Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch'
    foreach ($folder in $folders | Where-Object { $_ } | Select-Object -Unique) {
        foreach ($file in Get-ChildItem -LiteralPath $folder -Filter *.lnk -Recurse -Force -ErrorAction SilentlyContinue) {
            # Opening a shortcut this way reads it; only Save would write.
            $link = $shell.CreateShortcut($file.FullName)
            if ("$($file.Name) $($link.TargetPath)" -match $mark) {
                [pscustomobject]@{ kind = 'ярлык'; place = $file.FullName; detail = "$($link.TargetPath) $($link.Arguments) | $((Get-FileHash -LiteralPath $file.FullName).Hash)" }
            }
        }
    }
    foreach ($task in Get-ScheduledTask -ErrorAction SilentlyContinue) {
        if ("$($task.TaskName) $($task.TaskPath)" -match $mark) {
            [pscustomobject]@{ kind = 'задание'; place = "$($task.TaskPath)$($task.TaskName)"; detail = (@($task.Actions | ForEach-Object { if ($_.PSObject.Properties['Execute']) { "$($_.Execute) $($_.Arguments)" } }) -join '; ') }
        }
    }
}

function Compare-Footprint($Before, $After) {
    $old = @{}; foreach ($entry in @($Before)) { if ($entry) { $old[$entry.place] = $entry } }
    $new = @{}; foreach ($entry in @($After)) { if ($entry) { $new[$entry.place] = $entry } }
    foreach ($place in $new.Keys | Sort-Object) {
        if (-not $old.ContainsKey($place)) { "появилось ($($new[$place].kind)): $place" }
        elseif ($old[$place].detail -ne $new[$place].detail) { "изменилось ($($new[$place].kind)): $place" }
    }
    foreach ($place in $old.Keys | Sort-Object) { if (-not $new.ContainsKey($place)) { "исчезло ($($old[$place].kind)): $place" } }
}

# --- Pages -------------------------------------------------------------------

function Start-PageServer([string]$Node, [string]$Folder, [int]$Port = 8741) {
    New-Item -ItemType Directory -Path $Folder -Force | Out-Null
    $log = Join-Path $Folder 'requests.jsonl'
    $ready = Join-Path $Folder ("server-{0}.json" -f [guid]::NewGuid().ToString('N'))
    $script = Join-Path $PSScriptRoot 'server.mjs'
    $process = Start-Process -FilePath $Node -WindowStyle Hidden -PassThru -ArgumentList @(
        "`"$script`"", '--log', "`"$log`"", '--ready', "`"$ready`"", '--port', $Port)
    [void]$process.Handle
    $server = [pscustomobject]@{ ProcessId = $process.Id; Created = $process.StartTime.ToFileTimeUtc(); Log = $log; Port = $Port }
    for ($wait = 0; $wait -lt 100 -and -not (Test-Path -LiteralPath $ready); $wait++) {
        if ($process.HasExited) { throw "Сервер страниц не запустился: порт $Port занят?" }
        Start-Sleep -Milliseconds 100
    }
    if (-not (Test-Path -LiteralPath $ready)) { Stop-PageServer $server; throw 'Сервер страниц не ответил за 10 секунд.' }
    Remove-Item -LiteralPath $ready
    $server
}
function Stop-PageServer($Server) { if ($Server) { [void](Stop-Recorded $Server.ProcessId $Server.Created) } }

function Get-PageUrl([int]$Page, [string]$Run, [int]$Port = 8741) { "http://127.0.0.$($Page + 1):$Port/?run=$Run" }

# When the page said so, or nothing. Its own word, not that of whoever was
# handed the address.
function Wait-PageEvent($Server, [int]$Page, [string]$Run, [string]$Event = 'load', [int]$Seconds = 30) {
    $until = (Get-Date).AddSeconds($Seconds)
    $wanted = '"page":{0},"run":"{1}","event":"{2}"' -f $Page, $Run, $Event
    do {
        if (Test-Path -LiteralPath $Server.Log) {
            $line = Select-String -LiteralPath $Server.Log -SimpleMatch $wanted | Select-Object -First 1
            if ($line -and $line.Line -match '"at":"([^"]+)"') {
                return [DateTimeOffset]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture).UtcDateTime
            }
        }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $until)
}

function Get-PageRequests($Server) {
    if (Test-Path -LiteralPath $Server.Log) { @(Select-String -LiteralPath $Server.Log -SimpleMatch '"event":"request"').Count } else { 0 }
}

# --- State -------------------------------------------------------------------

function Read-Json([string]$Path) { if (Test-Path -LiteralPath $Path) { Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json } }
function Write-Json([string]$Path, $Value) { ConvertTo-Json -InputObject $Value -Depth 8 | Set-Content -LiteralPath $Path -Encoding UTF8 }

# Takes away a folder the bench made, and only under the name it made it by.
function Remove-OwnFolder([string]$Path, [string[]]$Allowed) {
    if ($Allowed -notcontains $Path) { throw "Не удаляю $Path`: это не профиль стенда." }
    if (-not (Test-Path -LiteralPath $Path)) { return }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Не удаляю $Path`: это ссылка на другое место." }
    # cmd's rd takes a link inside away without following it.
    & $env:ComSpec /d /c rd /s /q "$Path"
    if (Test-Path -LiteralPath $Path) { throw "Не удалось удалить $Path целиком. Закройте то, что его держит." }
}

# Makes one folder of the bench the same as another.
function Copy-OwnFolder([string]$From, [string]$To) {
    & robocopy.exe $From $To /MIR /COPY:DAT /DCOPY:DAT /XJ /R:3 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Не удалось скопировать $From в $To (robocopy $LASTEXITCODE)." }
}
