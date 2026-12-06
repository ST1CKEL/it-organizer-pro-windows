using System.Diagnostics;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer;

// Only package-owned files are exchanged. An installed workspace, user-added files,
// ACLs and shortcuts stay at their existing paths, including in portable installations.
internal sealed class WindowsUpdatePackage : IDisposable
{
    const string Programs = "IT-Organizer-Pro/";
    static readonly string[] Members =
    [
        "LICENSE", "LIESMICH.md", "licenses/LICENSE", "licenses/NotoEmoji-OFL.txt",
        "licenses/SourceCodePro-LICENSE.md", "licenses/THIRD-PARTY-NOTICES.txt", "licenses/UnicodeFallback-OFL.txt",
        "BUILD-INFO.json", "build-status.json", Programs + "itop-key-export.exe", Programs + "itop-legacy-import.exe",
        Programs + "itop-team-crypto.exe", Programs + "Organizer.Backend.exe", Programs + WindowsUpdateInstaller.Frontend,
    ];
    readonly string programDir, docsDir, stage;
    readonly FileStream installLock;
    readonly List<(string Source, string Destination, string Backup, byte[] Hash)> files = [];
    bool keepBackup;
    public bool RollbackComplete { get; private set; }

    internal WindowsUpdatePackage(string frontend, string installedVersion)
    {
        programDir = Path.GetDirectoryName(Path.GetFullPath(frontend))!;
        CryptoStore.SafePath(programDir);
        // ZIP distributions keep metadata beside the program subdirectory. A client
        // copied out of its original package gets a private metadata directory instead.
        var parent = Directory.GetParent(programDir)?.FullName;
        docsDir = parent != null && Path.GetFileName(programDir).Equals("IT-Organizer-Pro", StringComparison.OrdinalIgnoreCase)
            && HasMetadata(parent, installedVersion) ? parent : Path.Combine(programDir, ".itop-release-info");
        if (docsDir != parent && Directory.Exists(docsDir) && !HasMetadata(docsDir, installedVersion))
            throw new IOException("Der Zielordner für die Paketinformationen ist bereits anderweitig belegt.");
        var lockPath = Path.Combine(programDir, ".itop-update.lock");
        CryptoStore.SafePath(lockPath);
        installLock = new FileStream(lockPath, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None, 4096,
            FileOptions.DeleteOnClose);
        stage = Path.Combine(programDir, ".itop-update-" + Guid.NewGuid().ToString("N"));
        try { Directory.CreateDirectory(stage); }
        catch { installLock.Dispose(); throw; }
    }

    static bool HasMetadata(string dir, string version)
    {
        var path = Path.Combine(dir, "build-status.json");
        CryptoStore.SafePath(path);
        if (!File.Exists(path) || new FileInfo(path).Length > 16384) return false;
        try
        {
            using var json = JsonDocument.Parse(File.ReadAllBytes(path));
            return json.RootElement.ValueKind == JsonValueKind.Object && Api.S(json.RootElement, "platform") == "windows-x64"
                && Api.S(json.RootElement, "version") == version;
        }
        catch (JsonException) { return false; }
    }

