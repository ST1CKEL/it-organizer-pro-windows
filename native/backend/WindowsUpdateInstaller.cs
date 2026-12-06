using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Organizer;

internal static class WindowsUpdateInstaller
{
    internal const string Frontend = "IT-Organizer-Pro.exe";
    const string Backend = "Organizer.Backend.exe";
    const string HealthVariable = "ITOP_UPDATE_STARTUP";
    sealed record Request(int FrontendPid, int BackendPid, string Version, string Hash);
    static readonly TimeSpan ExitTimeout = TimeSpan.FromSeconds(45);

    internal static void CheckVersion(string frontend, string version)
    {
        CryptoStore.SafePath(frontend);
        if (!Path.GetFileName(frontend).Equals(Frontend, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Bitte die installierte IT-Organizer-Pro.exe auswählen.");
        var info = FileVersionInfo.GetVersionInfo(frontend);
        if (info.ProductName != "IT-Organizer Pro" || info.ProductVersion != version)
            throw new InvalidDataException($"Die gewählte Installation muss IT-Organizer Pro {version} sein.");
    }

    static string Image(Process process)
    {
        // Open a process handle while it is alive to bind both path validation and waiting
        // to the same process, even if Windows later recycles its numeric PID.
        _ = process.Handle;
        return process.MainModule?.FileName ?? throw new IOException("Prozesspfad ist nicht lesbar.");
    }

    static string CheckPair(Process gui, Process backend)
    {
        string frontend = Image(gui), installedBackend = Image(backend);
        if (!Path.GetFileName(frontend).Equals(Frontend, StringComparison.OrdinalIgnoreCase)
            || !Path.Combine(Path.GetDirectoryName(frontend)!, Backend).Equals(installedBackend, StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Oberfläche und Backend müssen aus demselben Programmordner laufen.");
        return frontend;
    }

    public static async Task StartWorker(int frontendPid, string version, string hash, string workspace, Func<bool> stillUnlocked)
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException();
        using var gui = Process.GetProcessById(frontendPid);
        using var backend = Process.GetCurrentProcess();
        CheckVersion(CheckPair(gui, backend), Updates.Current);
        var source = Image(backend);
        var cache = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "StickelbroeckLabs", "ITOrganizerProUpdater");
        CryptoStore.SafePath(cache);
        Directory.CreateDirectory(cache);
        using var input = File.OpenRead(source);
        var expected = SHA256.HashData(input);
        // Keep one verified copy outside of the running installation. A newer release
        // refreshes the same cache entry instead of accumulating executables.
        var worker = Path.Combine(cache, Backend);
        CryptoStore.SafePath(worker);
        if (!File.Exists(worker) || !SameFileHash(worker, expected))
        {
            var temp = Path.Combine(cache, Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                input.Position = 0;
                using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                    input.CopyTo(output);
                File.Move(temp, worker, true);
            }
            finally { File.Delete(temp); }
        }
        // Keep this handle through Process.Start so another writer cannot substitute the cache file.
        using var pinned = File.OpenRead(worker);
        if (!SHA256.HashData(pinned).SequenceEqual(expected))
            throw new InvalidDataException("Die Kopie des Update-Helfers ist beschädigt.");
        var start = new ProcessStartInfo(worker)
        {
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true,
            StandardInputEncoding = new UTF8Encoding(false), StandardOutputEncoding = Encoding.UTF8,
            WorkingDirectory = cache,
        };
        start.ArgumentList.Add("--update-worker");
        start.Environment["ITOP_DATA_DIR"] = workspace;
        using var child = Process.Start(start) ?? throw new IOException("Update-Helfer konnte nicht starten.");
        await child.StandardInput.WriteLineAsync(JsonSerializer.Serialize(new Request(frontendPid, backend.Id, version, hash)));
        using var limit = new CancellationTokenSource(TimeSpan.FromMinutes(7));
        var answer = await child.StandardOutput.ReadLineAsync(limit.Token);
        if (answer != "READY")
            throw new IOException(answer ?? "Update-Helfer wurde unerwartet beendet.");
        if (!stillUnlocked())
        {
            await child.StandardInput.WriteLineAsync("CANCEL");
            throw new InvalidOperationException("APP_LOCKED");
        }
        await child.StandardInput.WriteLineAsync("INSTALL");
        child.StandardInput.Close();
    }

    static bool SameFileHash(string path, byte[] digest)
    {
        using var file = File.OpenRead(path);
        return SHA256.HashData(file).SequenceEqual(digest);
    }

    public static async Task<int> RunWorker()
    {
        bool approved = false;
        try
        {
            if (!OperatingSystem.IsWindows() || !Console.IsInputRedirected || !Console.IsOutputRedirected)
                throw new InvalidOperationException("Bitte das Update in der App starten.");
            var request = JsonSerializer.Deserialize<Request>(await Console.In.ReadLineAsync() ?? "")
                ?? throw new InvalidDataException("Ungültiger Update-Auftrag.");
            using var gui = Process.GetProcessById(request.FrontendPid);
            using var backend = Process.GetProcessById(request.BackendPid);
            var frontend = CheckPair(gui, backend);
            await Updates.InstallFromChannel(frontend, Updates.Current, request.Version, request.Hash, async () =>
            {
                await Console.Out.WriteLineAsync("READY");
                await Console.Out.FlushAsync();
                if (await Console.In.ReadLineAsync().WaitAsync(ExitTimeout) != "INSTALL")
                    throw new OperationCanceledException();
                approved = true;
                await Task.WhenAll(gui.WaitForExitAsync(), backend.WaitForExitAsync()).WaitAsync(ExitTimeout);
            });
            return 0;
        }
        catch (Exception e)
        {
            if (approved && OperatingSystem.IsWindows()) MessageBoxW(0, e.Message, "IT-Organizer Pro – Update", 0x10);
            else { try { await Console.Out.WriteLineAsync(e.Message.ReplaceLineEndings(" ")); } catch (IOException) { } }
            return 1;
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    static extern int MessageBoxW(nint window, string text, string title, uint flags);

    static Process Launch(string frontend, string? healthToken = null)
    {
        var info = new ProcessStartInfo(frontend) { UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(frontend)! };
        info.Environment.Remove("ITOP_BACKEND");
        info.Environment.Remove(HealthVariable);
        if (healthToken != null) info.Environment[HealthVariable] = healthToken;
        return Process.Start(info) ?? throw new IOException("Die Anwendung konnte nicht gestartet werden.");
    }

    internal static void ConfirmStartup()
    {
        if (!OperatingSystem.IsWindows()) return;
        var token = Environment.GetEnvironmentVariable(HealthVariable);
        if (!Guid.TryParseExact(token, "N", out _)) return;
        Environment.SetEnvironmentVariable(HealthVariable, null);
        try { using var ready = EventWaitHandle.OpenExisting(@"Local\ITOrganizerPro-" + token); ready.Set(); }
        catch (WaitHandleCannotBeOpenedException) { }
    }

    static void LaunchAndCheck(string frontend)
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException();
        var token = Guid.NewGuid().ToString("N");
        using var ready = new EventWaitHandle(false, EventResetMode.ManualReset, @"Local\ITOrganizerPro-" + token);
        using var gui = Launch(frontend, token);
        var deadline = Stopwatch.StartNew();
        while (!gui.HasExited && deadline.Elapsed < ExitTimeout)
            if (ready.WaitOne(TimeSpan.FromMilliseconds(200))) return;
        if (!gui.HasExited)
        {
            gui.CloseMainWindow();
            if (!gui.WaitForExit(15000))
                throw new IOException("Die gestartete App antwortet nicht. Bitte vollständig schließen und die Update-Sicherung im Programmordner aufbewahren.");
        }
        throw new IOException("Die neue Version konnte ihren Arbeitsbereich beim Start nicht öffnen.");
    }

    internal static async Task Install(string frontend, byte[] zip, string from, string to, Func<Task> closeOldApp)
    {
        using var transaction = new WindowsUpdatePackage(frontend, from);
        transaction.Stage(zip, to);
        await closeOldApp();
        // Another process might have updated this directory during the download.
        CheckVersion(frontend, from);
        try
        {
            transaction.Apply(() => LaunchAndCheck(frontend));
        }
        catch when (transaction.RollbackComplete)
        {
            using var old = Launch(frontend);
            throw;
        }
    }
}
