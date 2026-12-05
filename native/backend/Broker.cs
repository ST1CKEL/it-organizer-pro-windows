using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Renci.SshNet;

namespace Organizer;

public sealed record GrantRecord(
    string Id,
    string ServerId,
    string Label,
    string[] Scopes,
    long Expires,
    string Token,
    int Generation,
    string Profile
);

public sealed record Approval(
    string Id,
    string GrantId,
    string ServerId,
    string Label,
    string Command,
    long Expires,
    TaskCompletionSource<bool> Decision,
    string Kind = "command"
);

public sealed class Broker(Workspace workspace) : IDisposable
{
    readonly ConcurrentDictionary<string, GrantRecord> grants = new();
    readonly CatalogImport catalog = new(workspace);
    readonly ConcurrentDictionary<string, Approval> pending = new();
    readonly ConcurrentDictionary<
        string,
        (string Server, string Host, int Port, string Fingerprint, long Expires, int Generation)
    > scans = new();
    sealed record RunningJob(string ServerId, string? GrantId, CancellationTokenSource Cancellation);
    readonly ConcurrentDictionary<Guid, RunningJob> jobs = new();
    readonly SemaphoreSlim slots = new(3);
    readonly CancellationTokenSource lifetime = new();
    readonly string pipeName = "itop-" + Guid.NewGuid().ToString("N");

    public object State()
    {
        foreach (var g in grants.Values)
            if (!Active(g))
                Revoke(g.Id);
        return new
        {
            grants = grants.Values.Select(g => new
            {
                g.Id,
                g.ServerId,
                g.Label,
                g.Scopes,
                g.Expires,
            }),
            pending = pending.Values.Select(p => new
            {
                p.Id,
                p.ServerId,
                p.Label,
                p.Command,
                p.Expires,
                p.Kind,
            }),
        };
    }

    public void Expire()
    {
        foreach (var g in grants.Values)
            if (!Active(g))
                Revoke(g.Id);
    }

    bool Active(GrantRecord g) =>
        grants.ContainsKey(g.Id)
        && workspace.Unlocked
        && g.Generation == workspace.Generation
        && g.Expires > DateTimeOffset.UtcNow.ToUnixTimeSeconds();

    public void Revoke(string id)
    {
        if (grants.TryRemove(id, out var g))
        {
            catalog.Revoke(id);
            try
            {
                File.Delete(g.Profile);
            }
            catch (Exception cleanupError)
                when (cleanupError is IOException or UnauthorizedAccessException)
            { }
            foreach (var p in pending.Values.Where(p => p.GrantId == id))
            {
                p.Decision.TrySetResult(false);
                pending.TryRemove(p.Id, out _);
            }
        }
        CancelJobs(job => job.GrantId == id);
    }

    void CancelJobs(Func<RunningJob, bool> matches)
    {
        foreach (var job in jobs.Values.Where(matches))
        {
            try { job.Cancellation.Cancel(); }
            catch (ObjectDisposedException) { }
        }
    }

    public void RevokeServer(string id)
    {
        foreach (var g in grants.Values.Where(g => g.ServerId == id))
            Revoke(g.Id);
        CancelJobs(job => job.ServerId == id);
    }

    public void RevokeAll()
    {
        foreach (var id in grants.Keys)
            Revoke(id);
        foreach (var p in pending.Values)
            p.Decision.TrySetResult(false);
        pending.Clear();
        scans.Clear();
        catalog.Clear();
        CancelJobs(_ => true);
    }

    public object Grant(JsonElement a)
    {
        if (grants.Count >= 20)
            throw new InvalidOperationException("Höchstens 20 gleichzeitige Freigaben.");
        Validation.Text(Api.S(a, "label"), 200, "Clientname", true);
        var id = Api.S(a, "serverId");
        var d = workspace.Clone();
        var s = d.Servers.Single(s => s.Id == id);
        Validation.Target(s, true);
        if (s.Archived || s.Protocol != "SSH")
            throw new InvalidDataException("Nur aktive SSH-Server können freigegeben werden.");
        var k = d.Keys.SingleOrDefault(k => k.Id == s.KeyId);
        if (
            k is null
            || k.Archived
            || !d.PrivateKeys.ContainsKey(k.Id)
            || !d.HostPins.Any(p => p.Host == s.Host && p.Port == s.Port)
        )
            throw new InvalidDataException(
                "Aktiver privater Schlüssel und bestätigter Hostschlüssel erforderlich."
            );
        var scopes = Api.D<string[]>(a, "scopes");
        if (
            scopes.Length == 0
            || scopes.Any(x => x is not "diagnostics" and not "git" and not "write")
        )
            throw new InvalidDataException("Ungültiger Freigabeumfang.");
        return CreateGrant(a, id, scopes);
    }

