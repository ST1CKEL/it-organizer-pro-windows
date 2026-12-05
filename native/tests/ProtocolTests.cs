using System.Diagnostics;
using System.Text;
using System.Text.Json;

namespace Organizer;

public static class ProtocolTests
{
    public const string Master = "ui-test-passphrase-only";
    // Test executable only: malformed response, followed by an observable stdin EOF.
    public static async Task FaultBackend(string directory)
    {
        Console.InputEncoding = new UTF8Encoding(false); Console.OutputEncoding = new UTF8Encoding(false);
        while (await Console.In.ReadLineAsync() is { } line)
        {
            using var request = JsonDocument.Parse(line);
            var root = request.RootElement;
            if (root.GetProperty("method").GetString() == "fault-response")
            { await Console.Out.WriteLineAsync("{invalid-json"); continue; }
            object result = root.GetProperty("method").GetString() == "status"
                ? new { workspace = new { exists = false, unlocked = false, catalogRevision = 0 } }
                : new { context = new { id = "local", shared = false }, servers = Array.Empty<object>(), credentials = Array.Empty<object>() };
            await Console.Out.WriteLineAsync(Json.Write(new { id = root.GetProperty("id"), ok = true, result }));
        }
        File.WriteAllText(Path.Combine(directory, "backend-eof.json"), "{\"stdinClosed\":true}");
    }
    public static void CreateSearchFixture(string directory)
    {
        Directory.CreateDirectory(directory);
        if (Directory.EnumerateFileSystemEntries(directory).Any()) throw new IOException("Fixture directory must be empty.");
        using var workspace = new Workspace(directory);
        var data = new WorkspaceData();
        var note = string.Concat(Enumerable.Repeat("Baureihe mit regelmäßiger Wartung, dokumentiert im Rechenzentrum. ", 32));
        for (var i = 0; i < 3000; i++)
        {
            data.Servers.Add(new() { Id = $"server-{i}", Name = $"REVIEW-{i:D4}", Host = $"host{i}.example.test", Project = "Benchmark",
                Notes = [new() { Title = "Handbuch", Text = note + (i % 10 == 0 ? " alphaz" : " alpha") }] });
        }
        workspace.Replace(data, "search-benchmark-test-only");
    }

    public static object CreateLargeFixture(string directory)
    {
        Directory.CreateDirectory(directory);
        if (Directory.EnumerateFileSystemEntries(directory).Any()) throw new IOException("Fixture directory must be empty.");
        using var workspace = new Workspace(directory);
        workspace.Unlock(Master, true);
        var data = new WorkspaceData();
        var server = new Server { Id = "large-wire-server", Name = "Große Dokumentation", Host = "192.0.2.60", Protocol = "HTTPS" };
        data.Servers.Add(server);
        for (var i = 0; i < 80; i++) server.Notes.Add(new() { Id = "note-" + i, Title = "Dokumentation " + i });
        for (var i = 0; i < 20000; i++) data.Audit.Add(new(1700000000, server.Id, "Fixture", "read", "ok", ""));
        data.Credentials.Add(new() { Name = "Artificial private login", Secret = "large-rpc-secret-must-stay-private", ServerId = server.Id });
        var remaining = 39_800_000 - JsonSerializer.SerializeToUtf8Bytes(data, Json.Options).Length;
        foreach (var note in server.Notes)
        {
            var length = Math.Min(500000, remaining);
            note.Text = new string('D', length); remaining -= length;
        }
        if (remaining != 0) throw new Exception("Fixture cannot fit note limits.");
        workspace.Change(d => { d.Servers = data.Servers; d.Audit = data.Audit; d.Credentials = data.Credentials; return true; });
        var bytes = JsonSerializer.SerializeToUtf8Bytes(workspace.Snapshot(), Json.Options).Length;
        if (bytes <= 40_000_000 || bytes >= Protocol.NativeFrameLimit) throw new Exception("Fixture must cross the former response limit.");
        return new { plaintextBytes = 39_800_000, snapshotBytes = bytes, notes = server.Notes.Count };
    }

