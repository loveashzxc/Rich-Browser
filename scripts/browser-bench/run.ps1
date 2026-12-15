# Measures Rich Browser and Comet by one scenario. README.md says what each
# stage does, what the owner does by hand and what a number means.
param(
    [Parameter(Mandatory = $true)][ValidateSet('setup', 'run', 'closing', 'cold', 'report', 'clean')][string]$Stage,
    [string]$RichExe = 'D:\rich-qualification\q20261214-01\cargo-target\release\RichBrowser.exe',
    [string]$CometExe = "$env:ProgramFiles\Perplexity\Comet\Application\comet.exe",
    [string]$Node = 'D:\zephium-tools\node-v24.18.0\node.exe',
    [string]$Root = 'D:\rich-qualification\q20261214-01\perf',
    [ValidateRange(3, 9)][int]$Repeats = 3,
    # For self-check.ps1 alone: the same steps without the waiting.
    [switch]$Quick
)
. (Join-Path $PSScriptRoot 'lib.ps1')

$Starts = 5
$Steps = 1, 5, 11, 30
$SettleSeconds = 60
$MeasureSeconds = 30
$IdleSeconds = 600
$RestSeconds = 90
if ($Quick) { $SettleSeconds = 1; $MeasureSeconds = 2; $IdleSeconds = 2; $RestSeconds = 1 }
$StatePath = Join-Path $Root 'state.json'
$ResultsPath = Join-Path $Root 'results.jsonl'
$FootprintPath = Join-Path $Root 'comet-footprint.json'
$Templates = Join-Path $Root 'templates'
$CometProfile = Join-Path $Root 'comet-profile'
$RichProfiles = @(Get-RichProfilePaths)
# The protected folder is tied to its place and is never copied back.
$Browsers = @{
    rich = @{ name = 'Rich Browser'; program = $RichExe; arguments = ''; profiles = $RichProfiles; kept = @($RichProfiles[0], $RichProfiles[1]) }
    comet = @{ name = 'Comet'; program = $CometExe; arguments = "--user-data-dir=`"$CometProfile`""; profiles = @($CometProfile); kept = @($CometProfile) }
}

function Say([string]$Text) { Write-Host "$(Get-Date -Format HH:mm:ss)  $Text" }
function Ask([string]$Text) { Write-Host ''; Write-Host "РУЧНОЙ ШАГ. $Text" -ForegroundColor Yellow }
function Get-Order([int]$Repeat) { if ($Repeat % 2) { 'rich', 'comet' } else { 'comet', 'rich' } }

# --- State and results ---

$State = @{ ours = @(); ready = $false; dirty = @(); running = $null; exe = $null }
$saved = Read-Json $StatePath
if ($saved) { foreach ($key in @($State.Keys)) { $State[$key] = $saved.$key } }
function Save-State { Write-Json $StatePath $State }
function Add-Mark([string]$List, [string]$Key) { $State[$List] = @(@($State[$List]) + $Key | Where-Object { $_ } | Select-Object -Unique); Save-State }
function Remove-Mark([string]$List, [string]$Key) { $State[$List] = @($State[$List] | Where-Object { $_ -and $_ -ne $Key }); Save-State }

function Get-Results {
    if (Test-Path -LiteralPath $ResultsPath) { Get-Content -LiteralPath $ResultsPath -Encoding UTF8 | ForEach-Object { $_ | ConvertFrom-Json } }
}
function Add-Result([string]$Browser, [string]$Kind, [string]$Step, [string]$Repeat, $Values) {
    $row = [ordered]@{ browser = $Browser; kind = $Kind; step = $Step; repeat = $Repeat; at = (Get-Date).ToString('o'); reason = $null; ownerComet = Test-OwnerComet }
    foreach ($key in $Values.Keys) { $row[$key] = $Values[$key] }
    Add-Content -LiteralPath $ResultsPath -Encoding UTF8 -Value ($row | ConvertTo-Json -Compress)
}
# The last step of a session is written last, so it stands for all of it.
function Test-Done([string]$Browser, [string]$Kind, [string]$Step, [string]$Repeat) {
    @(Get-Results | Where-Object { $_.browser -eq $Browser -and $_.kind -eq $Kind -and $_.step -eq $Step -and $_.repeat -eq $Repeat }).Count -gt 0
}

# --- Guards ---

function Get-ExeMark { $file = Get-Item -LiteralPath $RichExe; "$($file.FullName)|$($file.Length)|$($file.LastWriteTimeUtc.Ticks)" }

# The owner's own Comet: seen and noted, never touched.
function Test-OwnerComet {
    @(Get-ProcessTable | Where-Object { $_.Name -eq 'comet.exe' -and $_.CommandLine -and
            $_.CommandLine -notmatch '--type=' -and $_.CommandLine.IndexOf($CometProfile, [StringComparison]::OrdinalIgnoreCase) -lt 0 }).Count -gt 0
}

function Assert-Clear([string]$Key) {
    $browser = $Browsers[$Key]
    Assert-NoForeignProfile $browser.profiles ($State.ours -contains $Key)
    Assert-NoForeignProcess $browser.program $browser.profiles -SharedProgram:($Key -eq 'comet')
}

function Assert-Ready {
    if (-not $State.ready) { throw 'Сначала выполните -Stage setup.' }
    if (-not (Test-Path -LiteralPath $RichExe) -or (Get-ExeMark) -ne $State.exe) { throw 'EXE не тот, с которым делался setup. Выполните -Stage clean, затем setup.' }
}

# --- A browser of ours ---

function Start-Browser([string]$Key, [string]$Url) {
    Assert-Clear $Key
    $browser = $Browsers[$Key]
    Add-Mark 'dirty' $Key
    $trace = [BrowserBench.Native]::Start($browser.program, "$($browser.arguments) $Url".Trim(), 60000)
    $State.running = @{ browser = $Key; processId = $trace.ProcessId; created = $trace.Created }
    Save-State
    if ($null -eq $trace.AnsweredMs) { throw "$($browser.name): окно не появилось за 60 секунд." }
    $trace
}

function Stop-Browser {
    if (-not $State.running) { return }
    if (-not (Close-Tree $State.running.processId $State.running.created)) {
        Say "$($Browsers[$State.running.browser].name): окно не закрылось само, завершены только процессы стенда."
    }
    $State.running = $null
    Save-State
}

# The profile goes back to what it was after the first run, so that tabs and
# history of one session do not weigh on the next. Done after a session, not
# before one: copying the profile would warm it for a cold start.
function Restore-Profile([string]$Key) {
    if ($State.dirty -notcontains $Key) { return }
    $kept = $Browsers[$Key].kept
    for ($at = 0; $at -lt $kept.Count; $at++) {
        $template = Join-Path $Templates "$Key-$at"
        if (Test-Path -LiteralPath $template) { Copy-OwnFolder $template $kept[$at] }
    }
    Remove-Mark 'dirty' $Key
}

function Open-Pages([string]$Key, [string]$Run, [int]$From, [int]$To) {
    $browser = $Browsers[$Key]
    for ($page = $From; $page -le $To; $page++) {
        # The address goes to the running browser through a second launch,
        # which hands it over and ends by itself.
        $messenger = Start-Process -FilePath $browser.program -ArgumentList "$($browser.arguments) $(Get-PageUrl $page $Run)".Trim() -PassThru
        [void]$messenger.Handle
        $created = $messenger.StartTime.ToFileTimeUtc()
        if (-not $messenger.WaitForExit(20000)) {
            [void](Close-Tree $messenger.Id $created 5)
            throw "$($browser.name): ссылка открылась отдельным экземпляром."
        }
        if (-not (Wait-PageEvent $Server $page $Run)) { throw "$($browser.name): страница $page не загрузилась за 30 секунд." }
    }
}

# An empty tab has to be empty: pages of an earlier session are not.
function Start-Empty([string]$Key) {
    $before = Get-PageRequests $Server
    [void](Start-Browser $Key '')
    Start-Sleep -Seconds $SettleSeconds
    if ((Get-PageRequests $Server) -ne $before) {
        throw "$($Browsers[$Key].name) открыл вкладки прошлого сеанса. Нужна новая вкладка в его настройках запуска: выполните -Stage clean, затем setup."
    }
}

function New-Run([string]$Key, [string]$Kind, [string]$Repeat) { "$Key-$Kind-$Repeat-$(Get-Date -Format MMdd-HHmmss)" }

function Save-Reading([string]$Key, [string]$Kind, [string]$Step, [int]$Repeat, [string]$Run, [int]$Seconds = $MeasureSeconds, [int]$Interval = 3) {
    $folder = Join-Path $Root "raw\$Run-$Kind-$Step"
    $values = Measure-Tree $State.running.processId $folder $Seconds $Interval
    $values.window = [BrowserBench.Native]::WindowSize($State.running.processId)
    $values.raw = $folder
    Add-Result $Key $Kind $Step $Repeat $values
    Say "$($Browsers[$Key].name): $Kind $Step, повтор ${Repeat}: $($values.privateWorkingSetMiB) МиБ, процессов $($values.processes)"
}

# "Window ready": the main window is on screen and answers, and the page from
# the command line has painted its first frame. The later of the two.
function Measure-Start([string]$Key, [string]$Kind, [string]$Repeat, $Extra = @{}) {
    $run = New-Run $Key $Kind $Repeat
    try {
        $trace = Start-Browser $Key (Get-PageUrl 1 $run)
        $painted = Wait-PageEvent $Server 1 $run 'painted' 60
        $values = @{ shownMs = [Math]::Round($trace.ShownMs); readyMs = $null; window = $trace.Window }
        if ($painted) { $values.readyMs = [Math]::Round([Math]::Max($trace.AnsweredMs, ($painted - $trace.AskedUtc).TotalMilliseconds)) }
        foreach ($name in $Extra.Keys) { $values[$name] = $Extra[$name] }
        # The first launch of a series only fills the system's file cache.
        if ($Repeat -ne '0') { Add-Result $Key $Kind 'start' $Repeat $values }
        Say "$($Browsers[$Key].name): $Kind старт $Repeat, окно видно $($values.shownMs) мс, готово $($values.readyMs) мс"
        Start-Sleep -Seconds ($SettleSeconds / 6)
    } finally { Stop-Browser }
    Restore-Profile $Key
    Start-Sleep -Seconds ($SettleSeconds / 12)
}

function Measure-Tabs([string]$Key, [int]$Repeat) {
    if (Test-Done $Key 'idle' '30' $Repeat) { return }
    $run = New-Run $Key 'tabs' $Repeat
    try {
        Start-Empty $Key
        Save-Reading $Key 'tabs' '0' $Repeat $run
        $open = 0
        foreach ($step in $Steps) {
            Open-Pages $Key $run ($open + 1) $step
            $open = $step
            Start-Sleep -Seconds $SettleSeconds
            Save-Reading $Key 'tabs' $step $Repeat $run
        }
        Say "$($Browsers[$Key].name): 10 минут простоя"
        Save-Reading $Key 'idle' '30' $Repeat $run $IdleSeconds 10
    } finally { Stop-Browser }
    Restore-Profile $Key
}

function Measure-Closing([string]$Key, [int]$Repeat) {
    if (Test-Done $Key 'closing' 'after' $Repeat) { return }
    $run = New-Run $Key 'closing' $Repeat
    try {
        Start-Empty $Key
        Save-Reading $Key 'closing' 'empty' $Repeat $run
        Open-Pages $Key $run 1 30
        Start-Sleep -Seconds ($SettleSeconds / 2)
        Save-Reading $Key 'closing' 'before' $Repeat $run
        Ask "$($Browsers[$Key].name), повтор ${Repeat}: закройте все 30 вкладок Page. Первую, пустую вкладку и само окно оставьте."
        [void](Read-Host 'Как только закроется последняя, нажмите здесь Enter')
        Start-Sleep -Seconds $RestSeconds
        Save-Reading $Key 'closing' 'after' $Repeat $run
    } finally { Stop-Browser }
    Restore-Profile $Key
}

# --- Stages ---

function Invoke-Setup {
    if ($State.ready) { throw 'setup уже выполнен. Чтобы начать заново, выполните -Stage clean.' }
    Assert-RichProgram $RichExe
    if (-not (Test-Path -LiteralPath $CometExe)) { throw "Нет файла $CometExe. Укажите его через -CometExe." }
    foreach ($key in 'rich', 'comet') { Assert-Clear $key }
    if (-not (Test-Path -LiteralPath $FootprintPath)) { Write-Json $FootprintPath @(Get-CometFootprint) }
    $advice = @{
        rich = 'Rich Browser: пройдите первый запуск без импорта, входа и выбора браузером по умолчанию.'
        comet = 'Comet: пройдите первый запуск без импорта, входа, выбора браузером по умолчанию и закрепления на панели задач. В его настройках запуска выберите новую вкладку.'
    }
    foreach ($key in 'rich', 'comet') {
        Ask $advice[$key]
        Write-Host 'Разверните окно на весь экран, дождитесь пустой новой вкладки и закройте окно. Сценарий продолжит сам.' -ForegroundColor Yellow
        # Written down first: from here on the profile is the bench's own.
        Add-Mark 'ours' $key
        $trace = Start-Browser $key ''
        while (@(Get-Tree $trace.ProcessId $trace.Created).Count) { Start-Sleep -Seconds 1 }
        $State.running = $null
        Save-State
        # What outlives the window for a moment still holds the files.
        Start-Sleep -Seconds 10
        Assert-Clear $key
        $kept = $Browsers[$key].kept
        for ($at = 0; $at -lt $kept.Count; $at++) {
            if (Test-Path -LiteralPath $kept[$at]) { Copy-OwnFolder $kept[$at] (Join-Path $Templates "$key-$at") }
        }
        Remove-Mark 'dirty' $key
    }
    $State.exe = Get-ExeMark
    $State.ready = $true
    Save-State
    Say 'Готово. Дальше: -Stage run.'
}

function Invoke-Run {
    Assert-Ready
    foreach ($key in 'rich', 'comet') { Restore-Profile $key }
    foreach ($repeat in 0..$Starts) {
        foreach ($key in Get-Order $repeat) {
            if ($repeat -eq 0 -and (Test-Done $key 'warm' 'start' $Starts)) { continue }
            if (-not (Test-Done $key 'warm' 'start' $repeat)) { Measure-Start $key 'warm' $repeat }
        }
    }
    foreach ($repeat in 1..$Repeats) { foreach ($key in Get-Order $repeat) { Measure-Tabs $key $repeat } }
}

function Invoke-Closing {
    Assert-Ready
    foreach ($key in 'rich', 'comet') { Restore-Profile $key }
    foreach ($repeat in 1..$Repeats) { foreach ($key in Get-Order $repeat) { Measure-Closing $key $repeat } }
}

# One launch of each a boot: a second one would find its files in memory.
function Invoke-Cold {
    Assert-Ready
    if (@($State.dirty | Where-Object { $_ }).Count) {
        foreach ($key in 'rich', 'comet') { Restore-Profile $key }
        throw 'Прошлый сеанс прервался, и профили пришлось восстановить сейчас: они уже прочитаны. Перезагрузите ПК и повторите.'
    }
    $boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
    $mark = $boot.ToString('yyyyMMddHHmm')
    $cold = @(Get-Results | Where-Object { $_.kind -eq 'cold' })
    $boots = @($cold | ForEach-Object { $_.boot } | Select-Object -Unique)
    if ($boots.Count -ge $Starts -and $boots -notcontains $mark) { Say "Все холодные старты уже измерены: $Starts."; return }
    if ($boots -contains $mark) { throw 'После этой перезагрузки холодный старт уже измерен. Если остались ещё, перезагрузите ПК («Перезагрузка», не «Завершение работы») и повторите.' }
    $minutes = { ((Get-Date) - $boot).TotalMinutes }
    if ((& $minutes) -gt 30) { throw 'ПК включён больше 30 минут. Перезагрузите его («Перезагрузка», не «Завершение работы») и повторите.' }
    Say 'Жду, пока Windows закончит загрузку'
    $quiet = 0
    while ($quiet -lt 6) {
        if ((& $minutes) -gt 30) { throw 'Компьютер не успокоился за 30 минут после загрузки. Холодный старт не измерен.' }
        $load = (Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average
        $quiet = if ($load -lt 10 -and (& $minutes) -ge 3) { $quiet + 1 } else { 0 }
        Start-Sleep -Seconds 5
    }
    $repeat = $boots.Count + 1
    foreach ($key in Get-Order $repeat) {
        $table = @(Get-ProcessTable)
        if ($key -eq 'comet' -and @($table | Where-Object { $_.Name -eq 'comet.exe' }).Count) {
            # Closing it would not help: its files are in memory by now.
            Add-Result $key 'cold' 'start' $repeat @{ boot = $mark; shownMs = $null; readyMs = $null
                reason = 'Холодный старт Comet: обычный Comet запустился раньше, его файлы уже в памяти' }
            Say 'Comet: холодный старт не измерен, обычный Comet уже запущен.'
            continue
        }
        $extra = @{ boot = $mark }
        if ($key -eq 'rich' -and @($table | Where-Object { $_.Name -eq 'msedgewebview2.exe' }).Count) {
            $extra.reason = 'Холодный старт Rich Browser: WebView2 уже был запущен другой программой, часть файлов в памяти'
        }
        Measure-Start $key 'cold' $repeat $extra
    }
    Say "Холодный старт $repeat из $Starts."
}

function Show-Footprint {
    if (-not (Test-Path -LiteralPath $FootprintPath)) { return }
    $changes = @(Compare-Footprint (Read-Json $FootprintPath) @(Get-CometFootprint))
    if (-not $changes.Count) { 'Автозапуск, ярлыки и задания Comet не изменились.' }
    else { 'Автозапуск, ярлыки или задания Comet изменились. Стенд ничего не удалял.'; ''; $changes | ForEach-Object { "- $_" } }
}

function Invoke-Report {
    $path = Join-Path $Root 'report.md'
    $footprint = @(Show-Footprint)
    Set-Content -LiteralPath $path -Encoding UTF8 -Value (Format-Report @(Get-Results) $Steps $Starts $Repeats $footprint)
    Say "Отчёт: $path"
}

function Invoke-Clean {
    foreach ($key in @($State.ours | Where-Object { $_ })) {
        Assert-Clear $key
        foreach ($path in $Browsers[$key].profiles) { Remove-OwnFolder $path $Browsers[$key].profiles }
    }
    Remove-OwnFolder $Templates @($Templates)
    if (Test-Path -LiteralPath $StatePath) { Remove-Item -LiteralPath $StatePath }
    # Kept, but out of the way: they belong to the profile that is gone.
    if (Test-Path -LiteralPath $ResultsPath) { Move-Item -LiteralPath $ResultsPath -Destination (Join-Path $Root "results-$(Get-Date -Format yyyyMMdd-HHmmss).jsonl") }
    Say 'Профили стенда удалены, результаты сохранены.'
}

# --- Here it starts ---

New-Item -ItemType Directory -Path $Root -Force | Out-Null
# One at a time: two would spoil each other's numbers and state.
$only = New-Object Threading.Mutex($false, 'Local\RichBrowserBench')
$mine = $false
try { $mine = $only.WaitOne(0) } catch [Threading.AbandonedMutexException] { $mine = $true }
if (-not $mine) { throw 'Стенд уже запущен в другом окне.' }
$Server = $null
try {
    if ($State.running) { Say 'Прошлый запуск прервался, завершаю его браузер.'; Stop-Browser }
    if ($Stage -in 'run', 'closing', 'cold') {
        if (Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Where-Object { $_.BatteryStatus -eq 1 }) { throw 'Подключите питание: от батареи числа другие.' }
        [BrowserBench.Native]::StayAwake()
        $Server = Start-PageServer $Node (Join-Path $Root 'server')
        Say 'Не трогайте мышь, клавиатуру и окна, пока сценарий не попросит.'
    }
    switch ($Stage) {
        'setup' { Invoke-Setup }
        'run' { Invoke-Run }
        'closing' { Invoke-Closing }
        'cold' { Invoke-Cold }
        'report' { Invoke-Report }
        'clean' { Invoke-Clean }
    }
    Show-Footprint
} finally {
    Stop-PageServer $Server
    $only.ReleaseMutex()
    $only.Dispose()
}