    public object GrantCatalog(JsonElement a)
    {
        if (!workspace.Unlocked) throw new InvalidOperationException("APP_LOCKED");
        return CreateGrant(a, "", ["catalog"]);
    }

    object CreateGrant(JsonElement a, string id, string[] scopes)
    {
        string? created = null;
        var result = workspace.Read<object>(_ =>
        {
        if (grants.Count >= 20) throw new InvalidOperationException("Höchstens 20 gleichzeitige Freigaben.");
        Validation.Text(Api.S(a, "label"), 200, "Clientname", true);
        int generation = workspace.Generation;
        int minutes = a.TryGetProperty("minutes", out var m) ? m.GetInt32() : 15;
        if (minutes is < 1 or > 60)
            throw new InvalidDataException("Freigabe: 1 bis 60 Minuten.");
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
        var grantId = Guid.NewGuid().ToString("N");
        var dir = Path.Combine(workspace.DirectoryPath, "clients");
        Directory.CreateDirectory(dir);
        CryptoStore.Private(dir, true);
        var profile = Path.Combine(dir, grantId + ".json");
        var g = new GrantRecord(
            grantId,
            id,
            Api.S(a, "label", "KI-Client"),
            scopes,
            DateTimeOffset.UtcNow.ToUnixTimeSeconds() + minutes * 60,
            token,
            generation,
            profile
        );
        CryptoStore.WriteAtomic(
            profile,
            Encoding.UTF8.GetBytes(
                Json.Write(
                    new
                    {
                        pipe = pipeName,
                        token,
                        id = grantId,
                    }
                )
            )
        );
        if (!workspace.Unlocked || workspace.Generation != generation)
        {
            File.Delete(profile);
            throw new InvalidOperationException("APP_LOCKED");
        }
        grants[g.Id] = g;
        created = g.Id;
        var exe = Environment.ProcessPath!;
        return new
        {
            id = g.Id,
            profile,
            configuration = new { command = exe, args = new[] { "--mcp", profile } },
            expires = g.Expires,
        };
        });
        // Do not wait for a shared mutation while holding Workspace.Read's local gate.
        try { workspace.Audit(id, Api.S(a, "label", "KI-Client"), "grant", "created"); return result; }
        catch { if (created is not null) Revoke(created); throw; }
    }

    public void Decide(string id, bool allow)
    {
        if (
            !pending.TryRemove(id, out var p)
            || p.Expires <= DateTimeOffset.UtcNow.ToUnixTimeSeconds()
        )
            throw new InvalidOperationException("Anfrage ist abgelaufen.");
        workspace.Audit(p.ServerId, p.Label, "approval", allow ? "approved" : "denied", p.Command);
        p.Decision.TrySetResult(allow);
    }

    public async Task<object> Scan(string id)
    {
        await workspace.VerifyTeamAccess();
        var s = workspace.Read(d => Json.Clone(d.Servers.Single(s => s.Id == id)));
        Validation.Target(s);
        int generation = workspace.Generation;
        string? fingerprint = null;
        using var client = new SshClient(s.Host, s.Port, "it-organizer-host-check", "");
        client.ConnectionInfo.Timeout = TimeSpan.FromSeconds(10);
        client.HostKeyReceived += (_, e) =>
        {
            fingerprint = "SHA256:" + e.FingerPrintSHA256;
            e.CanTrust = false;
        };
        try
        {
            await client.ConnectAsync(lifetime.Token);
        }
        catch (Exception) when (fingerprint is not null) { }
        if (fingerprint is null)
            throw new IOException("Kein Hostschlüssel empfangen.");
        if (generation != workspace.Generation || !workspace.Unlocked)
            throw new InvalidOperationException("APP_LOCKED");
        var scan = Guid.NewGuid().ToString("N");
        scans[scan] = (
            s.Id,
            s.Host,
            s.Port,
            fingerprint,
            Environment.TickCount64 + 300000,
            generation
        );
        return new
        {
            scanId = scan,
            host = s.Host,
            port = s.Port,
            fingerprint,
            notice = "Diesen Fingerprint über einen unabhängigen Zugang prüfen. Die Netzwerkantwort allein bestätigt die Identität nicht.",
        };
    }

