using System.Text.Json;

namespace Organizer;

public static class ServerImportTests
{
    public static async Task Run()
    {
        var root = Directory.CreateTempSubdirectory("itop-import-");
        try
        {
            using var workspace = new Workspace(Path.Combine(root.FullName, "vault"));
            using var broker = new Broker(workspace);
            var api = new Api(workspace) { Broker = broker };
            async Task<JsonElement> Call(string method, object args) => JsonSerializer.SerializeToElement(
                await api.Call(method, JsonSerializer.SerializeToElement(args, Json.Options)), Json.Options);
            const string master = "test-master-passphrase";
            const string password = "test-package-passphrase";
            var standard = Path.Combine(root.FullName, "server.itserver");
            var full = Path.Combine(root.FullName, "private.itserver");
            Task<JsonElement> Preview(string file) => Call("preview-import", new { path = file, password });

            await Call("unlock", new { password = master, create = true });
            var server = (await Call("save-server", new { server = new Server { Name = "Quelle", Host = "192.0.2.2" } })).GetString()!;
            var repository = (await Call("save-repository", new { serverId = server, repository = new Repository { Name = "Anwendung", Remote = "ssh://git.example/projekt.git" } })).GetString()!;
            var access = (await Call("save-credential", new { credential = new Credential { Name = "Testkonto", ServerId = server, RepositoryId = repository, Secret = "urspruenglicher-testwert" } })).GetString()!;
            await Call("generate-key", new { name = "Test", serverId = server });
            var note = (await Call("save-note", new { serverId = server, note = new Note { Title = "Betrieb", Text = "Lokal" } })).GetString();
            var attachment = Path.Combine(root.FullName, "test.txt");
            await File.WriteAllTextAsync(attachment, "Anlage");
            await Call("attach", new { serverId = server, noteId = note, path = attachment });
            await Call("export-server", new { id = server, path = standard, password });
            await Call("export-server", new { id = server, path = full, password, @private = true });

            var preview = await Preview(full);
            var originalBytes = await File.ReadAllBytesAsync(workspace.FilePath);
            var skipped = await Call("apply-import", new { id = preview.GetProperty("id"), mode = "skip" });
            var afterSkip = await File.ReadAllBytesAsync(workspace.FilePath);
            Check(skipped.GetProperty("added").GetInt32() == 0 && skipped.GetProperty("skipped").GetInt32() == 1
                && originalBytes.SequenceEqual(afterSkip), "skip leaves vault file, attachments and keys untouched");
            var backupPath = Path.Combine(root.FullName, "nach-ueberspringen.itbackup");
            await Call("backup", new { path = backupPath, password });
            var backedUp = await Call("preview-backup", new { path = backupPath, password });
            Check(backedUp.GetProperty("attachments").GetInt32() == 1 && backedUp.GetProperty("privateKeys").GetInt32() == 1
                && backedUp.GetProperty("credentials").GetInt32() == 1, "portable backup after skip contains exactly the original attachment, key and access");

            preview = await Preview(full);
            await Call("apply-import", new { id = preview.GetProperty("id"), mode = "copy" });
            var data = workspace.Clone();
            var copy = data.Servers.Single(s => s.Name == "Quelle (2)");
            var copyRepository = copy.Repositories.Single();
            var copyCredential = data.Credentials.Single(c => c.ServerId == copy.Id);
            Check(copyRepository.Id != repository && copyCredential.RepositoryId == copyRepository.Id
                && copyCredential.Id != access && data.Attachments.Count == 2
                && copy.Notes.Single().Attachments[0].Id != data.Servers.Single(s => s.Id == server).Notes.Single().Attachments[0].Id,
                "copied repository, credential and attachment references are independent");
            await Call("remove-repository", new { serverId = copy.Id, id = copyRepository.Id });
            Check(workspace.Clone().Credentials.Single(c => c.Id == access).RepositoryId == repository,
                "removing the copied repository preserves the original assignment");

            // Earlier versions created copies with the same repository id.
            await Call("save-repository", new { serverId = copy.Id, repository = new Repository { Id = repository, Name = "Altkopie" } });
            await Call("remove-repository", new { serverId = copy.Id, id = repository });
            Check(workspace.Clone().Credentials.Single(c => c.Id == access).RepositoryId == repository,
                "removing a repository from an older copy is scoped to its server");

            preview = await Preview(standard);
            var impact = preview.GetProperty("replaceImpact")[0];
            Check(impact.GetProperty("localCredentials").GetInt32() == 1 && impact.GetProperty("packageCredentials").GetInt32() == 0,
                "replace preview counts affected local and incoming credentials");
            await Call("apply-import", new { id = preview.GetProperty("id"), mode = "replace", confirmed = true });
            var retained = workspace.Clone().Credentials.Single(c => c.Id == access);
            Check(retained.Secret == "urspruenglicher-testwert" && retained.RepositoryId == repository && workspace.Clone().Attachments.Count == 2,
                "standard replacement keeps the local secret and Git assignment, without orphaning attachments");
            retained.Secret = "neuer-testwert";
            await Call("save-credential", new { credential = retained });
            preview = await Preview(full);
            await Call("apply-import", new { id = preview.GetProperty("id"), mode = "replace", confirmed = true });
            Check(workspace.Clone().Credentials.Single(c => c.ServerId == server).Secret == "neuer-testwert",
                "keeping local credentials also preserves newer values against a private package");
            preview = await Preview(standard);
            await Call("favorite", new { id = server });
            try
            {
                await Call("apply-import", new { id = preview.GetProperty("id"), mode = "replace", confirmed = true, credentialMode = "replace" });
                throw new Exception("stale destructive replacement succeeded");
            }
            catch (InvalidOperationException e) when (e.Message.Contains("Vorschau")) { }
            preview = await Preview(standard);
            await Call("apply-import", new { id = preview.GetProperty("id"), mode = "replace", confirmed = true, credentialMode = "replace" });
            await Call("lock", new { });
            await Call("unlock", new { password = master });
            data = workspace.Clone();
            Check(!data.Credentials.Any(c => c.ServerId == server) && data.Credentials.Any(c => c.ServerId == copy.Id)
                && data.Attachments.Count == 2, "explicit deletion affects only the target server and survives encrypted reopen");
            var incomingServer = new Server { Name = "Neu", Host = "192.0.2.55" };
            var skippedKey = new KeyRecord { Name = "Nur im übersprungenen Server" };
            var incomingKey = new KeyRecord { Name = "Schlüssel für neuen Server" };
            var skippedFile = Guid.NewGuid().ToString("N");
            var incomingFile = Guid.NewGuid().ToString("N");
            var packed = new WorkspaceData
            {
                Servers = [new Server { Id = server, Name = "Quelle", Host = "192.0.2.2", KeyId = skippedKey.Id,
                    Notes = [new Note { Title = "Überspringen", Attachments = [new(skippedFile, "alt", 1)] }] }, incomingServer],
                Keys = [skippedKey, incomingKey],
                Attachments = new() { [skippedFile] = new("alt", [1]), [incomingFile] = new("neu", [2]) }
            };
            incomingServer.KeyId = incomingKey.Id;
            incomingServer.Notes.Add(new Note { Title = "Übernehmen", Attachments = [new(incomingFile, "neu", 1)] });
            var mixedPath = Path.Combine(root.FullName, "gemischt.itserver");
            CryptoStore.Export(packed, mixedPath, password);
            preview = await Preview(mixedPath);
            var mixed = await Call("apply-import", new { id = preview.GetProperty("id"), mode = "skip" });
            data = workspace.Clone();
            Check(mixed.GetProperty("added").GetInt32() == 1 && mixed.GetProperty("skipped").GetInt32() == 1
                && data.Keys.All(k => k.Name != skippedKey.Name) && data.Keys.Any(k => k.Name == incomingKey.Name)
                && data.Attachments.Count == 3 && data.Attachments.Values.Any(a => a.Name == "neu") && data.Attachments.Values.All(a => a.Name != "alt"),
                "mixed package imports only keys and attachments used by a newly added server");
            CheckLegacyAddresses();
        }
        finally { root.Delete(true); }
    }

