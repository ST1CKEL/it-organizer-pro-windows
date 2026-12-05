using System.Security.Cryptography;
using System.Text;

namespace Organizer;

public sealed partial class Workspace
{
    readonly object backupWriter = new();
    sealed record BackupFailure(long RetryAt, string Error, Settings Plan);
    readonly Dictionary<string, BackupFailure> backupFailures = [];

    static string BackupDate(long seconds) => seconds is > 0 and <= 253402300799
        ? DateTimeOffset.FromUnixTimeSeconds(seconds).ToLocalTime().ToString("dd.MM.yyyy HH:mm") : "";

    Settings TeamSettings(TeamProfile profile)
    {
        var settings = Json.Clone(profile.BackupSettings ?? new Settings());
        settings.IdleMinutes = store!.Local.Settings.IdleMinutes;
        return settings;
    }

    static string BackupId(Guid? profile) => profile?.ToString("N") ?? "local";

    internal static bool SameBackupPlan(Settings left, Settings right) =>
        left.BackupDirectory == right.BackupDirectory && left.BackupPassphrase == right.BackupPassphrase
        && left.BackupRetention == right.BackupRetention && left.BackupHours == right.BackupHours;

    void ClearObsoleteBackupFailures(WorkspaceStore next)
    {
        if (backupFailures.Count == 0) return;
        foreach (var (id, failure) in backupFailures.ToArray())
        {
            var saved = id == "local" ? next.Local.Settings
                : next.Teams.FirstOrDefault(profile => BackupId(profile.Id) == id)?.BackupSettings;
            if (saved is null || !SameBackupPlan(failure.Plan, saved)) backupFailures.Remove(id);
        }
    }

    public string BackupError
    {
        get
        {
            lock (gate)
            {
                if (data is null) return "";
                var current = BackupId(selectedTeam?.Profile);
                if (backupFailures.TryGetValue(current, out var failure)) return failure.Error;
                return backupFailures.TryGetValue("local", out failure) ? failure.Error : "";
            }
        }
    }

    public void RequireBackupContext(string expected)
    {
        lock (gate)
        {
            Require();
            if (expected.Length > 0 && expected != BackupId(selectedTeam?.Profile))
                throw new InvalidOperationException("Der Arbeitsbereich wurde gewechselt. Sicherungsdialog erneut öffnen.");
        }
    }

