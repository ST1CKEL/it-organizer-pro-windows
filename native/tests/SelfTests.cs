using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer;

public static class SelfTests
{
    public static async Task Run()
    {
        var dir = Path.Combine(Path.GetTempPath(), "itop-tests-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        int count = 0;
        void Check(bool value, string name)
        {
            if (!value)
                throw new Exception("TEST FAILED: " + name);
            count++;
            Console.WriteLine("PASS " + name);
        }
        async Task Rejected(Func<Task> run, string name)
        {
            try
            {
                await run();
            }
            catch
            {
                Check(true, name);
                return;
            }
            throw new Exception("TEST FAILED: " + name);
        }
        using (var w = new Workspace(Path.Combine(dir, "source")))
        using (var broker = new Broker(w))
        {
            var api = new Api(w) { Broker = broker };
            w.Locked = broker.RevokeAll;
            broker.Start();
            Task<object?> Call(string method, object args) =>
                api.Call(method, JsonSerializer.SerializeToElement(args, Json.Options));
            await Rejected(
                async () =>
                {
                    await Call("snapshot", new { });
                },
                "locked catalog is inaccessible"
            );
            await Call("unlock", new { password = "test-master-passphrase-1", create = true });
            var status = JsonSerializer.SerializeToElement(await Call("status", new { }), Json.Options);
            Check(
                status.GetProperty("workspace").GetProperty("version").GetString() == Updates.Current
                    && Version.Parse(Updates.Current) == new Version(1, 1, 1),
                "workspace status and update comparison report the current 1.1.1 release"
            );
            Check(
                w.Clone().Servers.Count == 0 && w.Clone().Keys.Count == 0,
                "fresh catalog is actually empty"
            );
            var server = new Server
            {
                Name = "own-server",
                Host = "192.0.2.100",
                User = "deploy",
            };
            await Call("save-server", new { server });
            Check(
                w.Clone().Servers.Single().Name == "own-server",
                "server persists through C# backend"
            );
            var onDisk = File.ReadAllText(w.FilePath);
            Check(
                !onDisk.Contains("own-server") && !onDisk.Contains("192.0.2.100"),
                "server metadata encrypted at rest"
            );
            await Call("generate-key", new { name = "first-key", serverId = server.Id, expectedKeyId = "" });
            var d = w.Clone();
            var key = d.Keys.Single();
            Check(
                d.PrivateKeys.ContainsKey(key.Id) && d.Servers.Single().KeyId == key.Id,
                "real Ed25519 private key generated and associated"
            );
            Check(
                Keys.Parse(d.PrivateKeys[key.Id].Pem, "", "").Fingerprint == key.Fingerprint,
                "generated key accepted by independent SSH.NET parser"
            );
            await Rejected(
                () => Call("generate-key", new { name = "stale", serverId = server.Id, expectedKeyId = "" }),
                "a changed assignment invalidates a previous confirmation"
            );
            Check(w.Clone().Keys.Count == 1 && w.Clone().Servers.Single().KeyId == key.Id,
                "a stale confirmation creates no key and preserves the assignment");
            await Call(
                "save-credential",
                new
                {
                    credential = new Credential
                    {
                        Name = "API",
                        ServerId = server.Id,
                        Secret = "secret-marker-token",
                    },
                }
            );
            var snapshot = Json.Write(await Call("snapshot", new { }));
            Check(
                !snapshot.Contains("secret-marker-token") && !snapshot.Contains("PRIVATE KEY"),
                "snapshot never exposes stored secrets or private keys"
            );
            var cred = w.Clone().Credentials.Single();
            cred.Name = "Renamed API";
            cred.Secret = "";
            await Call("save-credential", new { credential = cred });
            Check(
                w.Clone().Credentials.Single().Secret == "secret-marker-token",
                "blank edit preserves credential secret"
            );
            var note = new Note { Title = "Runbook", Text = "Operational notes" };
            await Call("save-note", new { serverId = server.Id, note });
            var attachment = Path.Combine(dir, "attachment.txt");
            File.WriteAllText(attachment, "file-content-marker");
            await Call(
                "attach",
                new
                {
                    serverId = server.Id,
                    noteId = note.Id,
                    path = attachment,
                }
            );
            Check(w.Clone().Attachments.Count == 1, "attachments stored with workspace");
            await Call(
                "save-repository",
                new
                {
                    serverId = server.Id,
                    repository = new Repository
                    {
                        Name = "App",
                        Remote = "git@example.test:team/app.git",
                        Path = "/srv/app",
                        KeyId = key.Id,
                    },
                }
            );
            Check(w.Clone().Servers.Single().Repositories.Count == 1, "Git assignment persists");
            var repository = w.Clone().Servers.Single().Repositories.Single();
            await Rejected(
                () => Call("assign-key", new { keyId = key.Id, serverId = server.Id, repositoryId = repository.Id, expectedKeyId = "outdated" }),
                "repository assignment also requires its confirmed prior key"
            );
            var reminder = new Reminder
            {
                Title = "Review",
                Due = "2026-10-23",
                RepeatDays = 30,
            };
            await Call("save-reminder", new { serverId = server.Id, reminder });
            await Call("complete-reminder", new { serverId = server.Id, id = reminder.Id });
            Check(
                !w.Clone().Servers.Single().Reminders.Single().Done,
                "recurring reminder is rescheduled"
            );
            await Call("save-template", new { id = server.Id, name = "Base" });
            var template = w.Clone().Templates.Single();
            Check(
                template.Host == ""
                    && template.KeyId == ""
                    && template.Notes.Count == 0
                    && template.Repositories.Count == 0,
                "template excludes identities and sensitive assignments"
            );
            var backup = Path.Combine(dir, "complete.itbackup");
            await Call("backup", new { path = backup, password = "backup-passphrase-123" });
            Check(
                File.Exists(backup) && !File.ReadAllText(backup).Contains("secret-marker-token"),
                "complete backup encrypted with own passphrase"
            );
            await Rejected(
                async () =>
                {
                    await Call("preview-backup", new { path = backup, password = "incorrect" });
                },
                "wrong backup password rejected"
            );
            var raw = Json.Read<Envelope>(File.ReadAllText(backup));
            raw.Ciphertext[0] ^= 1;
            var tampered = Path.Combine(dir, "tampered.itbackup");
            File.WriteAllText(tampered, Json.Write(raw));
            await Rejected(
                async () =>
                {
                    await Call(
                        "preview-backup",
                        new { path = tampered, password = "backup-passphrase-123" }
                    );
                },
                "backup tampering detected"
            );
            var package = Path.Combine(dir, "server.itserver");
            await Call(
                "export-server",
                new
                {
                    id = server.Id,
                    path = package,
                    password = "package-passphrase-123",
                    @private = true,
                }
            );
            var preview = JsonSerializer.SerializeToElement(
                await Call(
                    "preview-import",
                    new { path = package, password = "package-passphrase-123" }
                ),
                Json.Options
            );
            await Call(
                "apply-import",
                new { id = preview.GetProperty("id").GetString(), mode = "copy" }
            );
            Check(
                w.Clone().Servers.Count == 2
                    && w.Clone().Keys.Count == 1
                    && w.Clone().Credentials.Count == 2,
                "server package imports copy and deduplicates key fingerprint"
            );
            Check(
                w.Clone().Servers.SelectMany(s => s.Notes).All(n => n.Attachments.Count == 1),
                "server package preserves encrypted attachments"
            );
            await Rejected(
                async () =>
                {
                    await Call(
                        "grant",
                        new
                        {
                            serverId = server.Id,
                            label = "test",
                            minutes = 15,
                            scopes = new[] { "write" },
                        }
                    );
                },
                "AI grant denied without confirmed host key"
            );
            w.Change(d =>
            {
                d.HostPins.Add(
                    new(
                        server.Host,
                        server.Port,
                        "SHA256:"
                            + Convert
                                .ToBase64String(SHA256.HashData(new byte[] { 1 }))
                                .TrimEnd('='),
                        DateTimeOffset.UtcNow.ToUnixTimeSeconds()
                    )
                );
                return true;
            });
            var grant = JsonSerializer.SerializeToElement(
                await Call(
                    "grant",
                    new
                    {
                        serverId = server.Id,
                        label = "test",
                        minutes = 15,
                        scopes = new[] { "diagnostics", "write" },
                    }
                ),
                Json.Options
            );
            var profile = grant.GetProperty("profile").GetString()!;
            Check(File.Exists(profile), "scoped client profile created");
            await Call("lock", new { });
            Check(!File.Exists(profile), "locking revokes client profile");
            await Rejected(
                async () =>
                {
                    await Call("unlock", new { password = "wrong-passphrase", create = false });
                },
                "wrong master passphrase rejected"
            );
            await Call("unlock", new { password = "test-master-passphrase-1", create = false });
            Check(w.Clone().Servers.Count == 2, "encrypted catalog survives lock and unlock");
            await Call(
                "change-password",
                new { current = "test-master-passphrase-1", password = "test-master-passphrase-2" }
            );
            await Call("lock", new { });
            await Rejected(
                async () =>
                {
                    await Call(
                        "unlock",
                        new { password = "test-master-passphrase-1", create = false }
                    );
                },
                "previous master passphrase no longer unlocks current vault"
            );
            await Call("unlock", new { password = "test-master-passphrase-2", create = false });
            preview = JsonSerializer.SerializeToElement(
                await Call(
                    "preview-backup",
                    new { path = backup, password = "backup-passphrase-123" }
                ),
                Json.Options
            );
            await Rejected(
                async () =>
                {
                    await Call(
                        "restore-backup",
                        new
                        {
                            id = preview.GetProperty("id").GetString(),
                            password = "restored-passphrase-123",
                            confirmed = false,
                        }
                    );
                },
                "restore requires explicit replacement confirmation"
            );
            await Call(
                "restore-backup",
                new
                {
                    id = preview.GetProperty("id").GetString(),
                    password = "restored-passphrase-123",
                    confirmed = true,
                }
            );
            Check(!w.Unlocked, "restore leaves workspace locked");
            await Call("unlock", new { password = "restored-passphrase-123", create = false });
            Check(
                w.Clone().Servers.Count == 1
                    && w.Clone().PrivateKeys.Count == 1
                    && w.Clone().Credentials.Single().Secret == "secret-marker-token",
                "full restore recovers keys credentials notes and original server count"
            );
            Check(
                File.Exists(w.FilePath + ".previous"),
                "previous encrypted state retained for recovery"
            );
            await Rejected(
                async () =>
                {
                    await Call(
                        "save-server",
                        new { server = new Server { Name = "bad", Host = "host; command" } }
                    );
                },
                "invalid server target rejected without partial commit"
            );
            Check(w.Clone().Servers.Count == 1, "failed mutation does not alter persisted catalog");
            var sshPreview = await Call(
                "import-ssh",
                new
                {
                    text = "Host one\n HostName 192.0.2.200\n User root\nHost *\n ProxyCommand dangerous",
                    confirmed = false,
                }
            );
            Check(w.Clone().Servers.Count == 1, "SSH import preview does not mutate catalog");
            await Call(
                "import-ssh",
                new { text = "Host one\n HostName 192.0.2.200\n User root", confirmed = true }
            );
            Check(
                w.Clone().Servers.Count == 2,
                "SSH config concrete host imports without executing directives"
            );
        }
        // Independent public test vector from minisign-verify's verify_prehashed test.
        const string vectorKey = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        const string vectorSig =
            "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";
        Updates.Verify(System.Text.Encoding.UTF8.GetBytes("test"), vectorSig, vectorKey);
        Check(true, "update verification accepts independent minisign hashed signature vector");
        await Rejected(
            () =>
            {
                Updates.Verify(
                    System.Text.Encoding.UTF8.GetBytes("tampered"),
                    vectorSig,
                    vectorKey
                );
                return Task.CompletedTask;
            },
            "changed signed update rejected"
        );
        await Rejected(
            () =>
            {
                Updates.Verify(
                    System.Text.Encoding.UTF8.GetBytes("test"),
                    vectorSig.Replace("file:test", "file:other"),
                    vectorKey
                );
                return Task.CompletedTask;
            },
            "changed signed metadata rejected"
        );
        await UpdateTests.Run(dir);
        using (var w = new Workspace(Path.Combine(dir, "recovery-tests")))
        using (var broker = new Broker(w))
        {
            var api = new Api(w) { Broker = broker };
            w.Locked = () =>
            {
                broker.RevokeAll();
                api.ClearPreviews();
            };
            Task<object?> Call(string method, object args) =>
                api.Call(method, JsonSerializer.SerializeToElement(args, Json.Options));
            w.Unlock("old-master-passphrase", true);
            await Call(
                "save-server",
                new { server = new Server { Name = "Recovery server", Host = "192.0.2.99" } }
            );
            w.ChangePassword("old-master-passphrase", "new-master-passphrase");
            await Rejected(
                async () =>
                {
                    await Call("preview-previous", new { password = "old-master-passphrase" });
                },
                "master change also rekeys local recovery copy"
            );
            var preview = JsonSerializer.SerializeToElement(
                await Call("preview-previous", new { password = "new-master-passphrase" })
            );
            Check(
                preview.GetProperty("servers").GetArrayLength() == 1,
                "previous encrypted copy can be previewed"
            );
            w.Lock();
            await Rejected(
                async () =>
                {
                    await Call(
                        "restore-backup",
                        new
                        {
                            id = preview.GetProperty("id").GetString(),
                            password = "restore-test-passphrase",
                            confirmed = true,
                        }
                    );
                },
                "locking invalidates decrypted restore previews"
            );
            w.Unlock("new-master-passphrase", false);
            await Rejected(
                async () =>
                {
                    await Call("export-inventory", new { path = w.FilePath });
                },
                "export cannot overwrite internal vault"
            );
            var backupDir = Path.Combine(dir, "automatic");
            Directory.CreateDirectory(backupDir);
            var foreign = Path.Combine(backupDir, "itop-auto-another-installation.itbackup");
            File.WriteAllText(foreign, "untouched");
            await Call(
                "save-settings",
                new
                {
                    settings = new Settings
                    {
                        BackupDirectory = backupDir,
                        BackupPassphrase = "automatic-backup-password",
                        BackupRetention = 1,
                    },
                }
            );
            api.Tick();
            Check(
                File.Exists(foreign) && w.Clone().Settings.LastBackup > 0,
                "automatic backup verified without deleting another workspace's backup"
            );
            var savedPlan = w.Clone().Settings;
            var oldForm = JsonSerializer.SerializeToElement(await Call("snapshot", new { }), Json.Options)
                .GetProperty("settings");
            await Call("save-settings", new { backupContext = "local", settings = oldForm });
            await Call("save-settings", new { backupContext = "local", settings = new { idleMinutes = 9 } });
            var afterLockChange = w.Clone().Settings;
            Check(afterLockChange.IdleMinutes == 9
                && afterLockChange.BackupPassphrase == savedPlan.BackupPassphrase
                && afterLockChange.LastAutomaticBackup == savedPlan.LastAutomaticBackup
                && afterLockChange.LastBackupPath == savedPlan.LastBackupPath,
                "security page and legacy snapshot keep the active backup plan and verified history");
            await Task.WhenAll(
                Task.Run(() => Call("save-settings", new { settings = new { idleMinutes = 11 } })),
                Task.Run(() => Call("save-settings", new { settings = new {
                    backupDirectory = backupDir, backupPassphrase = "", backupHours = 48, backupRetention = 3
                } }))
            );
            await Rejected(() => Call("save-settings", new { settings = new { idleMinutes = 10, backupRetention = 0 } }),
                "invalid partial settings rejected atomically");
            w.Lock();
            w.Unlock("new-master-passphrase", false);
            var edited = w.Clone().Settings;
            Check(edited.IdleMinutes == 11 && edited.BackupDirectory == backupDir && edited.BackupHours == 48
                && edited.BackupRetention == 3 && edited.BackupPassphrase == savedPlan.BackupPassphrase
                && edited.LastAutomaticBackup == 0 && edited.LastBackup == savedPlan.LastBackup
                && edited.LastBackupPath == savedPlan.LastBackupPath,
                "concurrent edits from both settings pages survive reopen with their combined values");
            var legacy = JsonSerializer.SerializeToElement(
                new
                {
                    format = "it-organizer-complete-backup",
                    version = 1,
                    catalog = new
                    {
                        version = 1,
                        servers = w.Clone().Servers,
                        keys = Array.Empty<KeyRecord>(),
                        templates = Array.Empty<Server>(),
                    },
                    audit = Array.Empty<object>(),
                }
            );
            Check(
                LegacyImport.ConvertArchive(legacy).Servers.Count == 1,
                "legacy catalog converted without modifying original installation"
            );
            if (!OperatingSystem.IsWindows())
            {
                var link = Path.Combine(dir, "linked.itvault");
                File.CreateSymbolicLink(link, w.FilePath);
                await Rejected(
                    () =>
                    {
                        CryptoStore.Read(link);
                        return Task.CompletedTask;
                    },
                    "symlink vault rejected"
                );
                var parent = Path.Combine(dir, "linked-directory");
                Directory.CreateSymbolicLink(parent, w.DirectoryPath);
                await Rejected(
                    () =>
                    {
                        CryptoStore.WriteAtomic(Path.Combine(parent, "unexpected"), [1]);
                        return Task.CompletedTask;
                    },
                    "symlink parent rejected before writing"
                );
            }
        }
        if (OperatingSystem.IsLinux())
        {
            var oldBus = Environment.GetEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS");
            try
            {
                Environment.SetEnvironmentVariable(
                    "DBUS_SESSION_BUS_ADDRESS",
                    "unix:path=" + Path.Combine(dir, "no-session-bus")
                );
                using var isolated = new Workspace(Path.Combine(dir, "no-desktop-monitor"));
                isolated.Unlock("monitor-fallback-passphrase", true);
                using var monitor = new SystemLock(isolated);
                monitor.Start();
                await Task.Delay(500);
                Check(
                    isolated.Unlocked,
                    "missing desktop monitor permits documented inactivity-lock fallback"
                );
            }
            finally
            {
                Environment.SetEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS", oldBus);
            }
        }
        Directory.Delete(dir, true);
        Console.WriteLine($"{count} backend integration checks passed.");
    }
}
