using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using Organizer;

if (OperatingSystem.IsWindows() && LegacyUpdateLauncher.IsRequested(args))
{
    Environment.ExitCode = await LegacyUpdateLauncher.Run();
    return;
}

// JSON-RPC is UTF-8 on every platform, independently of the Windows console code page.
Console.InputEncoding = new UTF8Encoding(false);
Console.OutputEncoding = new UTF8Encoding(false);

if (args is ["--update-worker"])
{
    Environment.ExitCode = await WindowsUpdateInstaller.RunWorker();
    return;
}
if (args.Length == 2 && args[0] == "--mcp")
{
    await Protocol.McpClient(args[1]);
    return;
}
if (args.Length != 0 && (args.Length != 2 || args[0] != "--data-dir"))
{
    Console.Error.WriteLine("Ungültige Startparameter.");
    Environment.ExitCode = 1;
    return;
}
var directory =
    args.Length == 2
        ? args[1]
        : Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "StickelbroeckLabs",
            "ITOrganizerProNative"
        );
try
{
    using var workspace = new Workspace(directory);
    using var broker = new Broker(workspace);
    using var monitor = new SystemLock(workspace);
    var api = new Api(workspace) { Broker = broker, Monitor = monitor };
    workspace.Locked = () =>
    {
        broker.RevokeAll();
        api.ClearPreviews();
        try
        {
            Console.Out.WriteLine(Json.Write(new { notification = "locked" }));
        }
        catch (IOException) { }
    };
    workspace.ContextChanged = () =>
    {
        broker.RevokeAll(); api.ClearPreviews();
        try { Console.Out.WriteLine(Json.Write(new { notification = "workspace-changed" })); }
        catch (IOException) { }
    };
    broker.Start();
    monitor.Start();
    using var stop = new CancellationTokenSource();
    var ticker = Task.Run(async () =>
    {
        while (!stop.IsCancellationRequested)
        {
            try
            {
                await Task.Delay(1000, stop.Token);
                api.Tick();
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (Exception) { }
        }
    });
    var writerGate = new SemaphoreSlim(1);
    var operations = new System.Collections.Concurrent.ConcurrentDictionary<Guid, Task>();
    Task ordered = Task.CompletedTask;
    async Task Respond(JsonElement root, int? expectedGeneration = null)
    {
        var id = root.TryGetProperty("id", out var value)
            ? value.Clone()
            : JsonSerializer.SerializeToElement<object?>(null);
        string response;
        bool healthCheck = false;
        try
        {
            if (expectedGeneration is { } expected && workspace.Generation != expected)
                throw new InvalidOperationException(workspace.Unlocked ? "APP_CONTEXT_CHANGED" : "APP_LOCKED");
            var input = root.TryGetProperty("args", out var a)
                ? a
                : JsonSerializer.SerializeToElement(new { });
            var result = await api.Call(Api.S(root, "method"), input);
            healthCheck = Api.S(root, "method") == "status";
            response = Json.Write(
                new
                {
                    id,
                    ok = true,
                    result,
                }
            );
        }
        catch (Exception e)
        {
            var error =
                e is OperationCanceledException ? "Vorgang abgebrochen oder Zeitlimit erreicht."
                : e is KeyNotFoundException or NullReferenceException
                || e is InvalidOperationException && e.Message.Contains("Sequence")
                    ? "Eintrag fehlt oder ist ungültig."
                : e.Message;
            response = Json.Write(
                new
                {
                    id,
                    ok = false,
                    error,
                }
            );
        }
        await writerGate.WaitAsync();
        try
        {
            await Console.Out.WriteLineAsync(response);
            if (healthCheck) WindowsUpdateInstaller.ConfirmStartup();
        }
        finally
        {
            writerGate.Release();
        }
    }
    using var requests = new BoundedLineReader(Console.In, Protocol.NativeFrameLimit);
    while (await requests.Read(CancellationToken.None) is { } line)
    {
        using var request = JsonDocument.Parse(line);
        var root = request.RootElement.Clone();
        var method = Api.S(root, "method");
        var orderedRequest = method.StartsWith("team-", StringComparison.Ordinal) && method != "team-select"
            || workspace.Shared && method is not ("status" or "snapshot" or "lock" or "activity" or "ssh-io" or "vnc-io" or "ssh-resize"
                or "remote-close" or "approve" or "revoke" or "team-select");
        var concurrentControl = method is "team-select" or "approve";
        // Network and read-only preview operations run concurrently. Mutations retain request order.
        if (
            orderedRequest || concurrentControl || method
            is "ssh-open"
                or "vnc-open"
                or "host-scan"
                or "ssh-test"
                or "check-update"
                or "download-update"
                or "install-update"
                or "mcp-test"
                or "preview-backup"
                or "preview-previous"
                or "preview-import"
        )
        {
            if (operations.Count >= 6 && !concurrentControl)
            {
                await Console.Out.WriteLineAsync(
                    Json.Write(
                        new
                        {
                            id = root.GetProperty("id"),
                            ok = false,
                            error = "Zu viele laufende Netzwerkvorgänge.",
                        }
                    )
                );
                continue;
            }
            var job = Guid.NewGuid();
            var generation = workspace.Generation;
            var previous = ordered;
            var task = Task.Run(async () => { if (orderedRequest) await previous; await Respond(root, generation); });
            if (orderedRequest) ordered = task;
            operations[job] = task;
            _ = task.ContinueWith(completed => operations.TryRemove(job, out var removed));
        }
        else
            await Respond(root);
    }
    workspace.Lock();
    stop.Cancel();
    await ticker;
}
catch (Exception e)
{
    Console.Error.WriteLine("Backend konnte nicht gestartet werden: " + e.Message);
    Environment.ExitCode = 1;
}

namespace Organizer
{
    public static class Protocol
    {
        // A valid 40 MB vault plus RPC/context/formatted view metadata fits here.
        // Native input counts UTF-16 characters; serialized backend JSON is ASCII.
        public const int NativeFrameLimit = 56_000_000;
        public static async Task<string> ReadBounded(
            TextReader reader,
            int max,
            CancellationToken token
        )
        {
            var text = new StringBuilder();
            var buffer = new char[8192];
            int length;
            while ((length = await reader.ReadAsync(buffer, token)) > 0)
            {
                if (text.Length + length > max)
                    throw new InvalidDataException("Antwort überschreitet das Größenlimit.");
                text.Append(buffer, 0, length);
            }
            return text.ToString();
        }

        public static async Task McpClient(string path)
        {
            CryptoStore.SafePath(path);
            var profile = JsonDocument.Parse(File.ReadAllText(path)).RootElement;
            using var requests = new BoundedLineReader(Console.In, 100000);
            while (await requests.Read(CancellationToken.None) is { } line)
            {
                using var doc = JsonDocument.Parse(line);
                var r = doc.RootElement;
                if (!r.TryGetProperty("id", out var id))
                    continue;
                try
                {
                    await using var pipe = new NamedPipeClientStream(
                        ".",
                        Api.S(profile, "pipe"),
                        PipeDirection.InOut,
                        PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly
                    );
                    using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(3));
                    await pipe.ConnectAsync(3000, timeout.Token);
                    await using var writer = new StreamWriter(
                        pipe,
                        new UTF8Encoding(false),
                        4096,
                        true
                    )
                    {
                        AutoFlush = true,
                    };
                    using var reader = new StreamReader(pipe, Encoding.UTF8, false, 4096, true);
                    using var responses = new BoundedLineReader(reader, 200000);
                    await writer.WriteLineAsync(
                        Json.Write(
                            new
                            {
                                id = Api.S(profile, "id"),
                                token = Api.S(profile, "token"),
                                request = r,
                            }
                        )
                    );
                    var response = JsonDocument
                        .Parse(
                            await responses.Read(timeout.Token)
                                ?? throw new IOException("Broker hat die Verbindung beendet.")
                        )
                        .RootElement;
                    if (Api.B(response, "ok"))
                        await Console.Out.WriteLineAsync(
                            response.GetProperty("result").GetRawText()
                        );
                    else
                        throw new IOException(Api.S(response, "error"));
                }
                catch (Exception e)
                {
                    await Console.Out.WriteLineAsync(
                        Json.Write(
                            new
                            {
                                jsonrpc = "2.0",
                                id,
                                error = new { code = -32000, message = e.Message },
                            }
                        )
                    );
                }
            }
        }
    }
}