    public void CheckExportPath(string path)
    {
        var full = Path.GetFullPath(path);
        if (full.Equals(DirectoryPath, StringComparison.OrdinalIgnoreCase)
            || full.StartsWith(DirectoryPath + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Exportziel außerhalb des internen Datenverzeichnisses wählen.");
    }

    public void ManualBackup(string path, string password, string expectedContext)
    {
        lock (backupWriter)
        {
            Guid? profile;
            int expectedGeneration;
            lock (gate)
            {
                RequireBackupContext(expectedContext);
                profile = selectedTeam?.Profile;
                expectedGeneration = generation;
            }
            WriteBackup(profile, expectedGeneration, path, password);
        }
    }

    public void RetryAutomaticBackups()
    {
        lock (gate)
        {
            Require();
            foreach (var id in new[] { "local", BackupId(selectedTeam?.Profile) })
                if (backupFailures.TryGetValue(id, out var failure)) backupFailures[id] = failure with { RetryAt = 0 };
        }
        AutomaticBackups();
    }

    public void AutomaticBackups()
    {
        if (!Monitor.TryEnter(backupWriter)) return;
        try
        {
            Guid? profile;
            int expectedGeneration;
            lock (gate)
            {
                if (data is null) return;
                expectedGeneration = generation;
                profile = selectedTeam?.Profile;
            }
            TryAutomaticBackup(null, expectedGeneration);
            if (profile.HasValue) TryAutomaticBackup(profile, expectedGeneration);
        }
        finally { Monitor.Exit(backupWriter); }
    }

    void TryAutomaticBackup(Guid? profile, int expectedGeneration)
    {
        Settings plan;
        lock (gate)
        {
            if (generation != expectedGeneration || data is null) return;
            plan = (profile.HasValue ? data : store!.Local).Settings;
        }
        try { WriteBackup(profile, expectedGeneration, null, null); }
        catch (Exception exception)
        {
            lock (gate)
            {
                if (generation != expectedGeneration || data is null) return;
                if (!SameBackupPlan(plan, (profile.HasValue ? data : store!.Local).Settings)) return;
                var name = profile.HasValue ? Profile(profile.Value).Name : "Lokaler Bestand";
                backupFailures[BackupId(profile)] = new(Environment.TickCount64 + 300000, name + " · " + exception.Message, plan);
            }
        }
    }

    void WriteBackup(Guid? profile, int expectedGeneration, string? path, string? password)
    {
        var automatic = path is null;
        var id = BackupId(profile);
        Settings plan;
        WorkspaceData copy;
        lock (gate)
        {
            if (generation != expectedGeneration || data is null)
            {
                if (automatic) return;
                throw new InvalidOperationException("Der Arbeitsbereich wurde gewechselt oder gesperrt.");
            }
            if (profile.HasValue)
            {
                if (selectedTeam?.Profile != profile)
                    throw new InvalidOperationException("Der Arbeitsbereich wurde gewechselt.");
                if (automatic && Profile(profile.Value).Revoked) return;
                DemandReadableTeam();
            }
            var source = profile.HasValue ? data : store!.Local;
            var settings = source.Settings;
            if (automatic)
            {
                if (settings.BackupDirectory.Length == 0)
                {
                    backupFailures.Remove(id);
                    return;
                }
                var due = backupFailures.TryGetValue(id, out var failure)
                    ? failure.RetryAt <= Environment.TickCount64
                    : DateTimeOffset.UtcNow.ToUnixTimeSeconds() - settings.LastAutomaticBackup >= settings.BackupHours * 3600L;
                if (!due) return;
            }
            plan = Json.Clone(settings);
            copy = Json.Clone(source);
        }

        // Portable backups carry the catalog and device lock interval, never another
        // workspace's schedule, backup passphrase or previous filesystem paths.
        copy.Settings = new Settings { IdleMinutes = plan.IdleMinutes };
        string prefix = "";
        if (automatic)
        {
            CheckExportPath(plan.BackupDirectory);
            CryptoStore.SafePath(plan.BackupDirectory);
            Directory.CreateDirectory(plan.BackupDirectory);
            var device = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(DirectoryPath)))[..16];
            prefix = profile.HasValue ? $"itop-auto-team-{device}-{id}-" : $"itop-auto-lokal-{device}-";
            path = Path.Combine(plan.BackupDirectory, prefix + DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfffffff")
                + "-" + Guid.NewGuid().ToString("N") + ".itbackup");
            password = plan.BackupPassphrase;
        }
        CryptoStore.Export(copy, path!, password!);

        lock (gate)
        {
            if (generation != expectedGeneration || data is null)
            {
                if (automatic) return;
                throw new InvalidOperationException("Sicherung geschrieben. Der Arbeitsbereich wurde vor der Statusaktualisierung gewechselt oder gesperrt.");
            }
            var next = Json.Clone(store!);
            var settings = profile.HasValue
                ? next.Teams.Single(team => team.Id == profile.Value).BackupSettings!
                : next.Local.Settings;
            if (automatic && !SameBackupPlan(plan, settings))
                return; // A new destination or passphrase still needs its first backup.
            settings.LastBackupPath = path!;
            settings.LastBackup = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            if (automatic) settings.LastAutomaticBackup = settings.LastBackup;
            SaveStore(next);
            if (profile.HasValue && selectedTeam?.Profile == profile)
                data.Settings = TeamSettings(Profile(profile.Value));
            catalogRevision++;
            if (automatic) backupFailures.Remove(id);
        }

        if (automatic)
        {
            // Keep the just-verified file even if the clock moved backwards.
            foreach (var old in Directory.GetFiles(plan.BackupDirectory, prefix + "*.itbackup")
                .Where(file => file != path).OrderDescending(StringComparer.Ordinal).Skip(plan.BackupRetention - 1))
            {
                CryptoStore.SafePath(old);
                File.Delete(old);
            }
        }
    }
}