    public object Confirm(string id, string fingerprint, bool confirmed)
    {
        if (!confirmed)
            throw new InvalidOperationException("Unabhängigen Vergleich ausdrücklich bestätigen.");
        if (
            !scans.TryRemove(id, out var scan)
            || scan.Expires < Environment.TickCount64
            || scan.Generation != workspace.Generation
            || scan.Fingerprint != fingerprint
        )
            throw new InvalidOperationException("Hostprüfung fehlt oder ist abgelaufen.");
        return workspace.Change(d =>
        {
            var s = d.Servers.Single(s => s.Id == scan.Server);
            if (s.Host != scan.Host || s.Port != scan.Port)
                throw new InvalidOperationException("Serverziel wurde geändert.");
            d.HostPins.RemoveAll(p => p.Host == s.Host && p.Port == s.Port);
            d.HostPins.Add(
                new(s.Host, s.Port, fingerprint, DateTimeOffset.UtcNow.ToUnixTimeSeconds())
            );
            RevokeServer(s.Id);
            return true;
        });
    }

    public async Task<object> Test(string id)
    {
        workspace.Audit(id, "Benutzer", "connection_test", "started");
        try
        {
            var result = await Execute(id, "true", null);
            workspace.Audit(id, "Benutzer", "connection_test", "completed");
            return result;
        }
        catch
        {
            if (workspace.Unlocked)
                workspace.Audit(id, "Benutzer", "connection_test", "failed");
            throw;
        }
    }

    static string Quote(string text) => "'" + text.Replace("'", "'\\''") + "'";

    async Task<object> Execute(string serverId, string command, GrantRecord? grant)
    {
        await workspace.VerifyTeamAccess();
        await slots.WaitAsync(lifetime.Token);
        var jobId = Guid.NewGuid();
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        cancel.CancelAfter(
            TimeSpan.FromSeconds(
                grant is null
                    ? 30
                    : Math.Max(
                        0.01,
                        Math.Min(30, grant.Expires - DateTimeOffset.UtcNow.ToUnixTimeSeconds())
                    )
            )
        );
        jobs[jobId] = new(serverId, grant?.Id, cancel);
        try
        {
            var d = workspace.Clone();
            var generation = workspace.Generation;
            var s = d.Servers.Single(s => s.Id == serverId);
            Validation.Target(s, true);
            if (s.Archived || s.Protocol != "SSH")
                throw new InvalidOperationException("Server ist nicht für SSH verfügbar.");
            var key = d.Keys.Single(k => k.Id == s.KeyId);
            if (key.Archived)
                throw new InvalidOperationException("Schlüssel ist archiviert.");
            var material = d.PrivateKeys[key.Id];
            var pin =
                d.HostPins.SingleOrDefault(p => p.Host == s.Host && p.Port == s.Port)
                ?? throw new InvalidOperationException("Hostschlüssel zuerst bestätigen.");
            using var stream = new MemoryStream(Encoding.UTF8.GetBytes(material.Pem));
            using var privateKey = new PrivateKeyFile(stream, material.Passphrase);
            using var client = new SshClient(s.Host, s.Port, s.User, privateKey);
            client.ConnectionInfo.Timeout = TimeSpan.FromSeconds(10);
            client.HostKeyReceived += (_, e) =>
                e.CanTrust = pin.Fingerprint == "SHA256:" + e.FingerPrintSHA256;
            if (grant is not null && !Active(grant))
                throw new InvalidOperationException("Freigabe abgelaufen.");
            await client.ConnectAsync(cancel.Token);
            if (generation != workspace.Generation || grant is not null && !Active(grant))
                throw new InvalidOperationException("APP_LOCKED");
            using var cmd = client.CreateCommand(command);
            cmd.CommandTimeout = TimeSpan.FromSeconds(25);
            var execution = cmd.ExecuteAsync(cancel.Token);
            async Task<string> ReadBounded(Stream output)
            {
                var buffer = new byte[4096];
                using var result = new MemoryStream();
                while (true)
                {
                    var n = await output.ReadAsync(buffer, cancel.Token);
                    if (n == 0)
                        break;
                    if (result.Length + n > 65536)
                    {
                        cancel.Cancel();
                        throw new IOException("Befehlsausgabe überschreitet 64 KiB.");
                    }
                    result.Write(buffer, 0, n);
                }
                return Encoding.UTF8.GetString(result.ToArray());
            }
            var stdout = ReadBounded(cmd.OutputStream);
            var stderr = ReadBounded(cmd.ExtendedOutputStream);
            await Task.WhenAll(execution, stdout, stderr);
            return new
            {
                ok = cmd.ExitStatus == 0,
                exitCode = cmd.ExitStatus,
                stdout = await stdout,
                stderr = await stderr,
                checkedAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
            };
        }
        finally
        {
            jobs.TryRemove(jobId, out _);
            slots.Release();
        }
    }

