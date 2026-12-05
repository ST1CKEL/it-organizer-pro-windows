using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer;

public static class WorkspaceFeatureTests
{
    public static async Task Run()
    {
        var root = Path.Combine(
            Path.GetTempPath(),
            "itop-workspace-features-" + Guid.NewGuid().ToString("N")
        );
        Directory.CreateDirectory(root);
        var checks = 0;
        void Check(bool value, string text)
        {
            if (!value)
                throw new Exception("FAILED: " + text);
            checks++;
            Console.WriteLine("PASS " + text);
        }
        async Task Reject(Func<Task<object?>> action, string text)
        {
            try
            {
                await action();
            }
            catch
            {
                Check(true, text);
                return;
            }
            throw new Exception("FAILED: " + text);
        }
        try
        {
            using var workspace = new Workspace(Path.Combine(root, "vault"));
            using var broker = new Broker(workspace);
            var api = new Api(workspace) { Broker = broker };
            workspace.Locked = () =>
            {
                broker.RevokeAll();
                api.ClearPreviews();
            };
            Task<object?> Call(string method, object args) =>
                api.Call(method, JsonSerializer.SerializeToElement(args, Json.Options));
            await Reject(
                () => Call("generate-password", new { }),
                "generator requires unlocked workspace"
            );
            workspace.Unlock("feature-master-passphrase", true);
            var generated = JsonSerializer.SerializeToElement(
                await Call("generate-password", new { requestId = 42 }),
                Json.Options
            );
            var password = generated.GetProperty("password").GetString()!;
            Check(
                password.Length == 24
                    && generated.GetProperty("requestId").GetInt32() == 42
                    && password.Any(char.IsLower)
                    && password.Any(char.IsUpper)
                    && password.Any(char.IsDigit),
                "generator defaults and request binding"
            );
            Check(
                workspace.Clone().Credentials.Count == 0
                    && !File.ReadAllText(workspace.FilePath).Contains(password),
                "generation does not save a credential"
            );
            var digits = JsonSerializer
                .SerializeToElement(
                    await Call(
                        "generate-password",
                        new
                        {
                            length = 64,
                            lower = false,
                            upper = false,
                            symbols = false,
                        }
                    ),
                    Json.Options
                )
                .GetProperty("password")
                .GetString()!;
            Check(
                digits.Length == 64 && digits.All(char.IsAsciiDigit),
                "generator honors character groups and length"
            );
            var vnc = JsonSerializer
                .SerializeToElement(
                    await Call("generate-password", new { vnc = true, length = 100 }),
                    Json.Options
                )
                .GetProperty("password")
                .GetString()!;
            Check(
                vnc.Length == 8 && vnc.All(char.IsAsciiLetterOrDigit),
                "VNC generator uses eight ASCII characters"
            );
            await Reject(
                () =>
                    Call(
                        "generate-password",
                        new
                        {
                            lower = false,
                            upper = false,
                            digits = false,
                            symbols = false,
                        }
                    ),
                "generator rejects empty alphabet"
            );
            await Reject(
                () => Call("generate-password", new { length = 10000 }),
                "generator bounds password length"
            );
            var target = new Server
            {
                Name = "Desktop",
                Host = "192.0.2.20",
                Protocol = "HTTPS",
            };
            var gateway = new Server
            {
                Name = "Gateway",
                Host = "192.0.2.10",
                User = "admin",
            };
            await Call("save-server", new { server = target });
            await Call("save-server", new { server = gateway });
            var credential = new Credential
            {
                Name = "VNC",
                ServerId = target.Id,
                Secret = "vnc-pass",
            };
            await Call("save-credential", new { credential });
            var profile = new VncProfile
            {
                Host = "192.0.2.20",
                GatewayId = gateway.Id,
                CredentialId = credential.Id,
            };
            await Call("save-vnc-profile", new { id = target.Id, profile });
            Check(
                workspace.Clone().Servers.Single(s => s.Id == target.Id).Vnc?.GatewayId
                    == gateway.Id,
                "VNC profile retains gateway and credential references"
            );
            Check(
                !Json.Write(workspace.Snapshot()).Contains("vnc-pass"),
                "VNC credential remains absent from ordinary snapshot"
            );
            await Reject(
                () =>
                    Call(
                        "save-vnc-profile",
                        new { id = target.Id, profile = new VncProfile { GatewayId = "missing" } }
                    ),
                "VNC rejects missing gateways"
            );
            await Reject(
                () =>
                    Call(
                        "save-vnc-profile",
                        new
                        {
                            id = gateway.Id,
                            profile = new VncProfile { CredentialId = credential.Id },
                        }
                    ),
                "VNC rejects another server's credential"
            );
            await Call("generate-key", new { name = "Association key" });
            var key = workspace.Clone().Keys.Single();
            await Call("assign-key", new { keyId = key.Id, serverId = gateway.Id });
            Check(
                workspace.Clone().Servers.Single(s => s.Id == gateway.Id).KeyId == key.Id,
                "key assignment from key view persists"
            );
            await Call(
                "assign-key",
                new
                {
                    keyId = key.Id,
                    serverId = gateway.Id,
                    remove = true,
                }
            );
            Check(
                workspace.Clone().Servers.Single(s => s.Id == gateway.Id).KeyId == "",
                "removing a key association retains key material"
            );
            var package = Path.Combine(root, "desktop.itserver");
            await Call(
                "export-server",
                new
                {
                    id = target.Id,
                    path = package,
                    password = "package-passphrase",
                    @private = true,
                }
            );
            var preview = JsonSerializer.SerializeToElement(
                await Call(
                    "preview-import",
                    new { path = package, password = "package-passphrase" }
                ),
                Json.Options
            );
            await Call(
                "apply-import",
                new
                {
                    id = preview.GetProperty("id").GetString(),
                    mode = "copy",
                    confirmed = true,
                }
            );
            var copy = workspace.Clone().Servers.Single(s => s.Name == "Desktop (2)");
            Check(
                copy.Vnc?.GatewayId == "unresolved",
                "single-server import requires external gateway reselection"
            );
            Check(
                workspace
                    .Clone()
                    .Credentials.Any(c =>
                        c.Id == copy.Vnc?.CredentialId
                        && c.ServerId == copy.Id
                        && c.Secret == "vnc-pass"
                    ),
                "server import remaps saved VNC credential atomically"
            );
            var backup = Path.Combine(root, "all.itbackup");
            await Call("backup", new { path = backup, password = "backup-passphrase" });
            var backupEnvelope = CryptoStore.Read(backup);
            var backupKey = CryptoStore.Derive("backup-passphrase", backupEnvelope.Salt);
            var restored = CryptoStore.Decrypt(backupEnvelope, backupKey);
            CryptographicOperations.ZeroMemory(backupKey);
            Check(
                restored.Servers.Single(s => s.Id == target.Id).Vnc?.GatewayId == gateway.Id,
                "complete backup preserves gateway references"
            );
            await Call("save-template", new { id = target.Id, name = "Template" });
            Check(
                workspace.Clone().Templates.Single().Vnc is null,
                "templates exclude VNC identities and credential references"
            );
            // Create an actual encrypted native v1 file; unlock must not write it.
            using var old = new Workspace(Path.Combine(root, "v1"));
            var salt = RandomNumberGenerator.GetBytes(32);
            var oldKey = CryptoStore.Derive("old-version-passphrase", salt);
            var bytes = CryptoStore.Encrypt(new WorkspaceData { Version = 1 }, oldKey, salt);
            CryptoStore.WriteAtomic(old.FilePath, bytes);
            old.Unlock("old-version-passphrase", false);
            Check(
                File.ReadAllBytes(old.FilePath).SequenceEqual(bytes),
                "v1 unlock migrates in memory without writing"
            );
            old.Change(d =>
            {
                d.Servers.Add(new Server { Name = "Upgraded", Host = "192.0.2.1" });
                return true;
            });
            Check(
                File.ReadAllBytes(old.FilePath + ".pre-v2").SequenceEqual(bytes)
                    && old.Clone().Version == 2,
                "first v2 write retains original encrypted checkpoint"
            );
            old.Change(d =>
            {
                d.Servers[0].Name = "Updated";
                return true;
            });
            Check(
                File.ReadAllBytes(old.FilePath + ".pre-v2").SequenceEqual(bytes),
                "later changes preserve upgrade checkpoint"
            );
            old.ChangePassword("old-version-passphrase", "new-version-passphrase");
            var envelope = CryptoStore.Read(old.FilePath + ".pre-v2");
            var newKey = CryptoStore.Derive("new-version-passphrase", envelope.Salt);
            Check(
                CryptoStore.Decrypt(envelope, newKey).Servers.Count == 0,
                "passphrase change also rekeys upgrade checkpoint"
            );
            CryptographicOperations.ZeroMemory(oldKey);
            CryptographicOperations.ZeroMemory(newKey);
            Console.WriteLine($"{checks} workspace feature checks passed.");
        }
        finally
        {
            Directory.Delete(root, true);
        }
    }
}
