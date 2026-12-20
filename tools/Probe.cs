// PulseBench external probe: measures a contender from outside its process.
// Nothing here trusts the app: launch timing comes from the screen, memory and
// CPU from the kernel for the whole process tree, GPU memory from PDH, and
// responsiveness from the window's own message queue. The probe runs on
// worker threads of a console host; it owns no window.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace PulseBench
{
    /// <summary>Win32 entry points the probe needs.</summary>
    public static class Native
    {
        public delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
        [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
        [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }

        [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lp);
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
        [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr h);
        [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
        [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
        [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(
            IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
        [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
        [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
        [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
        [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out int value, int size);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] public static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
        [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] public static extern bool BitBlt(
            IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, uint rop);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateDIBSection(
            IntPtr dc, byte[] bmi, uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
        [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
        [DllImport("kernel32.dll")] public static extern bool GetProcessTimes(
            IntPtr h, out long created, out long exited, out long kernel, out long user);
        [DllImport("psapi.dll")] public static extern bool GetProcessMemoryInfo(IntPtr h, ref MemoryCounters c, uint size);
        [DllImport("kernel32.dll")] public static extern bool GetProcessHandleCount(IntPtr h, out uint count);
        [DllImport("kernel32.dll")] public static extern bool GetProcessIoCounters(IntPtr h, out IoCounters c);
        [DllImport("kernel32.dll")] public static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint pid);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern bool Process32FirstW(IntPtr s, ref ProcessEntry e);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern bool Process32NextW(IntPtr s, ref ProcessEntry e);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr CreateWaitableTimerExW(
            IntPtr attrs, string name, uint flags, uint access);
        [DllImport("kernel32.dll")] public static extern bool SetWaitableTimer(
            IntPtr timer, ref long due, int period, IntPtr routine, IntPtr arg, bool resume);
        [DllImport("kernel32.dll")] public static extern uint WaitForSingleObject(IntPtr h, uint ms);

        /// <summary>IO_COUNTERS: operation counts and bytes moved by the process (disk, network and devices).</summary>
        [StructLayout(LayoutKind.Sequential)]
        public struct IoCounters
        {
            /// <summary>Operation counts.</summary>
            public ulong ReadOps, WriteOps, OtherOps;
            /// <summary>Bytes transferred.</summary>
            public ulong ReadBytes, WriteBytes, OtherBytes;
        }

        /// <summary>PROCESS_MEMORY_COUNTERS_EX2 (Windows 10 21H2 and later).</summary>
        [StructLayout(LayoutKind.Sequential)]
        public struct MemoryCounters
        {
            /// <summary>Structure size in, page faults out.</summary>
            public uint Cb, PageFaultCount;
            /// <summary>Byte counts as the kernel reports them.</summary>
            public UIntPtr PeakWorkingSet, WorkingSet, QuotaPeakPaged, QuotaPaged, QuotaPeakNonPaged, QuotaNonPaged;
            /// <summary>Commit, private commit and private working set, in bytes.</summary>
            public UIntPtr PagefileUsage, PeakPagefileUsage, PrivateUsage, PrivateWorkingSet;
            /// <summary>Shared commit in bytes.</summary>
            public ulong SharedCommitUsage;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        public struct ProcessEntry
        {
            /// <summary>Structure size in, then the process id.</summary>
            public uint Size, Usage, Pid;
            public IntPtr HeapId;
            public uint ModuleId, Threads, ParentPid;
            public int PriorityBase;
            public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string ExeFile;
        }
    }

    /// <summary>
    /// Waits with a high-resolution waitable timer (about 0.5 ms), so timing
    /// does not round up to the 15.6 ms scheduler tick. One per thread.
    /// </summary>
    public sealed class Ticker : IDisposable
    {
        readonly IntPtr timer = Native.CreateWaitableTimerExW(IntPtr.Zero, null, 0x2, 0x1F0003);

        /// <summary>Blocks this worker thread for about ms milliseconds.</summary>
        public void Wait(double ms)
        {
            long due = -(long)(ms * 10000);
            if (timer == IntPtr.Zero || !Native.SetWaitableTimer(timer, ref due, 0, IntPtr.Zero, IntPtr.Zero, false))
            {
                var spin = Stopwatch.StartNew();
                while (spin.Elapsed.TotalMilliseconds < ms) Thread.Yield();
                return;
            }
            Native.WaitForSingleObject(timer, 0xFFFFFFFF);
        }

        public void Dispose() { if (timer != IntPtr.Zero) Native.CloseHandle(timer); }
    }

    /// <summary>One measurement of the whole process tree.</summary>
    public sealed class Sample
    {
        public double T;               // seconds since the monitor started
        public string Phase = "";
        public int Processes;
        /// <summary>CPU time over wall time, of the whole machine (all cores = 100), unscaled.</summary>
        public double CpuPercent;
        /// <summary>
        /// Task Manager's CPU column: CpuPercent scaled by the processors' current speed against base
        /// speed ("% Processor Performance"), so a boosted or throttled CPU reads as Task Manager shows it.
        /// </summary>
        public double TaskCpuPercent = double.NaN;
        /// <summary>Task Manager's GPU column: the busiest single GPU engine for the tree, in percent.</summary>
        public double GpuPercent = double.NaN;
        public double PrivateWsMb;     // Task Manager's "Memory" column, summed over the tree
        public double WorkingSetMb;    // private + shared pages resident
        public double CommitMb;        // private bytes committed: the real cost, also when minimised
        /// <summary>Threads, handles and page faults (cumulative) summed over the tree.</summary>
        public long Threads, Handles, PageFaults;
        /// <summary>Cumulative CPU time of the tree in seconds, and cumulative I/O bytes read and written.</summary>
        public double CpuSeconds, IoReadMb, IoWriteMb;
        public double GpuDedicatedMb = double.NaN;
        public double GpuSharedMb = double.NaN;
        public double GpuEnginePercent = double.NaN;
        public double UiLatencyMs = double.NaN; // WM_NULL round trip, NaN when not probed
    }

    /// <summary>Window lookup and synthetic input.</summary>
    public static class Win
    {
        /// <summary>The largest visible, titled, uncloaked top-level window of one process.</summary>
        public static IntPtr MainWindow(int pid)
        {
            IntPtr best = IntPtr.Zero;
            long bestArea = 0;
            Native.EnumWindows((h, _) =>
            {
                uint owner;
                Native.GetWindowThreadProcessId(h, out owner);
                if (owner != pid || !Native.IsWindowVisible(h) || Native.GetWindowTextLength(h) == 0) return true;
                int cloaked;
                if (Native.DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0) return true;
                Native.RECT r;
                Native.GetClientRect(h, out r);
                long area = (long)(r.R - r.L) * (r.B - r.T);
                if (area > bestArea) { bestArea = area; best = h; }
                return true;
            }, IntPtr.Zero);
            return best;
        }

        /// <summary>Client area in screen coordinates: x, y, width, height.</summary>
        public static int[] ClientRect(IntPtr h)
        {
            Native.RECT r;
            Native.GetClientRect(h, out r);
            var p = new Native.POINT();
            Native.ClientToScreen(h, ref p);
            return new[] { p.X, p.Y, r.R - r.L, r.B - r.T };
        }

        /// <summary>Brings the window to the front (the Alt tap lifts the foreground lock).</summary>
        public static void Front(IntPtr h)
        {
            if (Native.IsIconic(h)) Native.ShowWindow(h, 9);
            Native.keybd_event(0x12, 0, 0, UIntPtr.Zero);
            Native.keybd_event(0x12, 0, 2, UIntPtr.Zero);
            Native.SetForegroundWindow(h);
        }

        /// <summary>Presses and releases one virtual key, with Ctrl and Shift if asked.</summary>
        public static void Key(byte vk, bool ctrl, bool shift)
        {
            if (ctrl) Native.keybd_event(0x11, 0, 0, UIntPtr.Zero);
            if (shift) Native.keybd_event(0x10, 0, 0, UIntPtr.Zero);
            Native.keybd_event(vk, 0, 0, UIntPtr.Zero);
            Native.keybd_event(vk, 0, 2, UIntPtr.Zero);
            if (shift) Native.keybd_event(0x10, 0, 2, UIntPtr.Zero);
            if (ctrl) Native.keybd_event(0x11, 0, 2, UIntPtr.Zero);
        }

        /// <summary>Moves the pointer to a point of the client area (fractions of its size).</summary>
        public static void Point(IntPtr h, double fx, double fy)
        {
            int[] c = ClientRect(h);
            Native.SetCursorPos(c[0] + (int)(c[2] * fx), c[1] + (int)(c[3] * fy));
        }

        /// <summary>Clicks at a point of the client area (fractions of its size).</summary>
        public static void Click(IntPtr h, double fx, double fy)
        {
            Point(h, fx, fy);
            Native.mouse_event(0x02, 0, 0, 0, UIntPtr.Zero);
            Native.mouse_event(0x04, 0, 0, 0, UIntPtr.Zero);
        }

        /// <summary>One wheel step at the pointer; negative scrolls down. 120 is one notch.</summary>
        public static void Wheel(int delta) { Native.mouse_event(0x0800, 0, 0, delta, UIntPtr.Zero); }

        /// <summary>UI-thread round trip in ms (WM_NULL); 1000 when the window does not answer within 1 s.</summary>
        public static double Ping(IntPtr h)
        {
            var sw = Stopwatch.StartNew();
            IntPtr result;
            IntPtr ok = Native.SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 0x2, 1000, out result);
            return ok == IntPtr.Zero ? 1000.0 : sw.Elapsed.TotalMilliseconds;
        }

        /// <summary>Asks the window to close, as its close button does.</summary>
        public static void Close(IntPtr h) { Native.PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); }
    }

    /// <summary>Reads a screen region as composed by DWM: what the person actually sees.</summary>
    public sealed class Grabber : IDisposable
    {
        readonly int w, h;
        readonly IntPtr screen, mem, bitmap, old, bits;

        public Grabber(int width, int height)
        {
            w = Math.Max(1, width);
            h = Math.Max(1, height);
            var bmi = new byte[40];
            BitConverter.GetBytes(40).CopyTo(bmi, 0);
            BitConverter.GetBytes(w).CopyTo(bmi, 4);
            BitConverter.GetBytes(-h).CopyTo(bmi, 8);
            BitConverter.GetBytes((short)1).CopyTo(bmi, 12);
            BitConverter.GetBytes((short)32).CopyTo(bmi, 14);
            screen = Native.GetDC(IntPtr.Zero);
            mem = Native.CreateCompatibleDC(screen);
            bitmap = Native.CreateDIBSection(screen, bmi, 0, out bits, IntPtr.Zero, 0);
            old = Native.SelectObject(mem, bitmap);
        }

        int[] previous;

        /// <summary>Sampled pixels that differ from the previous grab.</summary>
        public int Changed { get; private set; }

        /// <summary>
        /// Whether the last grab changed more than a blinking text caret can (a caret is one or two
        /// pixels wide), so a focused text box does not keep a still window from counting as still.
        /// </summary>
        public bool Moved { get { return Changed > Math.Max(48, w * h / 3000); } }

        /// <summary>Copies the region at (x, y); returns a content hash and the distinct colours seen (max 64).</summary>
        public ulong Grab(int x, int y, out int colours)
        {
            Native.BitBlt(mem, 0, 0, w, h, screen, x, y, 0x00CC0020);
            var px = new int[w * h];
            Marshal.Copy(bits, px, 0, px.Length);
            ulong hash = 1469598103934665603UL;
            var seen = new HashSet<int>();
            int changed = 0;
            for (int i = 0; i < px.Length; i += 3)
            {
                hash = (hash ^ (uint)px[i]) * 1099511628211UL;
                if (seen.Count < 64) seen.Add(px[i] & 0xFFFFFF);
                if (previous != null && previous[i] != px[i]) changed++;
            }
            Changed = previous == null ? int.MaxValue : changed;
            previous = px;
            colours = seen.Count;
            return hash;
        }

        /// <summary>Saves the last grab as a 32-bit BMP (for the text-rendering comparison).</summary>
        public void Save(string path)
        {
            var px = new byte[w * h * 4];
            Marshal.Copy(bits, px, 0, px.Length);
            using (var f = System.IO.File.Create(path))
            {
                var head = new byte[54];
                head[0] = (byte)'B';
                head[1] = (byte)'M';
                BitConverter.GetBytes(54 + px.Length).CopyTo(head, 2);
                BitConverter.GetBytes(54).CopyTo(head, 10);
                BitConverter.GetBytes(40).CopyTo(head, 14);
                BitConverter.GetBytes(w).CopyTo(head, 18);
                BitConverter.GetBytes(-h).CopyTo(head, 22);
                BitConverter.GetBytes((short)1).CopyTo(head, 26);
                BitConverter.GetBytes((short)32).CopyTo(head, 28);
                f.Write(head, 0, 54);
                f.Write(px, 0, px.Length);
            }
        }

        public void Dispose()
        {
            Native.SelectObject(mem, old);
            Native.DeleteObject(bitmap);
            Native.DeleteDC(mem);
            Native.ReleaseDC(IntPtr.Zero, screen);
        }
    }

    /// <summary>Launch timing taken from the screen, not from the app.</summary>
    public sealed class LaunchResult
    {
        public int Pid;
        public double WindowMs = double.NaN;  // CreateProcess -> visible titled window
        public double PaintMs = double.NaN;   // -> client area shows real content (>= 12 colours)
        public double ReadyMs = double.NaN;   // -> content last changed before 500 ms of stillness
        public double PrivateWsMb, CommitMb;  // tree memory once ready
        /// <summary>How far the launch got; names the failed stage when ReadyMs is NaN.</summary>
        public string Stage = "no window";
    }

    /// <summary>Starts a contender and times it from the screen.</summary>
    public static class Launcher
    {
        /// <summary>Starts the exe and watches the screen until its window is still for 500 ms.</summary>
        public static LaunchResult Run(ProcessStartInfo info, int timeoutMs)
        {
            var result = new LaunchResult();
            var sw = Stopwatch.StartNew();
            var proc = Process.Start(info);
            result.Pid = proc.Id;
            IntPtr hwnd = IntPtr.Zero;
            Grabber grab = null;
            ulong last = 0;
            double lastChange = 0;
            using (var tick = new Ticker())
                try
                {
                    while (sw.ElapsedMilliseconds < timeoutMs && !proc.HasExited)
                    {
                        if (hwnd == IntPtr.Zero)
                        {
                            hwnd = Win.MainWindow(proc.Id);
                            if (hwnd == IntPtr.Zero) { tick.Wait(1); continue; }
                            result.WindowMs = sw.Elapsed.TotalMilliseconds;
                            result.Stage = "window, client area under 64 px";
                        }
                        int[] c = Win.ClientRect(hwnd);
                        if (c[2] < 64 || c[3] < 64) { tick.Wait(1); continue; }
                        if (grab == null)
                        {
                            grab = new Grabber(Math.Min(c[2], 640), Math.Min(c[3], 480));
                            result.Stage = "window, under 12 colours";
                        }
                        int colours;
                        ulong hash = grab.Grab(c[0], c[1], out colours);
                        double now = sw.Elapsed.TotalMilliseconds;
                        if (double.IsNaN(result.PaintMs) && colours >= 12)
                        {
                            result.PaintMs = now;
                            result.Stage = "content, never still 500 ms";
                        }
                        if (hash != last && grab.Moved) { last = hash; lastChange = now; }
                        else if (!double.IsNaN(result.PaintMs) && now - lastChange >= 500) { result.ReadyMs = lastChange; break; }
                        tick.Wait(2);
                    }
                }
                finally { if (grab != null) grab.Dispose(); }
            if (proc.HasExited && double.IsNaN(result.ReadyMs))
                result.Stage = "exited with code " + proc.ExitCode + " after " + result.Stage;
            Sample s = Tree.Measure(proc.Id, null);
            result.PrivateWsMb = s.PrivateWsMb;
            result.CommitMb = s.CommitMb;
            return result;
        }
    }

    /// <summary>The process and every descendant (WebView2, .NET hosts, helpers).</summary>
    public static class Tree
    {
        /// <summary>The root pid and all live descendants.</summary>
        public static List<int> Pids(int root) { return Pids(root, null); }

        /// <summary>The root pid and all live descendants; fills threads per pid when a map is given.</summary>
        public static List<int> Pids(int root, Dictionary<int, uint> threads)
        {
            var parent = new Dictionary<int, int>();
            IntPtr snap = Native.CreateToolhelp32Snapshot(2, 0);
            var e = new Native.ProcessEntry { Size = (uint)Marshal.SizeOf(typeof(Native.ProcessEntry)) };
            if (Native.Process32FirstW(snap, ref e))
                do
                {
                    parent[(int)e.Pid] = (int)e.ParentPid;
                    if (threads != null) threads[(int)e.Pid] = e.Threads;
                } while (Native.Process32NextW(snap, ref e));
            Native.CloseHandle(snap);
            var tree = new List<int>();
            if (!parent.ContainsKey(root)) return tree;
            tree.Add(root);
            for (int i = 0; i < tree.Count; i++)
                foreach (var kv in parent)
                    if (kv.Value == tree[i] && kv.Key != tree[i] && !tree.Contains(kv.Key)) tree.Add(kv.Key);
            return tree;
        }

        /// <summary>Memory of the tree; its total CPU time (100 ns units) goes to cpu[0] when given.</summary>
        public static Sample Measure(int root, long[] cpu)
        {
            var s = new Sample();
            long ticks = 0;
            var threads = new Dictionary<int, uint>();
            List<int> pids = Pids(root, threads);
            foreach (int pid in pids)
            {
                IntPtr h = Native.OpenProcess(0x1000 | 0x0010, false, (uint)pid);
                if (h == IntPtr.Zero) continue;
                var m = new Native.MemoryCounters { Cb = (uint)Marshal.SizeOf(typeof(Native.MemoryCounters)) };
                if (Native.GetProcessMemoryInfo(h, ref m, m.Cb))
                {
                    s.PrivateWsMb += (ulong)m.PrivateWorkingSet / 1048576.0;
                    s.WorkingSetMb += (ulong)m.WorkingSet / 1048576.0;
                    s.CommitMb += (ulong)m.PrivateUsage / 1048576.0;
                    s.PageFaults += m.PageFaultCount;
                }
                long c0, c1, k, u;
                if (Native.GetProcessTimes(h, out c0, out c1, out k, out u)) ticks += k + u;
                uint handles;
                if (Native.GetProcessHandleCount(h, out handles)) s.Handles += handles;
                Native.IoCounters io;
                if (Native.GetProcessIoCounters(h, out io))
                {
                    s.IoReadMb += io.ReadBytes / 1048576.0;
                    s.IoWriteMb += io.WriteBytes / 1048576.0;
                }
                uint t;
                if (threads.TryGetValue(pid, out t)) s.Threads += t;
                Native.CloseHandle(h);
                s.Processes++;
            }
            if (cpu != null) cpu[0] = ticks;
            s.CpuSeconds = ticks / 1e7;
            return s;
        }
    }

    /// <summary>GPU memory and engine use per process tree from PDH (the counters Task Manager reads).</summary>
    public sealed class Gpu : IDisposable
    {
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhOpenQueryW(string src, IntPtr user, out IntPtr q);
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhAddEnglishCounterW(
            IntPtr q, string path, IntPtr user, out IntPtr c);
        [DllImport("pdh.dll")] static extern int PdhCollectQueryData(IntPtr q);
        [DllImport("pdh.dll", CharSet = CharSet.Unicode)] static extern int PdhGetFormattedCounterArrayW(
            IntPtr c, uint fmt, ref uint size, out uint count, IntPtr items);
        [DllImport("pdh.dll")] static extern int PdhCloseQuery(IntPtr q);
        [DllImport("pdh.dll")] static extern int PdhGetFormattedCounterValue(IntPtr c, uint fmt, IntPtr type, out CounterValue v);

        /// <summary>PDH_FMT_COUNTERVALUE read as a double.</summary>
        [StructLayout(LayoutKind.Explicit)]
        struct CounterValue
        {
            [FieldOffset(0)] public uint Status;
            [FieldOffset(8)] public double Value;
        }

        readonly IntPtr query, dedicated, shared, engine, performance;

        /// <summary>Current processor speed over base speed (1.0 = base), from the last Fill; 1.0 until read.</summary>
        public double SpeedRatio = 1.0;

        public Gpu()
        {
            PdhOpenQueryW(null, IntPtr.Zero, out query);
            PdhAddEnglishCounterW(query, @"\GPU Process Memory(*)\Dedicated Usage", IntPtr.Zero, out dedicated);
            PdhAddEnglishCounterW(query, @"\GPU Process Memory(*)\Shared Usage", IntPtr.Zero, out shared);
            PdhAddEnglishCounterW(query, @"\GPU Engine(*)\Utilization Percentage", IntPtr.Zero, out engine);
            PdhAddEnglishCounterW(query, @"\Processor Information(_Total)\% Processor Performance", IntPtr.Zero, out performance);
            PdhCollectQueryData(query);
        }

        /// <summary>Fills the GPU fields of the sample for the given pids and refreshes SpeedRatio.</summary>
        public void Fill(Sample s, List<int> pids)
        {
            if (PdhCollectQueryData(query) != 0) return;
            var keys = pids.ConvertAll(p => "pid_" + p + "_");
            s.GpuDedicatedMb = Sum(dedicated, keys) / 1048576.0;
            s.GpuSharedMb = Sum(shared, keys) / 1048576.0;
            s.GpuEnginePercent = Sum(engine, keys);
            s.GpuPercent = BusiestEngine(engine, keys);
            CounterValue v;
            if (PdhGetFormattedCounterValue(performance, 0x200, IntPtr.Zero, out v) == 0 && v.Status == 0 && v.Value > 0)
                SpeedRatio = v.Value / 100.0;
        }

        /// <summary>Per engine (adapter, physical GPU, engine index), the tree's summed use; the highest one.</summary>
        static double BusiestEngine(IntPtr counter, List<string> keys)
        {
            var perEngine = new Dictionary<string, double>();
            ForEach(counter, keys, (name, value) =>
            {
                int at = name.IndexOf("_luid_", StringComparison.Ordinal);
                string id = at < 0 ? name : name.Substring(at);
                double sum;
                perEngine.TryGetValue(id, out sum);
                perEngine[id] = sum + value;
            });
            if (perEngine.Count == 0) return double.NaN;
            double best = 0;
            foreach (double v in perEngine.Values) best = Math.Max(best, v);
            return Math.Min(100.0, best);
        }

        /// <summary>
        /// Sum over the tree's instances. NaN (not measured) when the counter has no instance for any of
        /// the pids: Windows creates GPU instances only for processes that opened a GPU device, so a
        /// missing instance is not proof of zero use.
        /// </summary>
        static double Sum(IntPtr counter, List<string> keys)
        {
            double total = 0;
            int seen = 0;
            bool ok = ForEach(counter, keys, (name, value) => { total += value; seen++; });
            return ok && seen > 0 ? total : double.NaN;
        }

        /// <summary>Calls visit for every instance that belongs to one of the pids; false when PDH has no data.</summary>
        static bool ForEach(IntPtr counter, List<string> keys, Action<string, double> visit)
        {
            uint size = 0, count;
            PdhGetFormattedCounterArrayW(counter, 0x200, ref size, out count, IntPtr.Zero);
            if (size == 0) return false;
            IntPtr buf = Marshal.AllocHGlobal((int)size);
            try
            {
                if (PdhGetFormattedCounterArrayW(counter, 0x200, ref size, out count, buf) != 0) return false;
                int stride = IntPtr.Size == 8 ? 24 : 16;  // name pointer + PDH_FMT_COUNTERVALUE
                for (int i = 0; i < count; i++)
                {
                    IntPtr item = buf + i * stride;
                    string name = Marshal.PtrToStringUni(Marshal.ReadIntPtr(item));
                    if (name == null || !keys.Exists(k => name.StartsWith(k, StringComparison.Ordinal))) continue;
                    visit(name, BitConverter.Int64BitsToDouble(Marshal.ReadInt64(item, IntPtr.Size + 8)));
                }
            }
            finally { Marshal.FreeHGlobal(buf); }
            return true;
        }

        /// <summary>Closes the PDH query.</summary>
        public void Dispose() { PdhCloseQuery(query); }
    }

    /// <summary>Background sampler: tree memory and CPU every interval, GPU every second, UI latency on request.</summary>
    public sealed class Monitor
    {
        readonly int root;
        readonly int intervalMs;
        readonly List<Sample> samples = new List<Sample>();
        volatile string phase = "start";
        volatile bool running;
        Thread thread;
        public IntPtr Window = IntPtr.Zero;
        public volatile bool PingWindow;

        public Monitor(int rootPid, int intervalMs) { root = rootPid; this.intervalMs = intervalMs; }
        public string Phase { get { return phase; } set { phase = value; } }

        public void Start()
        {
            running = true;
            thread = new Thread(Loop) { IsBackground = true, Priority = ThreadPriority.AboveNormal };
            thread.Start();
        }

        /// <summary>Stops sampling and returns every sample taken.</summary>
        public List<Sample> Stop()
        {
            running = false;
            if (thread != null) thread.Join(5000);
            lock (samples) return new List<Sample>(samples);
        }

        /// <summary>The most recent sample, or null before the first.</summary>
        public Sample Latest() { lock (samples) return samples.Count == 0 ? null : samples[samples.Count - 1]; }

        void Loop()
        {
            var clock = Stopwatch.StartNew();
            var cpu = new long[1];
            Tree.Measure(root, cpu);
            long lastCpu = cpu[0];
            double lastT = 0, lastGpu = -1;
            int cores = Environment.ProcessorCount;
            using (var tick = new Ticker())
            using (var gpu = new Gpu())
                while (running)
                {
                    tick.Wait(intervalMs);
                    double t = clock.Elapsed.TotalSeconds;
                    Sample s = Tree.Measure(root, cpu);
                    if (s.Processes == 0) break;
                    s.T = t;
                    s.Phase = phase;
                    s.CpuPercent = (cpu[0] - lastCpu) / ((t - lastT) * 1e7 * cores) * 100.0;
                    lastCpu = cpu[0];
                    lastT = t;
                    if (t - lastGpu >= 1.0) { gpu.Fill(s, Tree.Pids(root)); lastGpu = t; }
                    s.TaskCpuPercent = Math.Min(100.0, s.CpuPercent * gpu.SpeedRatio);
                    if (PingWindow && Window != IntPtr.Zero) s.UiLatencyMs = Win.Ping(Window);
                    lock (samples) samples.Add(s);
                }
        }
    }

    /// <summary>Visual update timing while input is applied: frame pacing, stalls and blank flashes.</summary>
    public sealed class Pacing
    {
        public int Updates;            // distinct frames seen in the region
        public int Blank;              // frames with almost no content (a flash or an empty viewport)
        public double FirstResponseMs = double.NaN; // first input -> first visual change
        public List<double> Gaps = new List<double>(); // ms between visual updates
        public double DurationS;

        /// <summary>
        /// Runs the step every stepMs for the given seconds while another thread records every change in
        /// the central region of the window.
        /// </summary>
        public static Pacing Watch(IntPtr hwnd, Action step, double stepMs, double seconds)
        {
            var pacing = new Pacing();
            int[] c = Win.ClientRect(hwnd);
            int w = Math.Min(c[2] / 2, 480), h = Math.Min(c[3] / 2, 360);
            int x = c[0] + (c[2] - w) / 2, y = c[1] + (c[3] - h) / 2;
            var clock = Stopwatch.StartNew();
            double firstInput = double.NaN;
            bool active = true;
            var watcher = new Thread(() => Record(pacing, clock, x, y, w, h, () => active, () => firstInput))
            { IsBackground = true, Priority = ThreadPriority.Highest };
            watcher.Start();
            using (var tick = new Ticker())
            {
                tick.Wait(50);
                var run = Stopwatch.StartNew();
                firstInput = clock.Elapsed.TotalMilliseconds;
                while (run.Elapsed.TotalSeconds < seconds)
                {
                    step();
                    tick.Wait(stepMs);
                }
                pacing.DurationS = run.Elapsed.TotalSeconds;
                tick.Wait(300);
            }
            active = false;
            watcher.Join(2000);
            return pacing;
        }

        static void Record(Pacing pacing, Stopwatch clock, int x, int y, int w, int h, Func<bool> active, Func<double> input)
        {
            using (var grab = new Grabber(w, h))
            {
                int colours;
                ulong last = grab.Grab(x, y, out colours);
                double lastUpdate = double.NaN;
                while (active())
                {
                    ulong hash = grab.Grab(x, y, out colours);
                    double now = clock.Elapsed.TotalMilliseconds;
                    if (hash == last) continue;
                    last = hash;
                    pacing.Updates++;
                    if (colours <= 2) pacing.Blank++;
                    if (double.IsNaN(pacing.FirstResponseMs) && !double.IsNaN(input())) pacing.FirstResponseMs = now - input();
                    if (!double.IsNaN(lastUpdate)) pacing.Gaps.Add(now - lastUpdate);
                    lastUpdate = now;
                }
            }
        }

        /// <summary>
        /// Runs one action and times the window: [first visual change, last change before stillMs of
        /// stillness], in ms; NaN when nothing changed.
        /// </summary>
        public static double[] Settle(IntPtr hwnd, Action action, int stillMs, int timeoutMs)
        {
            int[] c = Win.ClientRect(hwnd);
            using (var grab = new Grabber(Math.Min(c[2], 960), Math.Min(c[3], 720)))
            {
                int colours;
                ulong last = grab.Grab(c[0], c[1], out colours);
                var clock = Stopwatch.StartNew();
                action();
                double first = double.NaN, change = 0;
                while (clock.ElapsedMilliseconds < timeoutMs)
                {
                    ulong hash = grab.Grab(c[0], c[1], out colours);
                    double now = clock.Elapsed.TotalMilliseconds;
                    if (hash != last && grab.Moved) { last = hash; change = now; if (double.IsNaN(first)) first = now; }
                    else if (now - change >= stillMs) break;
                }
                return new[] { first, double.IsNaN(first) ? double.NaN : change };
            }
        }

        /// <summary>Saves the client area as a BMP.</summary>
        public static void Snapshot(IntPtr hwnd, string path)
        {
            int[] c = Win.ClientRect(hwnd);
            using (var grab = new Grabber(c[2], c[3]))
            {
                int colours;
                grab.Grab(c[0], c[1], out colours);
                grab.Save(path);
            }
        }
    }
}