    public async Task<object> CheckClient(string id)
    {
        if (!grants.TryGetValue(id, out var grant) || !Active(grant))
            throw new InvalidOperationException("Freigabe fehlt oder ist abgelaufen.");
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        await using var pipe = new NamedPipeClientStream(
            ".",
            pipeName,
            PipeDirection.InOut,
            PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly
        );
        await pipe.ConnectAsync(2000, timeout.Token);
        await using var writer = new StreamWriter(pipe, new UTF8Encoding(false), 4096, true)
        {
            AutoFlush = true,
        };
        using var reader = new StreamReader(pipe, Encoding.UTF8, false, 4096, true);
        using var responses = new BoundedLineReader(reader, 200000);
        await writer.WriteLineAsync(
            Json.Write(
                new
                {
                    id = grant.Id,
                    token = grant.Token,
                    request = new
                    {
                        jsonrpc = "2.0",
                        id = 1,
                        method = "tools/list",
                    },
                }
            )
        );
        using var response = JsonDocument.Parse(
            await responses.Read(timeout.Token)
                ?? throw new IOException("MCP-Broker antwortet nicht.")
        );
        if (!Api.B(response.RootElement, "ok"))
            throw new IOException("MCP-Verbindungstest fehlgeschlagen.");
        var tools = response
            .RootElement.GetProperty("result")
            .GetProperty("result")
            .GetProperty("tools")
            .EnumerateArray()
            .Select(t => Api.S(t, "name"))
            .ToArray();
        return new
        {
            connected = true,
            tools,
            message = "Lokaler MCP-Broker antwortet. Die Konfiguration im externen KI-Client muss dort separat übernommen werden.",
        };
    }

    public void Start()
    {
        // A previous crash may leave unusable profiles. No grants survive process restart.
        var clientDirectory = Path.Combine(workspace.DirectoryPath, "clients");
        CryptoStore.SafePath(clientDirectory);
        if (Directory.Exists(clientDirectory))
            foreach (var path in Directory.GetFiles(clientDirectory, "*.json"))
            {
                if (
                    System.Text.RegularExpressions.Regex.IsMatch(
                        Path.GetFileName(path),
                        "^[a-f0-9]{32}\\.json$"
                    )
                )
                {
                    CryptoStore.SafePath(path);
                    File.Delete(path);
                }
            }

        _ = Task.Run(async () =>
        {
            while (!lifetime.IsCancellationRequested)
            {
                var pipe = new NamedPipeServerStream(
                    pipeName,
                    PipeDirection.InOut,
                    10,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly
                );
                try
                {
                    await pipe.WaitForConnectionAsync(lifetime.Token);
                    _ = HandlePipe(pipe);
                }
                catch
                {
                    pipe.Dispose();
                    if (!lifetime.IsCancellationRequested)
                        await Task.Delay(200, lifetime.Token);
                }
            }
        });
    }

