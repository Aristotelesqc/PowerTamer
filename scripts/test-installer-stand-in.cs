// Stands in for PowerTamer programs in test-installer.ps1, which copies it over an installed one.
//
// <seconds>      runs that long, then ends with code 7.
// lock           holds update.lock as a running program does, and never ends.
// hidden         the same, with the mutex of a core that has no window yet.
// late           the same, then gets its window after 8 seconds, and ends when asked to close it.
// core           the same as lock, with the window of a core that never answers.
// foreign        creates a PowerTamerCoreWindow without mutex or lock, and exits on WM_CLOSE.
// anything else  answers as pwrtmr: takes the next line of stand-in.txt beside this program, written
//                "<exit code> <text>", or "real" to pass the call to the pwrtmr.exe of the folder
//                above. The arguments are added to stand-in.log. Without the file, no core runs.
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;

static class StandIn
{
    delegate IntPtr WindowProc(IntPtr window, uint message, IntPtr wide, IntPtr late);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct WindowClass
    {
        public uint style;
        public WindowProc proc;
        public int classExtra, windowExtra;
        public IntPtr instance, icon, cursor, background;
        public string menu, name;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern ushort RegisterClassW(ref WindowClass windowClass);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr CreateWindowExW(uint extended, string name, string title, uint style, int x, int y,
        int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameter);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr DefWindowProcW(IntPtr window, uint message, IntPtr wide, IntPtr late);

    [StructLayout(LayoutKind.Sequential)]
    struct Message
    {
        public IntPtr window;
        public uint message;
        public IntPtr wide, late;
        public uint time;
        public int x, y;
    }

    [DllImport("user32.dll")]
    static extern int GetMessageW(out Message message, IntPtr window, uint first, uint last);

    [DllImport("user32.dll")]
    static extern IntPtr DispatchMessageW(ref Message message);

    [DllImport("user32.dll")]
    static extern bool IsWindow(IntPtr window);

    static readonly WindowProc Proc = DefWindowProcW;

    static int Main(string[] args)
    {
        string first = args.Length > 0 ? args[0] : "";
        int seconds;
        if (int.TryParse(first, out seconds))
        {
            Thread.Sleep(seconds * 1000);
            return 7;
        }
        if (first == "foreign")
        {
            var windowClass = new WindowClass { proc = Proc, name = "PowerTamerCoreWindow" };
            RegisterClassW(ref windowClass);
            IntPtr window = CreateWindowExW(0, windowClass.name, "", 0, 0, 0, 0, 0, IntPtr.Zero,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (window == IntPtr.Zero) return 1;
            Message message;
            while (GetMessageW(out message, IntPtr.Zero, 0, 0) > 0)
            {
                DispatchMessageW(ref message);
                if (!IsWindow(window)) return 0;
            }
            return 0;
        }
        if (first == "lock" || first == "hidden" || first == "late" || first == "core")
        {
            string data = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            using (var held = new FileStream(Path.Combine(data, @"PowerTamer\updates\update.lock"),
                FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.ReadWrite))
            using (Mutex mutex = first == "hidden" || first == "late" ? new Mutex(false, @"Local\PowerTamer.Core") : null)
            {
                if (first == "late") Thread.Sleep(8000);
                if (first == "late" || first == "core")
                {
                    var windowClass = new WindowClass { proc = Proc, name = "PowerTamerCoreWindow" };
                    RegisterClassW(ref windowClass);
                    IntPtr window = CreateWindowExW(0, windowClass.name, "", 0, 0, 0, 0, 0, IntPtr.Zero,
                        IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
                    if (window == IntPtr.Zero) return 1;
                    Message message;
                    while (first == "late" && GetMessageW(out message, IntPtr.Zero, 0, 0) > 0)
                    {
                        DispatchMessageW(ref message);
                        if (!IsWindow(window)) return 0;
                    }
                }
                // From here, messages are never read, so WM_CLOSE changes nothing.
                Thread.Sleep(Timeout.Infinite);
            }
        }

        string folder = AppDomain.CurrentDomain.BaseDirectory;
        string answers = Path.Combine(folder, "stand-in.txt");
        if (!File.Exists(answers))
        {
            Console.WriteLine("status=not_running");
            return 0;
        }
        File.AppendAllText(Path.Combine(folder, "stand-in.log"), string.Join(" ", args) + "\n");
        string[] lines = File.ReadAllLines(answers);
        File.WriteAllLines(answers, lines.Skip(1).ToArray());
        if (lines[0] == "real")
        {
            var real = Process.Start(new ProcessStartInfo(Path.Combine(folder, @"..\pwrtmr.exe"),
                string.Join(" ", args)) { UseShellExecute = false });
            real.WaitForExit();
            return real.ExitCode;
        }
        int space = lines[0].IndexOf(' ');
        Console.WriteLine(lines[0].Substring(space + 1));
        return int.Parse(lines[0].Substring(0, space));
    }
}
