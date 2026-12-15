# Rich Browser and Comet by one scenario

Prepares and takes the measurements of stage 9. Windows only, no new
dependencies, no simulated keys or clicks: pages are opened by command line
arguments, and what only a person can do is a step the script stops for.

| File | What it is |
|---|---|
| `server.mjs` | 30 different pages on `127.0.0.2` to `127.0.0.31`, one address each, with a request log. Loopback only |
| `run.ps1` | The stages below |
| `lib.ps1`, `Native.cs` | Process trees, medians, refusals, Comet's marks on the system, the report |
| `self-check.ps1` | All of it without a browser, on `cmd`, `ping` and a stand-in window |

`../measure-browser-resources.ps1` takes every memory and CPU reading.

## Build

From `desktop`, with the toolchain and `CARGO_TARGET_DIR` of the machine:

```powershell
.\node_modules\.bin\tauri.CMD build --config tauri.benchmark.windows.conf.json --no-bundle -- --locked -j 2
```

The identity `app.richbrowser.benchmark` gives the build a profile of its own.
It is a release build in every other way. Any other EXE is refused.

## Stages

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\browser-bench\run.ps1 -Stage setup
```

| Stage | What happens | By hand | Time |
|---|---|---|---|
| `setup` | Opens each browser on a new profile and keeps a copy of it | The first run of both: no import, no sign-in, not the default browser, not pinned; start with a new tab; maximize; close | 10 min |
| `run` | Warm starts, an empty tab, 1, 5, 11 and 30 tabs, 10 minutes idle | Nothing, leave the PC alone | 2 h 30 min |
| `closing` | 30 tabs, then 90 seconds after they were closed | Close the 30 tabs when asked, 6 times | 40 min |
| `cold` | One cold start of each browser | Restart Windows before it, 5 times | 5 × 8 min |
| `report` | Writes `report.md` | | |
| `clean` | Removes the two profiles and their copies, keeps the results | | |

An interrupted stage is started again by the same command: finished sessions
are kept, the interrupted one is done anew.

## What a number means

- **Window visible**: from the creation of the process to its main window being
  on screen. It may still be empty.
- **Window ready**: the main window is on screen and answers, and the page given
  on the command line has painted its first frame, by its own word. The later
  of the two. The same page and the same words for both browsers.
- **Cold start**: the first launch after a restart of Windows, once it has been
  quiet for half a minute. Not measured for Comet when the owner's own copy has
  started before: its files are in memory by then.
- **Warm start**: a launch after others of the same program, the first one not
  counted.
- **N tabs**: N pages next to the empty tab, all of them loaded by their own
  word, read for 30 seconds after a minute of rest.
- **Idle**: the 10 minutes after the last reading, with nothing touched.
- Memory and the number of processes are the median of a reading, CPU is its
  mean, in percent of one core, over the whole process tree. A cell is the
  median of the repeats with the smallest and the largest. With fewer than
  three repeats, or five starts, it says `не измерено`.

Sessions alternate which browser goes first. After each one the profile is put
back to what it was after the first run.

## What it leaves alone

- It ends only processes it started, by process id and creation time.
- It refuses to start when a profile of its own name is already there and was
  not made by it, or when anything is running from such a profile. It never
  opens another Rich Browser profile.
- The owner's Comet is neither closed nor opened. Whether it was running is
  written in the report, since it costs CPU time; closing it first is better.
- Comet's autostart entries, shortcuts and tasks are read before and after.
  Differences are reported, nothing is removed.

## Self-check

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\browser-bench\self-check.ps1
```

Takes about 25 minutes, since it goes through the stages with every page and
small windows come and go meanwhile. `-PartsOnly` checks the parts alone in
half a minute. Neither opens a browser or looks at a real profile folder.
