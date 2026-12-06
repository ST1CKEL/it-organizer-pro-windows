using System.IO.Compression;
using System.Text;
using System.Text.Json;

namespace Organizer;

internal static class WindowsUpdatePackageTests
{
    internal static void Run(string testDir)
    {
        const string app = "IT-Organizer-Pro";
        string[] names = ["LICENSE", "LIESMICH.md", "licenses/LICENSE", "licenses/NotoEmoji-OFL.txt",
            "licenses/SourceCodePro-LICENSE.md", "licenses/THIRD-PARTY-NOTICES.txt", "licenses/UnicodeFallback-OFL.txt",
            "BUILD-INFO.json", "build-status.json", app + "/itop-key-export.exe", app + "/itop-legacy-import.exe",
            app + "/itop-team-crypto.exe", app + "/Organizer.Backend.exe", app + "/IT-Organizer-Pro.exe"];
        var dest = Path.Combine(testDir, "portable with spaces");
        var program = Path.Combine(dest, app);
        var frontend = Path.Combine(program, "IT-Organizer-Pro.exe");
        var assembly = File.ReadAllBytes(typeof(Updates).Assembly.Location);
        byte[] Metadata(string v) => JsonSerializer.SerializeToUtf8Bytes(new { platform = "windows-x64", version = v });
        var before = new Dictionary<string, byte[]>();
        var next = new Dictionary<string, byte[]>();
        foreach (var name in names)
        {
            var path = Path.Combine(dest, name);
            before[name] = name == "build-status.json" ? Metadata("1.1.1") : Encoding.UTF8.GetBytes("prior " + name);
            next[name] = name == "build-status.json" ? Metadata(Updates.Current)
                : name.EndsWith(".exe") ? assembly : Encoding.UTF8.GetBytes("new " + name);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllBytes(path, before[name]);
        }
        var vault = Path.Combine(program, "workspace.itvault");
        File.WriteAllText(vault, "encrypted data placeholder");
        byte[] Archive(string? extra = null)
        {
            using var stream = new MemoryStream();
            using (var zip = new ZipArchive(stream, ZipArchiveMode.Create, true))
            {
                foreach (var (name, bytes) in next)
                {
                    using var output = zip.CreateEntry("windows-x64/" + name).Open();
                    output.Write(bytes);
                }
                if (extra != null) zip.CreateEntry(extra);
            }
            return stream.ToArray();
        }
        void Verify(Dictionary<string, byte[]> expected)
        {
            if (File.ReadAllText(vault) != "encrypted data placeholder" ||
                expected.Any(p => !p.Value.SequenceEqual(File.ReadAllBytes(Path.Combine(dest, p.Key)))))
                throw new Exception("Install or rollback did not preserve the expected files");
        }
        var original = Archive();
        foreach (var extra in new[] { "../workspace.itvault", "windows-x64/LICENSE" })
        {
            using var tx = new WindowsUpdatePackage(frontend, "1.1.1");
            try { tx.Stage(Archive(extra), Updates.Current); throw new Exception("Unexpected ZIP member accepted"); }
            catch (InvalidDataException) { }
        }
        using (var tx = new WindowsUpdatePackage(frontend, "1.1.1"))
        {
            try { using var other = new WindowsUpdatePackage(frontend, "1.1.1"); throw new Exception("Concurrent install accepted"); }
            catch (IOException) { }
            tx.Stage(original, Updates.Current);
            try { tx.Apply(() => throw new InvalidOperationException("test-start")); throw new Exception("Expected rollback"); }
            catch (InvalidOperationException e) when (e.Message == "test-start" && tx.RollbackComplete) { }
        }
        Verify(before);
        using (var tx = new WindowsUpdatePackage(frontend, "1.1.1"))
        {
            tx.Stage(original, Updates.Current);
            var stage = Directory.GetDirectories(program, ".itop-update-*").Single();
            File.WriteAllText(Path.Combine(stage, "new-8"), "altered content");
            try { tx.Apply(() => throw new Exception("Launched altered update")); throw new Exception("Expected hash rejection"); }
            catch (InvalidDataException) when (tx.RollbackComplete) { }
        }
        Verify(before);
        using (var tx = new WindowsUpdatePackage(frontend, "1.1.1"))
        {
            tx.Stage(original, Updates.Current);
            tx.Apply(() => Verify(next));
        }
        Verify(next);
        Console.WriteLine("PASS Windows installer: full archive, concurrent install, ZIP paths, hand-off integrity, rollback, preserved data");
    }
}
