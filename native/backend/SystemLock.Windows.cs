using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Organizer;

public sealed partial class SystemLock
{
    void WatchWindowsSession()
    {
        const uint SessionChange = 0x02B1, PowerBroadcast = 0x0218;
        var instance = Win32.GetModuleHandleW(null);
        var name = "ITOrganizerSessionMonitor-" + Guid.NewGuid().ToString("N");
        Win32.WindowProc procedure = (window, message, reason, parameter) =>
        {
            if (message == SessionChange)
            {
                // WTS notifies only for this process's logon session.
                if (reason is 2 or 4 or 7) SessionChanged(true); // console/remote disconnect, lock
                else if (reason == 8) SessionChanged(false);
                else if (reason is 1 or 3 && Win32.SessionLocked() is bool locked) SessionChanged(locked);
            }
            else if (message == PowerBroadcast)
            {
                if (reason == 4) PowerChanged(true); // PBT_APMSUSPEND
                else if (reason is 6 or 7 or 18) PowerChanged(false);
                return 1;
            }
            return Win32.DefWindowProcW(window, message, reason, parameter);
        };
        var cls = new Win32.WindowClass { Instance = instance, Name = name, Procedure = procedure };
        if (Win32.RegisterClassW(ref cls) == 0) throw new Win32Exception(Marshal.GetLastWin32Error());
        nint handle = 0, power = 0;
        bool session = false;
        try
        {
            handle = Win32.CreateWindowExW(0, name, "", 0, 0, 0, 0, 0, 0, 0, instance, 0);
            if (handle == 0) throw new Win32Exception(Marshal.GetLastWin32Error());
            session = Win32.WTSRegisterSessionNotification(handle, 0);
            power = Win32.RegisterSuspendResumeNotification(handle, 0);
            if (!session || power == 0) throw new Win32Exception(Marshal.GetLastWin32Error());
            if (Win32.SessionLocked() is bool locked) SessionChanged(locked);
            PowerChanged(false);
            PlatformReady();
            var thread = Win32.GetCurrentThreadId();
            using var cancel = stop.Token.Register(() => Win32.PostThreadMessageW(thread, 0x0012, 0, 0)); // WM_QUIT
            while (Win32.GetMessageW(out var message, 0, 0, 0) > 0) Win32.DispatchMessageW(ref message);
        }
        finally
        {
            if (power != 0) Win32.UnregisterSuspendResumeNotification(power);
            if (session) Win32.WTSUnRegisterSessionNotification(handle);
            if (handle != 0) Win32.DestroyWindow(handle);
            Win32.UnregisterClassW(name, instance);
            GC.KeepAlive(procedure);
        }
    }

    static class Win32
    {
        [UnmanagedFunctionPointer(CallingConvention.Winapi)]
        internal delegate nint WindowProc(nint window, uint message, nuint reason, nint parameter);

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        internal struct WindowClass
        {
            public uint Style;
            public WindowProc Procedure;
            public int ClassBytes, WindowBytes;
            public nint Instance, Icon, Cursor, Background, MenuName;
            public string Name;
        }

        [StructLayout(LayoutKind.Sequential)]
        internal struct Message
        {
            public nint Window;
            public uint Id;
            public nuint WParam;
            public nint LParam;
            public uint Time;
            public int X, Y;
            public uint Private;
        }

        internal static bool? SessionLocked()
        {
            // WTSINFOEXW on Windows x64: level 1 followed by the 8-byte-aligned
            // WTSINFOEX_LEVEL1_W union (session id, connection state, session flags).
            if (!WTSQuerySessionInformationW(0, -1, 25, out var buffer, out var length)) return null;
            try
            {
                if (length < 20 || Marshal.ReadInt32(buffer) != 1) return null;
                if (Marshal.ReadInt32(buffer, 12) == 4) return true; // WTSDisconnected
                return Marshal.ReadInt32(buffer, 16) switch { 0 => true, 1 => false, _ => null };
            }
            finally { WTSFreeMemory(buffer); }
        }

        [DllImport("kernel32", ExactSpelling = true, CharSet = CharSet.Unicode)]
        internal static extern nint GetModuleHandleW(string? module);
        [DllImport("kernel32")] internal static extern uint GetCurrentThreadId();
        [DllImport("user32", ExactSpelling = true, SetLastError = true)] internal static extern ushort RegisterClassW(ref WindowClass cls);
        [DllImport("user32", ExactSpelling = true, CharSet = CharSet.Unicode)] internal static extern bool UnregisterClassW(string name, nint instance);
        [DllImport("user32", ExactSpelling = true, CharSet = CharSet.Unicode, SetLastError = true)]
        internal static extern nint CreateWindowExW(uint ex, string cls, string title, uint style, int x, int y,
            int width, int height, nint parent, nint menu, nint instance, nint parameter);
        [DllImport("user32")] internal static extern bool DestroyWindow(nint window);
        [DllImport("user32", ExactSpelling = true)] internal static extern nint DefWindowProcW(nint window, uint msg, nuint w, nint l);
        [DllImport("user32", ExactSpelling = true)] internal static extern int GetMessageW(out Message msg, nint window, uint min, uint max);
        [DllImport("user32", ExactSpelling = true)] internal static extern nint DispatchMessageW(ref Message msg);
        [DllImport("user32", ExactSpelling = true)] internal static extern bool PostThreadMessageW(uint thread, uint msg, nuint w, nint l);
        [DllImport("user32", SetLastError = true)] internal static extern nint RegisterSuspendResumeNotification(nint window, uint flags);
        [DllImport("user32")] internal static extern bool UnregisterSuspendResumeNotification(nint token);
        [DllImport("wtsapi32", SetLastError = true)] internal static extern bool WTSRegisterSessionNotification(nint window, uint flags);
        [DllImport("wtsapi32")] internal static extern bool WTSUnRegisterSessionNotification(nint window);
        [DllImport("wtsapi32", ExactSpelling = true)] static extern bool WTSQuerySessionInformationW(nint server, int session,
            int infoClass, out nint buffer, out uint length);
        [DllImport("wtsapi32")] static extern void WTSFreeMemory(nint buffer);
    }
}
