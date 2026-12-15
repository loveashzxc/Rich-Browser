# Checks the bench without a browser: its parts on cmd and ping, then every
# stage but the cold one against a stand-in window compiled here for the
# purpose. Profiles are looked for in a temporary folder, never in the real one.
param(
    [string]$Node = 'D:\zephium-tools\node-v24.18.0\node.exe',
    # Without the stages it takes seconds instead of minutes.
    [switch]$PartsOnly
)
. (Join-Path $PSScriptRoot 'lib.ps1')

$work = Join-Path ([IO.Path]::GetTempPath()) "browser-bench-check-$PID"
$failed = 0
function Check([string]$What, $Holds) {
    if ($Holds) { Write-Host "ok    $What" } else { Write-Host "FAIL  $What" -ForegroundColor Red; $script:failed++ }
}
function Test-Refused([scriptblock]$Action, [string]$Words) {
    try { & $Action | Out-Null; $false } catch { $_.Exception.Message -match $Words }
}
function Test-Alive($Process) { -not $Process.HasExited }
function Start-Pings {
    $command = Start-Process $env:ComSpec '/d /c ping -n 600 127.0.0.1 & rem' -WindowStyle Hidden -PassThru
    [void]$command.Handle
    $command
}

# A window that behaves like a browser as far as the bench can see: one copy a
# profile, addresses handed over by a second launch, pages that report
# themselves, a helper process that outlives the window, a first run that ends
# with the window closed.
$stub = @'
using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Reflection;
using System.Threading;
using System.Windows.Forms;
[assembly: AssemblyProduct("Rich Browser Benchmark")]
public class Stub : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
    static void Visit(string url) {
        new WebClient().DownloadString(url);
        foreach (var said in new[] { "load", "painted" })
            new WebClient().UploadString(url.Replace("/?", "/said?event=" + said + "&"), "");
    }
    public static void Main(string[] args) {
        string profile = null, url = null;
        foreach (var arg in args) {
            if (arg.StartsWith("--user-data-dir=")) profile = arg.Substring(16);
            if (arg.StartsWith("http:")) url = arg;
        }
        profile = profile ?? Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), "app.richbrowser.benchmark");
        bool first;
        using (new Mutex(true, "BenchStub-" + profile.Replace('\\', '-'), out first)) {
            var mail = Path.Combine(profile, "mail");
            var fresh = !Directory.Exists(mail);
            Directory.CreateDirectory(mail);
            if (!first) {
                var draft = Path.Combine(profile, Guid.NewGuid().ToString("N"));
                File.WriteAllText(draft, url);
                File.Move(draft, Path.Combine(mail, Path.GetFileName(draft)));
                return;
            }
            File.AppendAllText(Path.Combine(profile, "sessions"), "x");
            Process.Start(new ProcessStartInfo("ping.exe", "-n 600 127.0.0.1") { CreateNoWindow = true, UseShellExecute = false });
            var form = new Stub { Width = 640, Height = 480, Text = "Browser bench self-check" };
            var timer = new System.Windows.Forms.Timer { Interval = 50 };
            timer.Tick += (_, __) => {
                if (url != null) { var now = url; url = null; Visit(now); }
                foreach (var letter in Directory.GetFiles(mail)) { Visit(File.ReadAllText(letter)); File.Delete(letter); }
            };
            timer.Start();
            if (fresh) {
                var end = new System.Windows.Forms.Timer { Interval = 1500 };
                end.Tick += (_, __) => form.Close();
                end.Start();
            }
            Application.Run(form);
        }
    }
}
'@