    async Task HandlePipe(NamedPipeServerStream pipe)
    {
        await using (pipe)
        {
            try
            {
                using var reader = new StreamReader(pipe, Encoding.UTF8, false, 4096, true);
                await using var writer = new StreamWriter(pipe, new UTF8Encoding(false), 4096, true)
                {
                    AutoFlush = true,
                };
                using var timeout = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
                timeout.CancelAfter(TimeSpan.FromMinutes(3));
                using var requests = new BoundedLineReader(reader, 100000);
                var line = await requests.Read(timeout.Token);
                if (line is null)
                    return;
                var request = JsonDocument.Parse(line).RootElement;
                var id = Api.S(request, "id");
                var token = Api.S(request, "token");
                if (
                    !grants.TryGetValue(id, out var grant)
                    || !Active(grant)
                    || !CryptographicOperations.FixedTimeEquals(
                        Encoding.UTF8.GetBytes(grant.Token),
                        Encoding.UTF8.GetBytes(token)
                    )
                )
                    throw new InvalidOperationException("Freigabe ungültig oder abgelaufen.");
                var result = await Mcp(grant, request.GetProperty("request"));
                await writer.WriteLineAsync(Json.Write(new { ok = true, result }));
            }
            catch (Exception e)
            {
                try
                {
                    await using var writer = new StreamWriter(
                        pipe,
                        new UTF8Encoding(false),
                        4096,
                        true
                    )
                    {
                        AutoFlush = true,
                    };
                    await writer.WriteLineAsync(Json.Write(new { ok = false, error = e.Message }));
                }
                catch (Exception cleanupError)
                    when (cleanupError is IOException or UnauthorizedAccessException)
                { }
            }
        }
    }

