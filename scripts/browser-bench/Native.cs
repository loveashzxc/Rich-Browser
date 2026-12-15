// What PowerShell is too slow for: following the window of a process that is
// just starting. It looks and never touches: no input, no focus, no messages
// beyond the empty one that asks whether a window answers, and the request to
// close that a window's own close button sends.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace BrowserBench {
    public sealed class StartupTrace {
        public int ProcessId;
        public long Created;
        /// The wall clock just before the process was created.
        public DateTime AskedUtc;
        /// Milliseconds from then; null when it did not happen in time.
        public double? ShownMs;
        public double? AnsweredMs;
        public string Window;
    }

    public static class Native {
        [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
        delegate bool EachWindow(IntPtr window, IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumWindows(EachWindow each, IntPtr data);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int processId);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr w, IntPtr l, uint flags, uint milliseconds, out IntPtr result);
        [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
        [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out int value, int size);
        [DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint flags);

        /// The screen and the machine stay awake until this process ends.
        public static void StayAwake() { SetThreadExecutionState(0x80000000u | 0x1u | 0x2u); }

        /// The largest real window of the process: on screen, not cloaked by
        /// the system and too big for a tooltip or a small notice. In both
        /// browsers the main window belongs to the process that was started.
        static IntPtr MainWindow(int processId) {
            var best = IntPtr.Zero; long area = 0;
            EnumWindows((window, _) => {
                int owner, cloaked; Rect at;
                GetWindowThreadProcessId(window, out owner);
                if (owner != processId || !IsWindowVisible(window) || IsIconic(window)) return true;
                if (DwmGetWindowAttribute(window, 14, out cloaked, 4) == 0 && cloaked != 0) return true;
                if (!GetWindowRect(window, out at)) return true;
                long width = at.Right - at.Left, height = at.Bottom - at.Top;
                if (width >= 400 && height >= 300 && width * height > area) { area = width * height; best = window; }
                return true;
            }, IntPtr.Zero);
            return best;
        }

        public static string WindowSize(int processId) {
            Rect at; var window = MainWindow(processId);
            if (window == IntPtr.Zero || !GetWindowRect(window, out at)) return null;
            return (at.Right - at.Left) + "x" + (at.Bottom - at.Top);
        }

        /// Starts the program and watches until its window is on screen and
        /// answers, or until `limitMs`.
        public static StartupTrace Start(string program, string arguments, int limitMs) {
            var trace = new StartupTrace();
            var how = new ProcessStartInfo(program, arguments) { UseShellExecute = false };
            trace.AskedUtc = DateTime.UtcNow;
            var clock = Stopwatch.StartNew();
            using (var process = Process.Start(how)) {
                trace.ProcessId = process.Id;
                trace.Created = process.StartTime.ToFileTimeUtc();
                while (clock.ElapsedMilliseconds < limitMs && !process.HasExited) {
                    var window = MainWindow(process.Id);
                    if (window != IntPtr.Zero) {
                        IntPtr result;
                        if (trace.ShownMs == null) trace.ShownMs = clock.Elapsed.TotalMilliseconds;
                        if (SendMessageTimeout(window, 0, IntPtr.Zero, IntPtr.Zero, 2, 100, out result) != IntPtr.Zero) {
                            trace.AnsweredMs = clock.Elapsed.TotalMilliseconds;
                            trace.Window = WindowSize(process.Id);
                            break;
                        }
                    }
                    Thread.Sleep(5);
                }
            }
            return trace;
        }

        /// Asks the window to close, as its own close button does.
        public static bool Close(int processId) {
            var window = MainWindow(processId);
            return window != IntPtr.Zero && PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
        }
    }
}