$foreign = $null; $ours = $null; $server = $null; $leftover = @()
try {
    New-Item -ItemType Directory -Path $work | Out-Null

    & $Node --test (Join-Path $PSScriptRoot 'server.test.mjs') | Out-Null
    Check 'сервер: 30 разных страниц, только loopback, журнал, отказы' ($LASTEXITCODE -eq 0)
    $server = Start-PageServer $Node (Join-Path $work 'pages') 18742
    Invoke-WebRequest -UseBasicParsing -Uri (Get-PageUrl 30 'one' 18742) | Out-Null
    Check 'сервер: запрос страницы виден сценарию' (Wait-PageEvent $server 30 'one' 'request' 5)
    Check 'сервер: занятый порт назван, а не обойдён' (Test-Refused { Start-PageServer $Node (Join-Path $work 'pages') 18742 } 'порт')
    Stop-PageServer $server
    Check 'сервер: остановлен' (-not (Get-Process -Id $server.ProcessId -ErrorAction SilentlyContinue))

    Check 'медиана нечётного ряда' ((Get-Median @(9, 1, 5)) -eq 5)
    Check 'медиана чётного ряда' ((Get-Median @(4, 1, 3, 2)) -eq 2.5)
    Check 'медиана: пропуски не считаются нулями' ((Get-Median @($null, 7, $null)) -eq 7 -and $null -eq (Get-Median @()))
    Check 'разброс' ((Format-Spread @(30, 10, 20.4)) -eq ('20 (10{0}30)' -f [char]0x2013))
    Check 'мало повторов: не измерено' ((Format-Spread @(1, $null, 2)) -eq 'не измерено')

    $foreign = Start-Pings
    $ours = Start-Pings
    $created = $ours.StartTime.ToFileTimeUtc()
    Start-Sleep -Seconds 2
    $tree = @(Get-Tree $ours.Id $created)
    Check 'дерево: cmd и его ping, чужого cmd нет' (@($tree | Where-Object Name -EQ 'PING.EXE').Count -eq 1 -and $tree.ProcessId -contains $ours.Id -and $tree.ProcessId -notcontains $foreign.Id)
    Check 'дерево: другое время создания, другой процесс' (@(Get-Tree $ours.Id ($created + 10000000)).Count -eq 0)
    $reused = @(
        [pscustomobject]@{ ProcessId = 10; ParentProcessId = 1; Created = 100L; Name = 'root' }
        [pscustomobject]@{ ProcessId = 11; ParentProcessId = 10; Created = 200L; Name = 'child' }
        [pscustomobject]@{ ProcessId = 12; ParentProcessId = 10; Created = 50L; Name = 'older' })
    Check 'дерево: процесс старше родителя не его потомок' ((@(Get-Tree 10 100 $reused).Name -join ',') -eq 'root,child')
    $reading = Measure-Tree $ours.Id (Join-Path $work 'reading') 4 1
    Check 'замер дерева: память, процессы, CPU' ($reading.privateWorkingSetMiB -gt 0 -and $reading.privateBytesMiB -gt 0 -and $reading.processes -ge 2 -and $null -ne $reading.cpuPercent)
    Check 'завершение: чужой процесс с тем же PID не тронут' ((Stop-Recorded $ours.Id ($created + 10000000)) -eq 'foreign' -and (Test-Alive $ours))
    [void](Close-Tree $ours.Id $created 1)
    Start-Sleep -Milliseconds 500
    Check 'завершение: своё дерево ушло целиком' (-not @(Select-Living $tree @(Get-ProcessTable)).Count)
    Check 'завершение: чужое дерево живо' (@(Get-Tree $foreign.Id $foreign.StartTime.ToFileTimeUtc()).Count -ge 2)

    Check 'отказ: программа уже запущена не стендом' (Test-Refused { Assert-NoForeignProcess $env:ComSpec @('Z:\nowhere') } 'чужой процесс')
    Check 'отказ: процесс с профилем стенда' (Test-Refused { Assert-NoForeignProcess 'Z:\x.exe' @('Z:\bench') @([pscustomobject]@{ ProcessId = 5; Path = 'C:\c.exe'; Name = 'c.exe'; CommandLine = '--user-data-dir="z:\BENCH"' }) -SharedProgram } 'чужой процесс')
    Assert-NoForeignProcess 'C:\c.exe' @('Z:\bench') @([pscustomobject]@{ ProcessId = 5; Path = 'C:\c.exe'; Name = 'c.exe'; CommandLine = '"C:\c.exe"' }) -SharedProgram
    Check 'обычный экземпляр того же браузера не мешает' $true
    Check 'отказ: это не стендовая сборка' (Test-Refused { Assert-RichProgram $env:ComSpec } 'не стендовая')
    Check 'профили Rich Browser только с именем benchmark' (@(Get-RichProfilePaths | Where-Object { (Split-Path $_ -Leaf) -eq 'app.richbrowser.benchmark' }).Count -eq 3)

    $outside = Join-Path $work 'outside'; $folder = Join-Path $work 'own'
    New-Item -ItemType Directory -Path $outside, $folder | Out-Null
    Set-Content -LiteralPath (Join-Path $outside 'kept.txt') -Value 'kept'
    & $env:ComSpec /d /c mklink /J "$folder\link" "$outside" | Out-Null
    Check 'удаление: чужая папка не удаляется' (Test-Refused { Remove-OwnFolder $outside @($folder) } 'не профиль стенда')
    Check 'удаление: ссылка вместо профиля не удаляется' (Test-Refused { Remove-OwnFolder "$folder\link" @("$folder\link") } 'ссылка')
    Remove-OwnFolder $folder @($folder)
    Check 'удаление: ссылка внутри не ведёт наружу' (-not (Test-Path $folder) -and (Test-Path (Join-Path $outside 'kept.txt')))

    $before = @([pscustomobject]@{ kind = 'ярлык'; place = 'a'; detail = '1' }, [pscustomobject]@{ kind = 'ярлык'; place = 'b'; detail = '1' })
    $after = @([pscustomobject]@{ kind = 'ярлык'; place = 'a'; detail = '2' }, [pscustomobject]@{ kind = 'автозапуск'; place = 'c'; detail = '1' })
    Check 'следы Comet: появилось, изменилось, исчезло' ((@(Compare-Footprint $before $after) -replace ' .*') -join ',' -eq 'изменилось,появилось,исчезло')
    Check 'следы Comet: без изменений пусто' (-not @(Compare-Footprint $before $before).Count)
    $marks = @(Get-CometFootprint)
    Check "следы Comet на этом ПК читаются, найдено: $($marks.Count)" (-not @(Compare-Footprint $marks @(Get-CometFootprint)).Count)

    if (-not $PartsOnly) {
        $rich = Join-Path $work 'RichBrowser.exe'; $comet = Join-Path $work 'comet-stub.exe'
        Add-Type -TypeDefinition $stub -OutputAssembly $rich -OutputType WindowsApplication -ReferencedAssemblies System, System.Windows.Forms
        Copy-Item -LiteralPath $rich -Destination $comet
        $root = Join-Path $work 'perf'
        # Laid out as Windows does it: PowerShell keeps a cache there, and
        # would leave it in the current folder otherwise.
        $places = @{ APPDATA = "$work\home\AppData\Roaming"; LOCALAPPDATA = "$work\home\AppData\Local"; USERPROFILE = "$work\home" }
        $around = @(Get-ChildItem -Force).Name -join ','
        New-Item -ItemType Directory -Path $places.APPDATA, $places.LOCALAPPDATA | Out-Null
        # In a process of its own: it takes other profile folders from the
        # environment, which must not reach anything else here.
        function Invoke-Stage([string]$Stage) {
            $old = @{}
            foreach ($name in $places.Keys) { $old[$name] = [Environment]::GetEnvironmentVariable($name); [Environment]::SetEnvironmentVariable($name, $places[$name]) }
            $ErrorActionPreference = 'Continue'
            try {
                $output = 1..6 | & "$PSHOME\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'run.ps1') -Stage $Stage -RichExe $rich -CometExe $comet -Node $Node -Root $root -Quick 2>&1 | Out-String
                @{ code = $LASTEXITCODE; text = $output -replace '\s+', ' ' }
            } finally { foreach ($name in $places.Keys) { [Environment]::SetEnvironmentVariable($name, $old[$name]) } }
        }
        function Check-Stage([string]$What, $Result, $Holds) { Check $What $Holds; if (-not $Holds) { Write-Host $Result.text } }

        $taken = Join-Path $places.APPDATA 'app.richbrowser.benchmark'
        New-Item -ItemType Directory -Path $taken | Out-Null
        Set-Content -LiteralPath (Join-Path $taken 'foreign.txt') -Value 'foreign'
        $result = Invoke-Stage 'setup'
        Check-Stage 'setup: отказ при чужом профиле, профиль цел' $result ($result.code -ne 0 -and (Test-Path (Join-Path $taken 'foreign.txt')) -and -not (Test-Path "$root\state.json"))
        $result = Invoke-Stage 'clean'
        Check-Stage 'clean: чужой профиль не удаляется' $result (Test-Path (Join-Path $taken 'foreign.txt'))
        Remove-Item -LiteralPath $taken -Recurse
        $result = Invoke-Stage 'run'
        Check-Stage 'run: отказ до setup' $result ($result.code -ne 0)

        $result = Invoke-Stage 'setup'
        Check-Stage 'setup: оба первых запуска пройдены, профили сохранены' $result ($result.code -eq 0 -and (Test-Path "$root\templates\rich-0\sessions") -and (Test-Path "$root\templates\comet-0\sessions"))
        $result = Invoke-Stage 'run'
        Check-Stage 'run: старты и вкладки' $result ($result.code -eq 0)
        Check 'профиль после замеров такой же, как после первого запуска' ((Get-Content (Join-Path $taken 'sessions') -Raw).Trim() -eq 'x')
        $result = Invoke-Stage 'run'
        Check-Stage 'run: повторный запуск ничего не измеряет заново' $result ($result.code -eq 0 -and $result.text -notmatch 'старт \d')
        $result = Invoke-Stage 'closing'
        Check-Stage 'closing: замеры с ручным шагом' $result ($result.code -eq 0)

        $rows = @(Get-Content "$root\results.jsonl" -Encoding UTF8 | ForEach-Object { $_ | ConvertFrom-Json })
        $cells = @($rows | Group-Object browser, kind, step)
        Check 'результаты: 5 стартов, остальное по 3 повтора, у обоих браузеров' ($cells.Count -eq 20 -and
            -not @($cells | Where-Object { $_.Count -ne $(if ($_.Name -match 'warm') { 5 } else { 3 }) }).Count)
        Check 'результаты: «готово» не раньше, чем окно видно' (-not @($rows | Where-Object { $_.kind -eq 'warm' -and ($null -eq $_.readyMs -or $_.readyMs -lt $_.shownMs) }).Count)
        $result = Invoke-Stage 'report'
        $report = Get-Content "$root\report.md" -Raw -Encoding UTF8
        Check-Stage 'report: числа есть, холодный старт назван неизмеренным' $result ($report -match '\| Вкладок: 30 \| \d+ \(' -and $report -match '\| Холодный, окно готово \| не измерено \| не измерено \|')

        Set-Content -LiteralPath (Join-Path $places.APPDATA 'neighbour.txt') -Value 'kept'
        $result = Invoke-Stage 'clean'
        Check-Stage 'clean: убраны только профили стенда, результаты целы' $result ($result.code -eq 0 -and -not (Test-Path $taken) -and -not (Test-Path "$root\comet-profile") -and
            -not (Test-Path "$root\templates") -and (Test-Path (Join-Path $places.APPDATA 'neighbour.txt')) -and @(Get-ChildItem "$root\results-*.jsonl").Count -eq 1)
        $leftover = @(Get-ProcessTable | Where-Object { $_.Path -and $_.Path.StartsWith($work, [StringComparison]::OrdinalIgnoreCase) })
        Check 'после всех замеров процессов стенда не осталось' (-not $leftover.Count)
        Check 'в текущей папке ничего не появилось' ((@(Get-ChildItem -Force).Name -join ',') -eq $around)
    }
} finally {
    Stop-PageServer $server
    foreach ($entry in $leftover) { [void](Stop-Recorded $entry.ProcessId $entry.Created) }
    foreach ($process in $foreign, $ours) { if ($process -and (Test-Alive $process)) { [void](Close-Tree $process.Id $process.StartTime.ToFileTimeUtc() 1) } }
    if ($failed) { Write-Host "Папка проверки оставлена: $work" }
    elseif (Test-Path -LiteralPath $work) { Remove-OwnFolder $work @($work) }
}
if ($failed) { Write-Host "Не прошло: $failed" -ForegroundColor Red; exit 1 }
Write-Host 'Самопроверка пройдена.'