    async Task<object> Mcp(GrantRecord g, JsonElement r)
    {
        workspace.DemandReadableTeam();
        var id = r.TryGetProperty("id", out var i)
            ? i.Clone()
            : JsonDocument.Parse("null").RootElement;
        string method = Api.S(r, "method");
        if (method == "initialize")
            return new
            {
                jsonrpc = "2.0",
                id,
                result = new
                {
                    protocolVersion = "2025-06-18",
                    capabilities = new { tools = new { } },
                    serverInfo = new { name = "IT-Organizer Pro", version = Updates.Current },
                },
            };
        if (method == "tools/list")
        {
            var list = new List<object>();
            if (g.Scopes.Contains("catalog"))
                list.AddRange(CatalogTools());
            else list.AddRange(new object[]
            {
                new
                {
                    name = "server_context",
                    description = "Dokumentierten Serverkontext lesen; keine Geheimnisse",
                    inputSchema = new
                    {
                        type = "object",
                        properties = new { },
                        additionalProperties = false,
                    },
                },
            });
            if (g.Scopes.Contains("diagnostics"))
                list.Add(
                    new
                    {
                        name = "diagnostics",
                        description = "uname, uptime und df ausführen",
                        inputSchema = new
                        {
                            type = "object",
                            properties = new { },
                            additionalProperties = false,
                        },
                    }
                );
            if (g.Scopes.Contains("git"))
                list.Add(
                    new
                    {
                        name = "git_status",
                        description = "Git-Status für eine dokumentierte Repository-ID lesen",
                        inputSchema = new
                        {
                            type = "object",
                            properties = new { repositoryId = new { type = "string" } },
                            required = new[] { "repositoryId" },
                            additionalProperties = false,
                        },
                    }
                );
            if (g.Scopes.Contains("write"))
                list.Add(
                    new
                    {
                        name = "request_change",
                        description = "Befehl zur ausdrücklichen Einzelbestätigung in der App vorlegen",
                        inputSchema = new
                        {
                            type = "object",
                            properties = new
                            {
                                command = new { type = "string", maxLength = 8192 },
                            },
                            required = new[] { "command" },
                            additionalProperties = false,
                        },
                    }
                );
            return new
            {
                jsonrpc = "2.0",
                id,
                result = new { tools = list },
            };
        }
        if (method == "ping")
            return new
            {
                jsonrpc = "2.0",
                id,
                result = new { },
            };
        if (method != "tools/call")
            throw new InvalidOperationException("Unbekannte MCP-Methode.");
        var p = r.GetProperty("params");
        var name = Api.S(p, "name");
        var args = p.TryGetProperty("arguments", out var arguments)
            ? arguments
            : JsonDocument.Parse("{}").RootElement;
        object result;
        string command = "";
        if (g.Scopes.Contains("catalog"))
        {
            if (!Active(g)) throw new InvalidOperationException("Freigabe wurde widerrufen.");
            result = name switch
            {
                "catalog_list" => catalog.List(args.TryGetProperty("offset", out var offset) ? offset.GetInt32() : 0),
                "catalog_get_server" => catalog.Get(Api.S(args, "serverId")),
                "catalog_preview_import" => catalog.Preview(g, args),
                "catalog_apply_import" => await ApplyCatalog(g, args),
                _ => throw new InvalidOperationException("Werkzeug ist nicht freigegeben."),
            };
        }
        else if (name == "server_context")
        {
            result = workspace.Read(d =>
            {
                var s = d.Servers.Single(s => s.Id == g.ServerId);
                return new
                {
                    s.Name,
                    s.Host,
                    s.Port,
                    s.Protocol,
                    s.User,
                    s.Network,
                    s.Os,
                    s.Role,
                    s.Purpose,
                    repositories = s.Repositories.Select(r => new
                    {
                        r.Id,
                        r.Name,
                        r.Path,
                        r.Branch,
                    }),
                    notes = s.Notes.Where(n => !n.Archived).Select(n => new { n.Title, n.Text }),
                };
            });
        }
        else
        {
            if (name == "diagnostics" && g.Scopes.Contains("diagnostics"))
                command = "uname -a; uptime; df -h";
            else if (name == "git_status" && g.Scopes.Contains("git"))
            {
                var repo = workspace.Read(d =>
                    Json.Clone(
                        d.Servers.Single(s => s.Id == g.ServerId)
                            .Repositories.Single(r => r.Id == Api.S(args, "repositoryId"))
                    )
                );
                if (!repo.Path.StartsWith('/'))
                    throw new InvalidOperationException("Absoluter Checkout-Pfad fehlt.");
                command =
                    "git -c core.fsmonitor=false -C "
                    + Quote(repo.Path)
                    + " status --short --branch; git -c core.fsmonitor=false -C "
                    + Quote(repo.Path)
                    + " log -5 --oneline";
            }
            else if (name == "request_change" && g.Scopes.Contains("write"))
            {
                if (pending.Count >= 10)
                    throw new InvalidOperationException("Zu viele offene Bestätigungen.");
                command = Api.S(args, "command");
                Validation.Text(command, 8192, "Befehl", true);
                var requestId = Guid.NewGuid().ToString("N");
                var decision = new TaskCompletionSource<bool>(
                    TaskCreationOptions.RunContinuationsAsynchronously
                );
                pending[requestId] = new(
                    requestId,
                    g.Id,
                    g.ServerId,
                    g.Label,
                    command,
                    DateTimeOffset.UtcNow.ToUnixTimeSeconds() + 120,
                    decision
                );
                try
                {
                    if (!Active(g)) throw new InvalidOperationException("Freigabe wurde widerrufen.");
                    if (!await decision.Task.WaitAsync(TimeSpan.FromSeconds(120), lifetime.Token))
                        throw new InvalidOperationException("Befehl abgelehnt.");
                }
                finally
                {
                    pending.TryRemove(requestId, out _);
                }
            }
            else
                throw new InvalidOperationException("Werkzeug ist nicht freigegeben.");
            if (!Active(g) || !grants.ContainsKey(g.Id))
                throw new InvalidOperationException("Freigabe wurde widerrufen.");
            workspace.Audit(g.ServerId, g.Label, name, "started", command);
            try
            {
                result = await Execute(g.ServerId, command, g);
                workspace.Audit(g.ServerId, g.Label, name, "completed", command);
            }
            catch
            {
                if (workspace.Unlocked)
                    workspace.Audit(g.ServerId, g.Label, name, "failed", command);
                throw;
            }
        }
        return new
        {
            jsonrpc = "2.0",
            id,
            result = new
            {
                content = new[] { new { type = "text", text = Json.Write(result) } },
                isError = false,
            },
        };
    }

