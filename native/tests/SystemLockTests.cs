using System.Text.Json;

namespace Organizer;

public static class SystemLockTests
{
    public static async Task Run()
    {
        var directory = Path.Combine(Path.GetTempPath(), "itop-system-lock-" + Guid.NewGuid().ToString("N"));
        const string password = "session-test-passphrase";
        try
        {
            using var workspace = new Workspace(directory);
            using var monitor = new SystemLock(workspace);
            var api = new Api(workspace) { Monitor = monitor };
            int lockEvents = 0;
            workspace.Locked += () => lockEvents++;
            Task<object?> Unlock(bool create = false) => api.Call("unlock",
                JsonSerializer.SerializeToElement(new { password, create }, Json.Options));
            async Task CheckDenied()
            {
                try { await Unlock(); }
                catch (InvalidOperationException) when (!workspace.Unlocked) { return; }
                throw new Exception("System lock allowed unlocking while desktop was unavailable");
            }

            await Unlock(true);
            monitor.SessionChanged(true);
            if (workspace.Unlocked || lockEvents != 1) throw new Exception("Session lock missed open workspace");
            await CheckDenied();
            monitor.PowerChanged(true);
            monitor.SessionChanged(false);
            await CheckDenied();
            monitor.PowerChanged(false);
            if (workspace.Unlocked) throw new Exception("Resume reopened a locked workspace");
            await Unlock();
            var beforeSuspend = lockEvents;
            monitor.PowerChanged(true);
            if (workspace.Unlocked || lockEvents != beforeSuspend + 1) throw new Exception("Suspend missed open workspace");
            monitor.SessionChanged(true);
            monitor.PowerChanged(false);
            await CheckDenied();
            monitor.SessionChanged(false);
            if (workspace.Unlocked) throw new Exception("Session unlock reopened a locked workspace");
            await Unlock();
            Console.WriteLine("PASS desktop lock and suspend revoke access through the application, independently gate unlock, and require a fresh passphrase");
        }
        finally { if (Directory.Exists(directory)) Directory.Delete(directory, true); }
    }
}