    public void Stage(byte[] zip, string version)
    {
        using var archive = new ZipArchive(new MemoryStream(zip, false), ZipArchiveMode.Read);
        const string prefix = "windows-x64/";
        // Exact comparison rejects duplicate names, ADS, symlinks, traversal and Win32
        // aliases. No filename supplied by the ZIP is used to construct a target path.
        if (archive.Entries.Count != Members.Length
            || !Members.Select(m => prefix + m).ToHashSet(StringComparer.Ordinal)
                .SetEquals(archive.Entries.Select(e => e.FullName)))
            throw new InvalidDataException("Das Update enthält unerwartete oder fehlende Paketdateien.");
        long total = 0;
        foreach (var member in Members)
        {
            var entry = archive.GetEntry(prefix + member)!;
            int unixType = (entry.ExternalAttributes >> 16) & 0xF000;
            if (unixType is not (0 or 0x8000) || (entry.ExternalAttributes & (int)FileAttributes.ReparsePoint) != 0
                || entry.Length is <= 0 or > 536870912 || (total += entry.Length) > 1073741824)
                throw new InvalidDataException("Ungültiger Dateityp oder unzulässige Paketgröße.");
            var isProgram = member.StartsWith(Programs, StringComparison.Ordinal);
            var target = isProgram ? Path.Combine(programDir, member[Programs.Length..]) : Path.Combine(docsDir, member);
            CryptoStore.SafePath(target);
            if (Directory.Exists(target)) throw new IOException($"Ein Verzeichnis belegt die Paketdatei {member}.");
            var number = files.Count.ToString(System.Globalization.CultureInfo.InvariantCulture);
            var staged = Path.Combine(stage, "new-" + number);
            using var contents = entry.Open();
            using var output = new FileStream(staged, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None);
            // Enforce limits on the actual inflated stream as well as the ZIP metadata.
            var buffer = new byte[81920];
            long remaining = entry.Length;
            while (remaining > 0)
            {
                var count = contents.Read(buffer, 0, (int)Math.Min(buffer.Length, remaining));
                if (count == 0) throw new InvalidDataException("Unvollständige Paketdatei.");
                output.Write(buffer, 0, count);
                remaining -= count;
            }
            if (contents.ReadByte() != -1) throw new InvalidDataException("Paketdatei überschreitet ihre deklarierte Größe.");
            output.Flush(true);
            output.Position = 0;
            var hash = SHA256.HashData(output);
            output.Close();
            if (isProgram && OperatingSystem.IsWindows())
            {
                var info = FileVersionInfo.GetVersionInfo(staged);
                if (info.ProductName != "IT-Organizer Pro" || info.ProductVersion != version)
                    throw new InvalidDataException($"Falsche Produktversion in {member}.");
            }
            if (member == "build-status.json")
            {
                using var status = JsonDocument.Parse(File.ReadAllBytes(staged));
                if (Api.S(status.RootElement, "version") != version || Api.S(status.RootElement, "platform") != "windows-x64")
                    throw new InvalidDataException("Die Paketinformationen passen nicht zur erwarteten Ausgabe.");
            }
            files.Add((staged, target, Path.Combine(stage, "old-" + number), hash));
        }
    }

    public void Apply(Action startNew)
    {
        var installed = new List<(string Target, string Backup, bool Existed)>();
        var newDirectories = new List<string>();
        var pins = new List<FileStream>();
        try
        {
            foreach (var (source, target, backup, hash) in files)
            {
                CryptoStore.SafePath(source);
                CryptoStore.SafePath(target);
                var directory = Path.GetDirectoryName(target)!;
                if (!Directory.Exists(directory)) { Directory.CreateDirectory(directory); newDirectories.Add(directory); }
                bool existed = File.Exists(target);
                if (existed) File.Replace(source, target, backup);
                else File.Move(source, target);
                installed.Add((target, backup, existed));
                // ReplaceFileW needs exclusive access to the replacement. Immediately
                // pin the final path against both writing and renaming before launching.
                var pin = File.OpenRead(target);
                pins.Add(pin);
                if (!SHA256.HashData(pin).SequenceEqual(hash))
                    throw new InvalidDataException("Eine vorbereitete Paketdatei wurde verändert.");
            }
            startNew();
        }
        catch (Exception failure)
        {
            foreach (var pin in pins) pin.Dispose();
            List<Exception> errors = [];
            foreach (var (target, backup, existed) in installed.AsEnumerable().Reverse())
            {
                try
                {
                    if (existed) File.Replace(backup, target, null);
                    else File.Delete(target);
                }
                catch (Exception e) { errors.Add(e); }
            }
            foreach (var dir in newDirectories.AsEnumerable().Reverse())
                try { if (!Directory.EnumerateFileSystemEntries(dir).Any()) Directory.Delete(dir); }
                catch (IOException) { }
            if (errors.Count != 0)
            {
                keepBackup = true;
                throw new IOException($"Die vorherige Version konnte nicht vollständig wiederhergestellt werden. Sicherung: {stage}. {failure.Message} {errors[0].Message}", failure);
            }
            RollbackComplete = true;
            throw;
        }
        finally { foreach (var pin in pins) pin.Dispose(); }
    }

    public void Dispose()
    {
        try
        {
            if (!keepBackup) Directory.Delete(stage, true);
        }
        catch (IOException) { /* A scanner can temporarily hold a staged file. */ }
        finally { installLock.Dispose(); }
    }
}