    static void CheckLegacyAddresses()
    {
        WorkspaceData Convert(string remote) => LegacyImport.ConvertArchive(JsonSerializer.SerializeToElement(new
        {
            format = "it-organizer-complete-backup", version = 1,
            catalog = new { version = 1, keys = Array.Empty<KeyRecord>(), servers = new[] { new Server {
                Name = "Migration", Host = "192.0.2.80", Repositories = [new Repository { Name = "Altbestand", Remote = remote }]
            } } }
        }, Json.Options));
        foreach (var address in new[] { "ssh://git.example/ops/app.git", "git.example:ops/app.git", "ssh://git@git.example/ops/app.git" })
            Check(Convert(address).Servers[0].Repositories[0].Remote == address, $"legacy Git address preserved: {address}");
        foreach (var invalid in new[] { "ssh://git:synthetic-secret@git.example/ops/app.git", "ftp://git.example/ops/app.git" })
        {
            try { Convert(invalid); throw new Exception("invalid Git remote accepted"); }
            catch (InvalidDataException e)
            {
                Check(e.Message.Contains("Migration") && e.Message.Contains("Altbestand") && !e.Message.Contains("synthetic-secret"),
                    "invalid legacy remote identifies server and repository without echoing embedded credentials");
            }
        }
    }

    static void Check(bool condition, string message)
    {
        if (!condition) throw new Exception("FAILED " + message);
        Console.WriteLine("PASS " + message);
    }
}