    public static async Task Run()
    {
        var count = 0;
        void Check(bool value, string name)
        {
            if (!value) throw new Exception("Protocol: " + name);
            Console.WriteLine("PASS protocol " + name); count++;
        }
        using (var reader = new BoundedLineReader(new StringReader("one\r\ntwo\n\nfinal"), 100))
        {
            Check(await reader.Read(default) == "one" && await reader.Read(default) == "two" && await reader.Read(default) == ""
                && await reader.Read(default) == "final" && await reader.Read(default) is null,
                "coalesced frames, CRLF, empty frames and unterminated EOF preserve boundaries");
        }
        using (var reader = new BoundedLineReader(new ChunkReader("Grüße € 漢字 🔑\r\nnext\n", 1), 100))
            Check(await reader.Read(default) == "Grüße € 漢字 🔑" && await reader.Read(default) == "next", "fragmented Unicode and split CRLF remain unchanged");
        var input = new ChunkReader(new string('x', 200000) + "\nnext\n", 8192);
        using (var reader = new BoundedLineReader(input, 200000))
            Check((await reader.Read(default))?.Length == 200000 && await reader.Read(default) == "next" && input.Calls < 30,
                "large frames use buffered reads without losing the following request");
        using (var reader = new BoundedLineReader(new StringReader("123456\n"), 5))
        {
            try { await reader.Read(default); throw new Exception("Oversized frame accepted"); }
            catch (InvalidDataException) { Check(true, "oversized input is rejected"); }
            try { await reader.Read(default); throw new Exception("Failed reader reused"); }
            catch (InvalidOperationException) { Check(true, "failed reader cannot resume in the middle of a frame"); }
        }
        using (var cancel = new CancellationTokenSource(30))
        using (var reader = new BoundedLineReader(new WaitingReader(), 100))
        {
            try { await reader.Read(cancel.Token); throw new Exception("Cancelled read accepted"); }
            catch (OperationCanceledException) { Check(true, "stalled input observes cancellation"); }
        }
        var directory = Path.Combine(Path.GetTempPath(), "itop-protocol-" + Guid.NewGuid().ToString("N"));
        try
        {
            var fixture = JsonSerializer.SerializeToElement(CreateLargeFixture(directory), Json.Options);
            Check(fixture.GetProperty("snapshotBytes").GetInt32() > 40_000_000, "valid encrypted vault produces a normal view over the old 40 MB limit");
            var start = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "Organizer.Backend" + (OperatingSystem.IsWindows() ? ".exe" : "")))
            {
                UseShellExecute = false, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false), StandardOutputEncoding = new UTF8Encoding(false)
            };
            start.ArgumentList.Add("--data-dir"); start.ArgumentList.Add(directory);
            start.Environment["DOTNET_ROOT"] = new DirectoryInfo(Path.GetDirectoryName(typeof(object).Assembly.Location)!).Parent!.Parent!.Parent!.FullName;
            using var process = Process.Start(start)!;
            var stderr = process.StandardError.ReadToEndAsync();
            using var responses = new BoundedLineReader(process.StandardOutput, Protocol.NativeFrameLimit);
            var serial = 0;
            async Task<JsonElement> Call(string method, object args)
            {
                var id = ++serial;
                await process.StandardInput.WriteLineAsync(Json.Write(new { id, method, args }));
                while (true)
                {
                    var line = await responses.Read(default).WaitAsync(TimeSpan.FromSeconds(30)) ?? throw new Exception("Backend exited");
                    using var document = JsonDocument.Parse(line);
                    if (!document.RootElement.TryGetProperty("id", out var got) || got.GetInt32() != id) continue;
                    if (!document.RootElement.GetProperty("ok").GetBoolean()) throw new Exception(document.RootElement.GetRawText());
                    return document.RootElement.GetProperty("result").Clone();
                }
            }
            try
            {
                var snapshot = await Call("unlock", new { password = Master });
                Check(!snapshot.GetRawText().Contains("large-rpc-secret-must-stay-private"), "large views still omit credential secrets");
                var server = snapshot.GetProperty("servers")[0].Deserialize<Server>(Json.Options)!;
                server.Purpose = "Edited through a real large native request";
                var wire = Json.Write(new { server });
                Check(wire.Length > 5_000_000, "server edit crosses the former native request limit");
                await Call("save-server", new { server });
                await Call("lock", new { });
                snapshot = await Call("unlock", new { password = Master });
                Check(snapshot.GetProperty("servers")[0].GetProperty("purpose").GetString() == server.Purpose
                    && snapshot.GetProperty("servers")[0].GetProperty("notes").EnumerateArray().Select(n => n.GetProperty("text").GetString()!.Length).Sum() == server.Notes.Sum(n => n.Text.Length),
                    "large save and view survive encrypted lock/reopen without losing documentation");
                process.StandardInput.Close();
                await process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(10));
                Check(process.ExitCode == 0, "buffered native backend closes cleanly after stdin EOF");
            }
            finally
            {
                if (!process.HasExited) { process.Kill(true); await process.WaitForExitAsync(); }
                var errors = await stderr;
                if (process.ExitCode != 0) Console.Error.WriteLine(errors);
            }
        }
        finally { if (Directory.Exists(directory)) Directory.Delete(directory, true); }
        Console.WriteLine($"{count} protocol checks passed.");
    }
    sealed class ChunkReader(string value, int size) : StringReader(value)
    {
        public int Calls { get; private set; }
        public override ValueTask<int> ReadAsync(Memory<char> buffer, CancellationToken token = default)
        { Calls++; return base.ReadAsync(buffer[..Math.Min(buffer.Length, size)], token); }
    }
    sealed class WaitingReader : TextReader
    {
        public override async ValueTask<int> ReadAsync(Memory<char> buffer, CancellationToken token = default)
        { await Task.Delay(Timeout.Infinite, token); return 0; }
    }
}
