using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

// con.exe read <pid> <file> | type <pid> <text> | close <pid>
public static class Con
{
    [StructLayout(LayoutKind.Sequential)] struct Coord { public short X, Y; }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public short L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct Info { public Coord Size, Cursor; public short Attributes; public Rect Window; public Coord Max; }
    [StructLayout(LayoutKind.Explicit, CharSet = CharSet.Unicode)] struct Key
    {
        [FieldOffset(0)] public short EventType;
        [FieldOffset(4)] public int Down;
        [FieldOffset(8)] public short Repeat;
        [FieldOffset(10)] public short VirtualKey;
        [FieldOffset(12)] public short Scan;
        [FieldOffset(14)] public char Char;
        [FieldOffset(16)] public int State;
    }
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool AttachConsole(int pid);
    [DllImport("kernel32.dll")] static extern bool FreeConsole();
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr p, uint d, uint f, IntPtr t);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetConsoleScreenBufferInfo(IntPtr h, out Info i);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool ReadConsoleOutputCharacterW(IntPtr h, StringBuilder b, int n, Coord c, out int r);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool WriteConsoleInputW(IntPtr h, Key[] k, int n, out int w);
    [DllImport("user32.dll", SetLastError = true)] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder b, int n);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int p);

    static IntPtr Open(string name) { return CreateFileW(name, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); }

    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);

    public static int Main(string[] a)
    {
        if (a[0] == "terminals")
        {
            EnumWindows(delegate(IntPtr h, IntPtr l)
            {
                var kind = new StringBuilder(100);
                GetClassNameW(h, kind, 100);
                if (kind.ToString() == "CASCADIA_HOSTING_WINDOW_CLASS") Console.WriteLine(h);
                return true;
            }, IntPtr.Zero);
            return 0;
        }
        if (a[0] == "x-terminal")
            return PostMessageW((IntPtr)long.Parse(a[1]), 0x112, (IntPtr)0xF060, IntPtr.Zero) ? 0 : 200 + Marshal.GetLastWin32Error();
        FreeConsole();
        if (!AttachConsole(int.Parse(a[1]))) return 100 + Marshal.GetLastWin32Error();
        if (a[0] == "read")
        {
            IntPtr output = Open("CONOUT$");
            Info info;
            if (!GetConsoleScreenBufferInfo(output, out info)) return 2;
            var text = new StringBuilder();
            text.AppendLine("[visible window: " + IsWindowVisible(GetConsoleWindow()) + "]");
            for (short y = 0; y <= info.Cursor.Y; y++)
            {
                var line = new StringBuilder(info.Size.X + 1);
                int read;
                ReadConsoleOutputCharacterW(output, line, info.Size.X, new Coord { X = 0, Y = y }, out read);
                text.AppendLine(line.ToString(0, Math.Min(read, line.Length)).TrimEnd());
            }
            File.WriteAllText(a[2], text.ToString(), new UTF8Encoding(false));
            return 0;
        }
        if (a[0] == "type")
        {
            IntPtr input = Open("CONIN$");
            foreach (char c in a[2] + "\r")
            {
                var keys = new Key[2];
                for (int i = 0; i < 2; i++) keys[i] = new Key { EventType = 1, Down = 1 - i, Repeat = 1, Char = c, VirtualKey = (short)(c == '\r' ? 13 : char.ToUpper(c)) };
                int written;
                if (!WriteConsoleInputW(input, keys, 2, out written)) return 3;
            }
            return 0;
        }
        IntPtr window = GetConsoleWindow();
        var name = new StringBuilder(100);
        GetClassNameW(window, name, 100);
        int owner;
        GetWindowThreadProcessId(window, out owner);
        string process = "?";
        try { process = System.Diagnostics.Process.GetProcessById(owner).ProcessName; } catch { }
        Console.WriteLine("close: window " + window + " class " + name + " process " + process);
        FreeConsole(); // Before the close, or this helper is ended too.
        // The X of the window sends WM_SYSCOMMAND with SC_CLOSE, which becomes WM_CLOSE.
        bool sent = a[0] == "x" ? PostMessageW(window, 0x112, (IntPtr)0xF060, IntPtr.Zero) : PostMessageW(window, 0x10, IntPtr.Zero, IntPtr.Zero);
        return sent ? 0 : 200 + Marshal.GetLastWin32Error();
    }
}
