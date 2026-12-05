using System.Diagnostics;

namespace Organizer;

public sealed partial class SystemLock(Workspace workspace) : IDisposable
{
    readonly CancellationTokenSource stop = new();
    readonly List<Process> children = [];
    readonly object transition = new();
    readonly TaskCompletionSource firstPlatformStatus = new(TaskCreationOptions.RunContinuationsAsynchronously);
    Task? platformWatcher;
    volatile bool sessionConnected,
        systemConnected,
        platformStarting,
        desktopLocked,
        suspended;

    public object Status() =>
        new
        {
            supported = OperatingSystem.IsLinux() || OperatingSystem.IsWindows() || OperatingSystem.IsMacOS(),
            sessionConnected,
            systemConnected,
            desktopLocked,
        };

    public void Unlock(string password, bool create)
    {
        if (platformStarting && !firstPlatformStatus.Task.Wait(TimeSpan.FromSeconds(2)))
            throw new InvalidOperationException("Der Sperrstatus der Sitzung wird ermittelt. Bitte erneut entsperren.");
        lock (transition)
        {
            if (desktopLocked || suspended)
                throw new InvalidOperationException("Desktop ist gesperrt. Zuerst die Sitzung entsperren.");
            workspace.Unlock(password, create);
        }
    }

    internal void SessionChanged(bool locked)
    {
        lock (transition)
        {
            desktopLocked = locked;
            if (locked) workspace.Lock();
        }
    }

    internal void PowerChanged(bool sleeping)
    {
        lock (transition)
        {
            suspended = sleeping;
            if (sleeping) workspace.Lock();
        }
    }

    public void Start()
    {
        if (OperatingSystem.IsWindows() || OperatingSystem.IsMacOS())
        {
            platformStarting = true;
            platformWatcher = Task.Run(WatchPlatform);
            return;
        }
        if (
            !OperatingSystem.IsLinux()
            || string.IsNullOrEmpty(Environment.GetEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS"))
        )
            return;
        _ = Watch(
            "--session",
            [
                "type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
                "type='signal',interface='org.gnome.ScreenSaver',member='ActiveChanged'",
            ],
            true
        );
        _ = Watch(
            "--system",
            [
                "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
                "type='signal',interface='org.freedesktop.login1.Session',member='Lock'",
            ],
            false
        );
    }

    async Task Watch(string bus, string[] rules, bool session)
    {
        while (!stop.IsCancellationRequested)
        {
            Process? process = null;
            try
            {
                var info = new ProcessStartInfo("/usr/bin/dbus-monitor")
                {
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                };
                info.ArgumentList.Add(bus);
                foreach (var rule in rules)
                    info.ArgumentList.Add(rule);
                process = Process.Start(info) ?? throw new IOException("D-Bus-Monitor fehlt.");
                lock (children)
                    children.Add(process);
                _ = process.StandardError.ReadToEndAsync(stop.Token);
                bool awaitingBoolean = false;
                while (await process.StandardOutput.ReadLineAsync(stop.Token) is { } line)
                {
                    if (session)
                        sessionConnected = true;
                    else
                        systemConnected = true;
                    if (line.StartsWith("signal "))
                    {
                        awaitingBoolean =
                            line.Contains("member=ActiveChanged")
                            || line.Contains("member=PrepareForSleep");
                        if (
                            line.Contains("member=Lock")
                            && line.Contains("interface=org.freedesktop.login1.Session")
                        )
                            workspace.Lock();
                    }
                    else if (awaitingBoolean && line.Trim().StartsWith("boolean "))
                    {
                        var active = line.Trim() == "boolean true";
                        if (session) SessionChanged(active);
                        else PowerChanged(active);
                        awaitingBoolean = false;
                    }
                }
            }
            catch (Exception) when (!stop.IsCancellationRequested) { }
            finally
            {
                var wasConnected = session ? sessionConnected : systemConnected;
                if (session)
                    sessionConnected = false;
                else
                    systemConnected = false;
                if (process is not null)
                {
                    lock (children)
                        children.Remove(process);
                    if (!process.HasExited)
                        process.Kill(true);
                    process.Dispose();
                }
                if (!stop.IsCancellationRequested && wasConnected)
                    workspace.Lock();
            }
            try
            {
                await Task.Delay(5000, stop.Token);
            }
            catch (OperationCanceledException)
            {
                break;
            }
        }
    }

    async Task WatchPlatform()
    {
        while (!stop.IsCancellationRequested)
        {
            try
            {
                if (OperatingSystem.IsWindows()) WatchWindowsSession();
                else await WatchMacSession();
            }
            catch (Exception ex) when (ex is IOException or System.ComponentModel.Win32Exception
                or DllNotFoundException or EntryPointNotFoundException or OperationCanceledException) { }
            finally
            {
                if ((sessionConnected || systemConnected) && !stop.IsCancellationRequested) workspace.Lock();
                sessionConnected = false;
                systemConnected = false;
                platformStarting = false;
                firstPlatformStatus.TrySetResult();
            }
            if (!stop.IsCancellationRequested)
            {
                try { await Task.Delay(5000, stop.Token); }
                catch (OperationCanceledException) { break; }
            }
        }
    }

    void PlatformReady()
    {
        sessionConnected = systemConnected = true;
        platformStarting = false;
        firstPlatformStatus.TrySetResult();
    }

    public void Dispose()
    {
        stop.Cancel();
        lock (children)
            foreach (var process in children)
            {
                try
                {
                    if (!process.HasExited)
                        process.Kill(true);
                }
                catch (InvalidOperationException) { }
            }
        platformWatcher?.GetAwaiter().GetResult();
    }
}
