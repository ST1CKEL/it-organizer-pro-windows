using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;

namespace Organizer;

// This is the interactive entry point of the separately downloaded, signed 1.1.1 upgrade assistant.
[SupportedOSPlatform("windows")]
internal static class LegacyUpdateLauncher
{
    const string Title = "IT-Organizer Pro – Update auf 1.1.2";
    const string SourceVersion = "1.1.1";

    public static bool IsRequested(string[] args)
    {
        if (args.Length != 0) return false;
        var name = Path.GetFileNameWithoutExtension(Environment.ProcessPath);
        const string prefix = "IT-Organizer-Update-1.1.2";
        // Browsers can append a numeric suffix to repeat downloads.
        return name != null && (name.Equals(prefix, StringComparison.OrdinalIgnoreCase)
            || (name.StartsWith(prefix + " (", StringComparison.OrdinalIgnoreCase)
                && name.EndsWith(')') && uint.TryParse(name.AsSpan(prefix.Length + 2, name.Length - prefix.Length - 3), out _)));
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    static extern int MessageBoxW(nint window, string text, string title, uint flags);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    static extern nint CommandLineToArgvW(string commandLine, out int count);
    [DllImport("kernel32.dll")]
    static extern nint LocalFree(nint allocated);

    static int Dialog(string text, uint flags) => MessageBoxW(0, text, Title, flags | 0x10000);

    static Process? FindOpenApp()
    {
        using var self = Process.GetCurrentProcess();
        var matches = new List<Process>();
        foreach (var proc in Process.GetProcessesByName("IT-Organizer-Pro"))
        {
            try
            {
                if (proc.SessionId == self.SessionId && proc.MainModule?.FileVersionInfo is { } info
                    && info.ProductName == "IT-Organizer Pro" && info.ProductVersion == SourceVersion)
                {
                    matches.Add(proc);
                    continue;
                }
            }
            catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException) { }
            proc.Dispose();
        }
        if (matches.Count == 1) return matches[0];
        foreach (var proc in matches) proc.Dispose();
        return null;
    }

    static string? WorkspaceFromCommandLine(string commandLine)
    {
        var argv = CommandLineToArgvW(commandLine, out var count);
        if (argv == 0) throw new IOException("Windows konnte den Arbeitsbereich der laufenden App nicht ermitteln.");
        try
        {
            string? Arg(int index) => Marshal.PtrToStringUni(Marshal.ReadIntPtr(argv, index * IntPtr.Size));
            if (count == 1) return null;
            if (count == 3 && Arg(1) == "--data-dir" && Arg(2) is string directory
                && Path.IsPathFullyQualified(directory) && Directory.Exists(directory)) return directory;
            throw new IOException("Der Arbeitsbereich der laufenden App konnte nicht eindeutig zugeordnet werden.");
        }
        finally { LocalFree(argv); }
    }

    static (Process Backend, string? Directory) LocateBackend(Process frontend, string frontendPath)
    {
        // The frontend passes its optional ITOP_DATA_DIR to its own backend as --data-dir.
        // Query only this direct child, preserving its workspace for the relaunched frontend.
        var locatorType = Type.GetTypeFromProgID("WbemScripting.SWbemLocator", throwOnError: true)!;
        dynamic locator = Activator.CreateInstance(locatorType)!;
        dynamic service = locator.ConnectServer(".", @"root\cimv2");
        var expected = Path.Combine(Path.GetDirectoryName(frontendPath)!, "Organizer.Backend.exe");
        string query = $"SELECT ProcessId, ExecutablePath, CommandLine FROM Win32_Process WHERE ParentProcessId={frontend.Id} AND Name='Organizer.Backend.exe'";
        foreach (dynamic row in service.ExecQuery(query))
        {
            string? path = row.Properties_.Item("ExecutablePath").Value;
            string? args = row.Properties_.Item("CommandLine").Value;
            if (!string.Equals(path, expected, StringComparison.OrdinalIgnoreCase) || string.IsNullOrEmpty(args)) continue;
            var directory = WorkspaceFromCommandLine(args);
            var backend = Process.GetProcessById(Convert.ToInt32(row.Properties_.Item("ProcessId").Value));
            if (string.Equals(backend.MainModule?.FileName, expected, StringComparison.OrdinalIgnoreCase))
                return (backend, directory);
            backend.Dispose();
        }
        throw new IOException("Das Backend der laufenden Version 1.1.1 wurde nicht gefunden. Bitte die App erneut öffnen.");
    }

    public static async Task<int> Run()
    {
        try
        {
            Process? found;
            while ((found = FindOpenApp()) == null)
                if (Dialog("Bitte öffne genau eine Instanz von IT-Organizer Pro 1.1.1. Klicke anschließend auf Wiederholen.", 0x35) != 4)
                    return 0;
            using var frontend = found;
            var appPath = frontend.MainModule!.FileName;
            var (child, dataDirectory) = LocateBackend(frontend, appPath);
            using var backend = child;
            if (Dialog($"Version 1.1.2 von kico-dev.de laden, prüfen und installieren?\n\n{appPath}\n\nDie App wird geschlossen und mit demselben Arbeitsbereich neu gestartet. Speichere vorher offene Änderungen.", 0x124) != 6)
                return 0;
            Environment.SetEnvironmentVariable("ITOP_DATA_DIR", dataDirectory);
            Environment.SetEnvironmentVariable("ITOP_BACKEND", null);
            Console.WriteLine("IT-Organizer Pro 1.1.2 wird heruntergeladen und geprüft. Dieses Fenster bitte geöffnet lassen.");
            await Updates.InstallTransition(appPath, async () =>
            {
                if (!frontend.HasExited && !frontend.CloseMainWindow())
                    throw new IOException("Die App konnte nicht geordnet geschlossen werden. Bitte offene Dialoge schließen und erneut versuchen.");
                using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));
                try { await Task.WhenAll(frontend.WaitForExitAsync(timeout.Token), backend.WaitForExitAsync(timeout.Token)); }
                catch (OperationCanceledException) { throw new IOException("Die laufende App hat sich nicht rechtzeitig geschlossen."); }
            });
            return 0;
        }
        catch (Exception e)
        {
            Dialog("Update abgebrochen.\n\n" + e.Message, 0x10);
            return 1;
        }
    }
}