    async Task<object> ApplyCatalog(GrantRecord g, JsonElement args)
    {
        var plan = catalog.Take(g, Api.S(args, "previewId"));
        if (pending.Count >= 10) throw new InvalidOperationException("Zu viele offene Bestätigungen.");
        var requestId = Guid.NewGuid().ToString("N");
        var decision = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        pending[requestId] = new(requestId, g.Id, "", g.Label, plan.Display,
            DateTimeOffset.UtcNow.ToUnixTimeSeconds() + 120, decision, "catalog");
        try
        {
            if (!Active(g)) throw new InvalidOperationException("Freigabe wurde widerrufen.");
            if (!await decision.Task.WaitAsync(TimeSpan.FromSeconds(120), lifetime.Token))
                throw new InvalidOperationException("Bestandsimport abgelehnt.");
            if (plan.Expires <= Environment.TickCount64) throw new InvalidOperationException("Importvorschau abgelaufen.");
            await workspace.VerifyTeamAccess();
            var result = catalog.Apply(plan, () => Active(g));
            // Imported endpoint/key changes invalidate existing remote-server grants.
            var saved = JsonSerializer.SerializeToElement(result, Json.Options);
            foreach (var change in saved.GetProperty("changes").GetProperty("servers").EnumerateArray())
                RevokeServer(Api.S(change.GetProperty("after"), "id"));
            return result;
        }
        finally { pending.TryRemove(requestId, out _); }
    }

    static IEnumerable<object> CatalogTools()
    {
        object String() => new { type = "string" };
        object Obj(Dictionary<string, object> properties, string[] required) =>
            new { type = "object", properties, required, additionalProperties = false };
        object Array(object items) => new { type = "array", items, maxItems = 100 };
        object Tool(string name, string description, object schema) => new { name, description, inputSchema = schema };
        var note = Obj(new() { ["id"] = String(), ["title"] = String(), ["text"] = String(), ["source"] = String() }, ["id", "title", "text"]);
        var server = new Dictionary<string, object>();
        foreach (var field in new[] { "id", "name", "host", "user", "protocol", "project", "environment", "os", "role", "purpose", "owner", "network", "keyId" })
            server[field] = String();
        server["port"] = new { type = "integer", minimum = 1, maximum = 65535 };
        server["services"] = Array(String()); server["notes"] = Array(note);
        var key = Obj(new() { ["id"] = String(), ["name"] = String(), ["publicKey"] = String() }, ["id", "name", "publicKey"]);
        var batch = Obj(new() { ["servers"] = Array(Obj(server, ["id", "name", "host"])), ["keys"] = Array(key) }, []);
        yield return Tool("catalog_list", "Server und öffentliche Schlüsselmetadaten auflisten; seitenweise 100 Einträge, keine Geheimnisse.",
            Obj(new() { ["offset"] = new { type = "integer", minimum = 0 } }, []));
        yield return Tool("catalog_get_server", "Servermetadaten und Dokumentation lesen; keine Zugangsdaten oder privaten Schlüssel.",
            Obj(new() { ["serverId"] = String() }, ["serverId"]));
        yield return Tool("catalog_preview_import", "Importvorschau ohne Speicherung: Server, öffentliche Schlüssel und Notizen. Stabile IDs verwenden. Fehlende Felder bleiben erhalten, Dienste werden ergänzt. Mehrdeutige Zuordnungen werden abgelehnt. Keine Geheimnisse in Notizen eintragen.",
            Obj(new() { ["batch"] = batch }, ["batch"]));
        yield return Tool("catalog_apply_import", "Vorschau einmalig übernehmen; wartet auf ausdrückliche Bestätigung der Änderungen in der App. Geänderter Bestand erfordert eine neue Vorschau.",
            Obj(new() { ["previewId"] = String() }, ["previewId"]));
    }

    public void Dispose()
    {
        lifetime.Cancel();
        RevokeAll();
        lifetime.Dispose();
    }
}
