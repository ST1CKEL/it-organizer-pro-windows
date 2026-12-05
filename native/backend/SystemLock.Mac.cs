using System.Diagnostics;

namespace Organizer;

public sealed partial class SystemLock
{
    async Task WatchMacSession()
    {
        var info = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "itop-session-watch"))
        {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardInput = true,
            RedirectStandardError = true,
        };
        using var observer = Process.Start(info) ?? throw new IOException("Sitzungsüberwachung konnte nicht starten.");
        try
        {
            _ = observer.StandardError.ReadToEndAsync(stop.Token);
            while (await observer.StandardOutput.ReadLineAsync(stop.Token) is { } signal)
            {
                switch (signal)
                {
                    case "locked": SessionChanged(true); break;
                    case "unlocked": SessionChanged(false); break;
                    case "sleep": PowerChanged(true); break;
                    case "wake": PowerChanged(false); break;
                    case "ready": PlatformReady(); break;
                }
            }
        }
        finally
        {
            observer.StandardInput.Close();
            try { if (!observer.HasExited) observer.Kill(); }
            catch (InvalidOperationException) { }
            await observer.WaitForExitAsync();
        }
    }
}
