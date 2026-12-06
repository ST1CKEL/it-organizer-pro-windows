using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace Organizer;

public sealed class Api(Workspace workspace)
{
    static readonly HashSet<string> DataMutations = new(StringComparer.Ordinal)
    {
        "save-server", "archive-server", "favorite", "save-note", "archive-note", "attach", "remove-attachment",
        "save-repository", "remove-repository", "save-vnc-profile", "save-credential", "delete-credential", "assign-key",
        "generate-key", "import-key", "save-key", "archive-key", "delete-key", "rotate-key", "apply-import", "import-ssh",
        "save-reminder", "complete-reminder", "delete-reminder", "save-template", "delete-template",
        "team-invite", "team-revoke-member", "team-cancel-invitation",
    };
    public Workspace Workspace { get; } = workspace;
    readonly Updates updates = new(workspace);

    public RemoteSessions Remote { get; } = new(workspace);

    public void ClearPreviews()
    {
        previews.Clear();
        Remote.Dispose();
    }

    public Broker Broker { get; set; } = null!;
    public SystemLock? Monitor { get; set; }
    sealed record PreviewEntry(WorkspaceData Data, WorkspaceStore? Device, long Revision, int Generation, long Expires, string Kind);
    readonly System.Collections.Concurrent.ConcurrentDictionary<string, PreviewEntry> previews = new();
    readonly object previewGate = new();

    public static string S(JsonElement a, string name, string fallback = "") =>
        a.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.String
            ? p.GetString() ?? fallback
            : fallback;

    public static bool B(JsonElement a, string name) =>
        a.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.True;

    public static T D<T>(JsonElement a, string name) =>
        Json.Read<T>(a.GetProperty(name).GetRawText());

    static Server Find(WorkspaceData d, string id) =>
        d.Servers.SingleOrDefault(s => s.Id == id)
        ?? throw new InvalidDataException("Server wurde nicht gefunden.");

    static void History(Server s, string text) =>
        s.History.Add(new(text, DateTime.Today.ToString("yyyy-MM-dd")));

    public async Task<object?> Call(string method, JsonElement a)
    {
        if (method == "status")
            return new
            {
                workspace = Workspace.Status(),
                today = DateOnly.FromDateTime(DateTime.Today).ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture),
                broker = Broker.State(),
                systemLock = Monitor?.Status(),
                backupError = Workspace.BackupError,
            };
        if (method == "unlock")
        {
            if (Monitor is null) Workspace.Unlock(S(a, "password"), B(a, "create"));
            else Monitor.Unlock(S(a, "password"), B(a, "create"));
            return Workspace.Snapshot();
        }
        if (method == "lock")
        {
            Workspace.Lock();
            ClearPreviews();
            return true;
        }
        if (method == "preview-previous")
            return Preview(
                JsonSerializer.SerializeToElement(
                    new { path = Workspace.FilePath + ".previous", password = S(a, "password") }
                ),
                "previous"
            );
        if (method == "preview-backup")
            return Preview(a, "backup");
        if (method == "restore-backup")
        {
            if (!B(a, "confirmed"))
                throw new InvalidOperationException("Ersetzen ausdrücklich bestätigen.");
            Validation.Password(S(a, "password"));
            var entry = TakePreview(S(a, "id"), "backup");
            var device = entry.Device;
            if (device is null)
            {
                device = new WorkspaceStore { Local = Json.Clone(entry.Data) };
                var settings = device.Local.Settings;
                settings.BackupDirectory = "";
                settings.BackupPassphrase = "";
                settings.LastBackup = 0;
                settings.LastBackupPath = "";
                settings.LastAutomaticBackup = 0;
            }
            else
                Workspace.ValidateRecoveryFiles(device);
            Workspace.ReplaceStore(device, S(a, "password"), entry.Revision, entry.Generation);
            previews.Clear();
            return true;
        }
        if (!Workspace.Unlocked)
            throw new InvalidOperationException("APP_LOCKED");
        var contextId = S(a, "contextId");
        var baseRevision = a.TryGetProperty("baseRevision", out var revision) && revision.TryGetInt64(out var parsedRevision) ? parsedRevision : -1;
        var editToken = S(a, "editToken");
        using var expectation = contextId.Length > 0 ? Workspace.ExpectEdit(contextId, baseRevision, editToken) : null;
        if (DataMutations.Contains(method) && (Workspace.Shared || contextId.Length > 0))
        {
            Workspace.RequireEditExpectation(contextId, baseRevision, editToken);
            Workspace.DemandWritableTeam();
        }
        if (method is not ("activity" or "snapshot" or "team-select" or "team-refresh" or "team-prepare" or "team-create"
            or "team-join" or "team-remove" or "change-password" or "save-settings" or "remote-close" or "revoke"))
            Workspace.DemandReadableTeam();
        if (
            method
            is "backup"
                or "export-key"
                or "export-private-key"
                or "export-server"
                or "export-public"
                or "export-attachment"
                or "export-audit"
                or "export-inventory"
                or "download-update"
        )
        {
            Workspace.CheckExportPath(S(a, "path"));
        }
        switch (method)
        {
            case "team-prepare":
                return await Workspace.PrepareTeam();
            case "team-edit-begin":
                return Workspace.BeginTeamEdit(contextId, baseRevision, a.GetProperty("requestId").GetInt64());
            case "team-edit-end":
                Workspace.EndTeamEdit(editToken);
                return true;
            case "team-create":
                if (B(a, "shareLocal") && !B(a, "confirmed")) throw new InvalidOperationException("Freigabe des lokalen Bestands einschließlich aller Geheimnisse ausdrücklich bestätigen.");
                var supportInventory = a.TryGetProperty("inventory", out _) ? D<Workspace.InventorySelection>(a, "inventory") : null;
                return await Workspace.CreateTeam(Guid.Parse(S(a, "profileId")), S(a, "address"), S(a, "name"), S(a, "memberName"), S(a, "bootstrap"),
                    B(a, "shareLocal"), supportInventory, S(a, "inventoryDigest"), B(a, "confirmed"));
            case "team-preview-inventory":
                return Workspace.PreviewInventory(Guid.Parse(S(a, "profileId")), D<Workspace.InventorySelection>(a, "inventory"));
            case "team-join":
                return await Workspace.JoinTeam(Guid.Parse(S(a, "profileId")), S(a, "invitation"));
            case "team-preview-invitation":
                return Workspace.PreviewInvitation(S(a,"invitation"),a.GetProperty("requestId").GetInt64());
            case "team-select":
                return await Workspace.SelectTeam(S(a, "id") == "local" ? null : Guid.Parse(S(a, "id")), B(a, "offline"));
            case "team-refresh":
                return await Workspace.RefreshTeam();
            case "team-invite":
                return await Workspace.InviteTeam(S(a, "name"), S(a, "recipient"), S(a, "role"), a.GetProperty("hours").GetInt32(), B(a, "confirmed"));
            case "team-revoke-member":
                return await Workspace.RevokeTeam(Guid.Parse(S(a, "id")), B(a, "confirmed"));
            case "team-cancel-invitation":
                return await Workspace.CancelTeamInvitation(Guid.Parse(S(a, "id")), B(a, "confirmed"));
            case "team-invitation-code":
                return Workspace.TeamInvitationCode(Guid.Parse(S(a, "id")));
            case "team-retry":
                return await Workspace.RetryTeam(B(a, "rebaseMembership"), B(a, "confirmed"));
            case "team-compare":
                return await Workspace.CompareTeamDraft();
            case "team-comparison-page":
                return Workspace.TeamComparisonPage(Guid.Parse(S(a, "comparisonId")), a.GetProperty("entryOffset").GetInt32(), a.GetProperty("conflictOffset").GetInt32());
            case "team-comparison-value":
                return Workspace.TeamComparisonValue(Guid.Parse(S(a, "comparisonId")), S(a, "kind"), S(a, "key"), S(a, "side"), a.GetProperty("offset").GetInt32());
            case "team-comparison-choices":
                return Workspace.TeamComparisonChoices(Guid.Parse(S(a, "comparisonId")), D<Dictionary<string, string>>(a, "choices"));
            case "team-resolve":
                if (a.TryGetProperty("comparisonId", out _)) return await Workspace.ResolveTeamComparison(Guid.Parse(S(a, "comparisonId")), B(a, "confirmed"));
                return await Workspace.ResolveTeamDraft(Guid.Parse(S(a, "pendingId")), a.GetProperty("remoteRevision").GetInt64(), D<Dictionary<string, string>>(a, "choices"), B(a, "confirmed"));
            case "team-discard":
                return await Workspace.DiscardTeamPending(B(a, "confirmed"));
            case "team-remove":
                return await Workspace.RemoveTeamProfile(Guid.Parse(S(a, "id")), B(a, "confirmed"));
            case "check-update":
                return await updates.Check();
            case "install-update":
                return await updates.Install(a.GetProperty("frontendPid").GetInt32());
            case "download-update":
                return await updates.Download(S(a, "path"));
            case "activity":
                Workspace.Activity();
                return true;
            case "snapshot":
                return Workspace.Snapshot();
            case "change-password":
                Workspace.ChangePassword(S(a, "current"), S(a, "password"));
                return true;
            case "save-server":
                return Workspace.Change(d =>
                {
                    var s = D<Server>(a, "server");
                    var i = d.Servers.FindIndex(x => x.Id == s.Id);
                    if (
                        d.Servers.Any(x =>
                            x.Id != s.Id
                            && x.Name.Equals(s.Name, StringComparison.OrdinalIgnoreCase)
                        )
                    )
                        throw new InvalidDataException("Servername ist bereits vergeben.");
                    History(s, i < 0 ? "Server angelegt" : "Server bearbeitet");
                    if (i < 0)
                        d.Servers.Add(s);
                    else
                        d.Servers[i] = s;
                    Broker.RevokeServer(s.Id);
                    return s.Id;
                });
            case "archive-server":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "id"));
                    s.Archived = !s.Archived;
                    History(s, s.Archived ? "Server archiviert" : "Server wiederhergestellt");
                    Broker.RevokeServer(s.Id);
                    return true;
                });
            case "favorite":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "id"));
                    s.Favorite = !s.Favorite;
                    return true;
                });
            case "save-note":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    var n = D<Note>(a, "note");
                    n.Date = DateTime.Today.ToString("yyyy-MM-dd");
                    var i = s.Notes.FindIndex(x => x.Id == n.Id);
                    if (i < 0)
                        s.Notes.Add(n);
                    else
                        s.Notes[i] = n;
                    History(s, "Notiz gespeichert: " + n.Title);
                    return n.Id;
                });
            case "archive-note":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    var n = s.Notes.Single(n => n.Id == S(a, "id"));
                    n.Archived = !n.Archived;
                    History(s, "Notizarchiv geändert: " + n.Title);
                    return true;
                });
            case "attach":
                return Workspace.Change(d =>
                {
                    var path = S(a, "path");
                    CryptoStore.SafePath(path);
                    if (new FileInfo(path).Length is <= 0 or > 5_000_000)
                        throw new InvalidDataException("Anhang darf höchstens 5 MB groß sein.");
                    var n = Find(d, S(a, "serverId")).Notes.Single(n => n.Id == S(a, "noteId"));
                    var id = Guid.NewGuid().ToString("N");
                    var bytes = File.ReadAllBytes(path);
                    d.Attachments[id] = new(Path.GetFileName(path), bytes);
                    n.Attachments.Add(new(id, Path.GetFileName(path), bytes.Length));
                    return id;
                });
            case "export-attachment":
                CryptoStore.WriteAtomic(
                    S(a, "path"),
                    Workspace.Read(d => d.Attachments[S(a, "id")].Content)
                );
                return true;
            case "remove-attachment":
                return Workspace.Change(d =>
                {
                    var id = S(a, "id");
                    foreach (var s in d.Servers)
                    foreach (var n in s.Notes)
                        n.Attachments.RemoveAll(x => x.Id == id);
                    d.Attachments.Remove(id);
                    return true;
                });
            case "save-repository":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    var r = D<Repository>(a, "repository");
                    var i = s.Repositories.FindIndex(x => x.Id == r.Id);
                    if (i < 0)
                        s.Repositories.Add(r);
                    else
                        s.Repositories[i] = r;
                    History(s, "Git-Zuordnung gespeichert: " + r.Name);
                    Broker.RevokeServer(s.Id);
                    return r.Id;
                });
            case "remove-repository":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    s.Repositories.RemoveAll(r => r.Id == S(a, "id"));
                    foreach (var c in d.Credentials.Where(c => c.ServerId == s.Id && c.RepositoryId == S(a, "id")))
                        c.RepositoryId = "";
                    Broker.RevokeServer(s.Id);
                    History(s, "Git-Zuordnung entfernt");
                    return true;
                });
            case "generate-password":
                return new
                {
                    password = PasswordGenerator.Generate(a),
                    requestId = a.TryGetProperty("requestId", out var requestId)
                        ? requestId.GetUInt64()
                        : 0UL,
                };
            case "save-vnc-profile":
            {
                var result = Workspace.Change(d =>
                {
                    var server = Find(d, S(a, "id"));
                    var profile = D<VncProfile>(a, "profile");
                    if (
                        profile.CredentialId.Length > 0
                        && !d.Credentials.Any(c =>
                            c.Id == profile.CredentialId
                            && c.ServerId == server.Id
                            && c.Kind == "password"
                        )
                    )
                        throw new InvalidDataException("Ein Passwort dieses Servers auswählen.");
                    if (
                        profile.Transport == "ssh"
                        && !d.Servers.Any(s =>
                            s.Id == (profile.GatewayId.Length == 0 ? server.Id : profile.GatewayId)
                            && s.Protocol == "SSH"
                            && !s.Archived
                        )
                    )
                        throw new InvalidDataException("Aktiven SSH-Gateway auswählen.");
                    server.Vnc = profile;
                    return true;
                });
                Remote.ProfileChanged(S(a, "id"));
                return result;
            }
            case "save-credential":
                return Workspace.Change(d =>
                {
                    var c = D<Credential>(a, "credential");
                    var i = d.Credentials.FindIndex(x => x.Id == c.Id);
                    if (i >= 0 && c.Secret.Length == 0)
                        c.Secret = d.Credentials[i].Secret;
                    if (c.ServerId.Length > 0)
                    {
                        var s = Find(d, c.ServerId);
                        if (
                            c.RepositoryId.Length > 0
                            && !s.Repositories.Any(r => r.Id == c.RepositoryId)
                        )
                            throw new InvalidDataException(
                                "Repository gehört nicht zum ausgewählten Server."
                            );
                    }
                    if (i < 0)
                        d.Credentials.Add(c);
                    else
                        d.Credentials[i] = c;
                    return c.Id;
                });
            case "reveal-credential":
                return Workspace.Read(d => d.Credentials.Single(c => c.Id == S(a, "id")).Secret);
            case "delete-credential":
                return Workspace.Change(d => d.Credentials.RemoveAll(c => c.Id == S(a, "id")));
            case "assign-key":
                return Workspace.Change(d =>
                {
                    var key = d.Keys.Single(k => k.Id == S(a, "keyId"));
                    var server = Find(d, S(a, "serverId"));
                    var remove = B(a, "remove");
                    if (!remove && (key.Archived || server.Archived))
                        throw new InvalidDataException("Aktiven Server und Schlüssel auswählen.");
                    var repositoryId = S(a, "repositoryId");
                    if (repositoryId.Length == 0)
                    {
                        CheckExpectedKey(a, server.KeyId);
                        if (!remove || server.KeyId == key.Id)
                            server.KeyId = remove ? "" : key.Id;
                    }
                    else
                    {
                        var repository = server.Repositories.Single(r => r.Id == repositoryId);
                        CheckExpectedKey(a, repository.KeyId);
                        if (!remove || repository.KeyId == key.Id)
                            repository.KeyId = remove ? "" : key.Id;
                    }
                    Broker.RevokeServer(server.Id);
                    History(
                        server,
                        remove
                            ? "Schlüsselzuordnung gelöst"
                            : "SSH-Schlüssel zugeordnet: " + key.Name
                    );
                    return true;
                });
            case "generate-key":
            {
                var (key, material) = Keys.Generate(S(a, "name"));
                return SaveKey(key, material, a);
            }
            case "import-key":
            {
                var path = S(a, "path");
                CryptoStore.SafePath(path);
                if (new FileInfo(path).Length is <= 0 or > 1000000)
                    throw new InvalidDataException("Schlüsseldatei ist zu groß.");
                var text = File.ReadAllText(path);
                var material = text.Contains("PRIVATE KEY")
                    ? new KeyMaterial(text, S(a, "password"))
                    : null;
                var key = material is null
                    ? Keys.Public(text, S(a, "name", Path.GetFileName(path)))
                    : Keys.Parse(text, material.Passphrase, S(a, "name", Path.GetFileName(path)));
                return SaveKey(key, material, a);
            }
            case "save-key":
                return Workspace.Change(d =>
                {
                    var k = d.Keys.Single(k => k.Id == S(a, "id"));
                    k.Name = S(a, "name");
                    k.Purpose = S(a, "purpose");
                    return k.Id;
                });
            case "archive-key":
                return Workspace.Change(d =>
                {
                    var k = d.Keys.Single(k => k.Id == S(a, "id"));
                    k.Archived = !k.Archived;
                    Broker.RevokeAll();
                    return true;
                });
            case "delete-key":
                return Workspace.Change(d =>
                {
                    if (!B(a, "confirmed"))
                        throw new InvalidOperationException("Entfernen ausdrücklich bestätigen.");
                    var id = S(a, "id");
                    d.Keys.RemoveAll(k => k.Id == id);
                    d.PrivateKeys.Remove(id);
                    foreach (var s in d.Servers)
                    {
                        if (s.KeyId == id)
                            s.KeyId = "";
                        foreach (var r in s.Repositories)
                            if (r.KeyId == id)
                                r.KeyId = "";
                    }
                    Broker.RevokeAll();
                    return true;
                });
            case "rotate-key":
                return Workspace.Change(d =>
                {
                    var old = d.Keys.Single(k => k.Id == S(a, "id"));
                    var (k, m) = Keys.Generate(S(a, "name", old.Name + "-neu"));
                    d.Keys.Add(k);
                    d.PrivateKeys[k.Id] = m;
                    foreach (var s in d.Servers)
                    {
                        if (s.KeyId == old.Id)
                            s.KeyId = k.Id;
                        foreach (var r in s.Repositories)
                            if (r.KeyId == old.Id)
                                r.KeyId = k.Id;
                    }
                    old.Archived = true;
                    Broker.RevokeAll();
                    return k.Id;
                });
            case "export-public":
                CryptoStore.WriteAtomic(
                    S(a, "path"),
                    Encoding.UTF8.GetBytes(
                        Workspace.Read(d => d.Keys.Single(k => k.Id == S(a, "id")).PublicKey) + "\n"
                    )
                );
                return true;
            case "export-private-key":
            {
                var material = Workspace.Read(d =>
                    d.PrivateKeys.TryGetValue(S(a, "id"), out var key)
                        ? key
                        : throw new InvalidOperationException("Kein privater Schlüssel vorhanden.")
                );
                var expected = Workspace.Generation;
                var bytes = await Keys.ExportOpenSsh(material, S(a, "password"));
                try
                {
                    return Workspace.Read(d =>
                    {
                        if (Workspace.Generation != expected)
                            throw new InvalidOperationException("APP_LOCKED");
                        CryptoStore.WriteAtomic(S(a, "path"), bytes);
                        return true;
                    });
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(bytes);
                }
            }
            case "export-key":
            {
                var d = Workspace.Clone();
                var id = S(a, "id");
                var pack = new WorkspaceData { Keys = d.Keys.Where(k => k.Id == id).ToList() };
                if (B(a, "private") && d.PrivateKeys.TryGetValue(id, out var material))
                    pack.PrivateKeys[id] = material;
                CryptoStore.Export(pack, S(a, "path"), S(a, "password"));
                return true;
            }
            case "export-server":
            {
                var d = Workspace.Clone();
                var s = Find(d, S(a, "id"));
                var ids = s.Repositories.Select(r => r.KeyId).Append(s.KeyId).ToHashSet();
                var attachmentIds = s
                    .Notes.SelectMany(n => n.Attachments)
                    .Select(x => x.Id)
                    .ToHashSet();
                var pack = new WorkspaceData
                {
                    Servers = [s],
                    Keys = d.Keys.Where(k => ids.Contains(k.Id)).ToList(),
                    Attachments = d
                        .Attachments.Where(x => attachmentIds.Contains(x.Key))
                        .ToDictionary(),
                };
                if (B(a, "private"))
                {
                    pack.PrivateKeys = d.PrivateKeys.Where(x => ids.Contains(x.Key)).ToDictionary();
                    pack.Credentials = d.Credentials.Where(c => c.ServerId == s.Id).ToList();
                }
                CryptoStore.Export(pack, S(a, "path"), S(a, "password"));
                return true;
            }
            case "preview-import":
                return Preview(a, "import");
            case "apply-import":
                var previewId = S(a, "id");
                var entry = TakePreview(previewId, "import");
                var imported = Import(Json.Clone(entry.Data), entry.Revision, S(a, "mode", "copy"),
                    B(a, "confirmed"), S(a, "credentialMode", "keep"));
                previews.TryRemove(previewId, out _);
                return imported;
            case "import-ssh":
                return ImportSsh(S(a, "text"), B(a, "confirmed"));
            case "save-reminder":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    var r = D<Reminder>(a, "reminder");
                    var i = s.Reminders.FindIndex(x => x.Id == r.Id);
                    if (i < 0)
                        s.Reminders.Add(r);
                    else
                        s.Reminders[i] = r;
                    History(s, "Termin gespeichert: " + r.Title);
                    return r.Id;
                });
            case "complete-reminder":
                return Workspace.Change(d =>
                {
                    var s = Find(d, S(a, "serverId"));
                    var r = s.Reminders.Single(r => r.Id == S(a, "id"));
                    r.Done = true;
                    if (r.RepeatDays > 0)
                    {
                        r.Due = DateOnly
                            .FromDateTime(DateTime.Today)
                            .AddDays(r.RepeatDays)
                            .ToString("yyyy-MM-dd");
                        r.Done = false;
                    }
                    History(s, "Termin erledigt: " + r.Title);
                    return true;
                });
            case "delete-reminder":
                return Workspace.Change(d =>
                    Find(d, S(a, "serverId")).Reminders.RemoveAll(r => r.Id == S(a, "id"))
                );
            case "save-template":
                return Workspace.Change(d =>
                {
                    var s = Json.Clone(Find(d, S(a, "id")));
                    s.Id = Guid.NewGuid().ToString("N");
                    s.Name = S(a, "name");
                    s.Host = "";
                    s.Vnc = null;
                    s.KeyId = "";
                    s.Notes = [];
                    s.Repositories = [];
                    s.Reminders = [];
                    s.History = [];
                    s.Favorite = false;
                    s.Archived = false;
                    d.Templates.Add(s);
                    return s.Id;
                });
            case "delete-template":
                return Workspace.Change(d => d.Templates.RemoveAll(s => s.Id == S(a, "id")));
            case "backup":
                Workspace.ManualBackup(S(a, "path"), S(a, "password"), S(a, "backupContext"));
                return true;
            case "retry-backup":
                Workspace.RetryAutomaticBackups();
                return true;
            case "save-settings":
                return Workspace.Change(d =>
                {
                    Workspace.RequireBackupContext(S(a, "backupContext"));
                    var s = Json.Clone(d.Settings);
                    foreach (var field in a.GetProperty("settings").EnumerateObject())
                    {
                        switch (field.Name.ToLowerInvariant())
                        {
                            case "idleminutes":
                                s.IdleMinutes = field.Value.Deserialize<int>(Json.Options);
                                break;
                            case "backuphours":
                                s.BackupHours = field.Value.Deserialize<int>(Json.Options);
                                break;
                            case "backupretention":
                                s.BackupRetention = field.Value.Deserialize<int>(Json.Options);
                                break;
                            case "backupdirectory":
                                s.BackupDirectory = field.Value.GetString()
                                    ?? throw new InvalidDataException("Sicherungsverzeichnis muss Text sein.");
                                break;
                            case "backuppassphrase":
                                var password = field.Value.GetString()
                                    ?? throw new InvalidDataException("Sicherungs-Passphrase muss Text sein.");
                                if (password.Length > 0) s.BackupPassphrase = password;
                                break;
                            // Older forms send the entire snapshot or Settings object.
                            // Backup history belongs to the writer, including its scheduling timestamp.
                            case "lastbackup" or "lastbackuppath" or "lastautomaticbackup" or "lastbackupat" or "nextbackupat":
                                break;
                            default:
                                throw new InvalidDataException("Unbekannte Einstellung.");
                        }
                    }
                    var planChanged = !Organizer.Workspace.SameBackupPlan(s, d.Settings);
                    if (planChanged && s.BackupDirectory.Length > 0)
                    {
                        Validation.Password(s.BackupPassphrase);
                        if (!Path.IsPathFullyQualified(s.BackupDirectory))
                            throw new InvalidDataException(
                                "Absolutes Sicherungsverzeichnis wählen."
                            );
                        Workspace.CheckExportPath(s.BackupDirectory);
                    }
                    if (planChanged) s.LastAutomaticBackup = 0;
                    d.Settings = s;
                    return true;
                });
            case "host-scan":
                return await Broker.Scan(S(a, "id"));
            case "host-confirm":
                return Broker.Confirm(S(a, "scanId"), S(a, "fingerprint"), B(a, "confirmed"));
            case "ssh-open":
                return await Remote.OpenSsh(
                    S(a, "id"),
                    a.TryGetProperty("columns", out var columns) ? columns.GetInt32() : 120,
                    a.TryGetProperty("rows", out var rows) ? rows.GetInt32() : 36
                );
            case "ssh-resize":
                return Remote.Resize(a);
            case "ssh-io":
                return Remote.SshIo(a);
            case "vnc-open":
                return await Remote.OpenVnc(a);
            case "vnc-io":
                return Remote.VncIo(a);
            case "remote-close":
                Remote.Close(
                    S(a, "kind"),
                    a.TryGetProperty("sessionId", out _) ? S(a, "sessionId") : null
                );
                return true;
            case "ssh-test":
                return await Broker.Test(S(a, "id"));
            case "mcp-test":
                return await Broker.CheckClient(S(a, "id"));
            case "grant":
                return Broker.Grant(a);
            case "grant-catalog":
                return Broker.GrantCatalog(a);
            case "revoke":
                Broker.Revoke(S(a, "id"));
                return true;
            case "approve":
                Broker.Decide(S(a, "id"), B(a, "allow"));
                return true;
            case "export-inventory":
            {
                var d = Workspace.Clone();
                var inventory = new
                {
                    format = "it-organizer-recovery-inventory",
                    version = 1,
                    created = DateTimeOffset.UtcNow,
                    servers = d.Servers.Select(s => new
                    {
                        s.Name,
                        s.Host,
                        s.Port,
                        s.User,
                        s.Project,
                        s.Owner,
                        s.Network,
                        s.KeyId,
                    }),
                    keys = d.Keys.Select(k => new
                    {
                        k.Id,
                        k.Name,
                        k.Fingerprint,
                    }),
                    credentialNames = d.Credentials.Select(c => new
                    {
                        c.Name,
                        c.ServerId,
                        c.Kind,
                    }),
                    note = "Enthält keine Geheimnisse und ersetzt keine verschlüsselte Komplettsicherung.",
                };
                CryptoStore.WriteAtomic(
                    S(a, "path"),
                    Encoding.UTF8.GetBytes(Json.Write(inventory))
                );
                return true;
            }
            case "export-audit":
                CryptoStore.WriteAtomic(
                    S(a, "path"),
                    Encoding.UTF8.GetBytes(
                        Json.Write(
                            Workspace.Read(d =>
                                d.Audit.Where(x =>
                                        S(a, "id").Length == 0 || x.ServerId == S(a, "id")
                                    )
                                    .ToList()
                            )
                        )
                    )
                );
                return true;
            default:
                throw new InvalidOperationException("Unbekannte Aktion: " + method);
        }
    }

    static void CheckExpectedKey(JsonElement args, string currentKeyId)
    {
        if (args.TryGetProperty("expectedKeyId", out var expected)
            && (expected.ValueKind != JsonValueKind.String || expected.GetString() != currentKeyId))
            throw new InvalidOperationException(
                "Die Schlüsselzuordnung hat sich geändert. Bitte die aktuelle Zuordnung prüfen."
            );
    }

    object SaveKey(KeyRecord key, KeyMaterial? material, JsonElement args) =>
        Workspace.Change(d =>
        {
            var serverId = S(args, "serverId");
            var server = serverId.Length > 0 ? Find(d, serverId) : null;
            if (server is not null)
                CheckExpectedKey(args, server.KeyId);
            var existing = d.Keys.FirstOrDefault(k => k.Fingerprint == key.Fingerprint);
            if (existing is not null)
                key = existing;
            else
                d.Keys.Add(key);
            if (material is not null)
                d.PrivateKeys[key.Id] = material;
            if (server is not null)
            {
                server.KeyId = key.Id;
                History(server, "SSH-Schlüssel zugeordnet: " + key.Name);
                Broker.RevokeServer(server.Id);
            }
            return key.Id;
        });

    object Preview(JsonElement a, string kind)
    {
        lock (previewGate)
            return PreviewCore(a, kind);
    }

    object PreviewCore(JsonElement a, string kind)
    {
        var generation = Workspace.Generation;
        var revision = Workspace.CatalogRevision;
        var path = S(a, "path");
        CryptoStore.SafePath(path);
        WorkspaceData d;
        WorkspaceStore? device = null;
        if (new FileInfo(path).Length is <= 0 or > 64_000_000)
            throw new InvalidDataException("Datei ist leer oder zu groß.");
        using (var file = File.OpenRead(path))
        {
            var header = new byte[22];
            var count = file.Read(header);
            if (kind != "previous" && Encoding.ASCII.GetString(header, 0, count).StartsWith("age-encryption.org/"))
                d = LegacyImport.Read(path, S(a, "password"));
            else
            {
                var envelope = CryptoStore.Read(path);
                var key = CryptoStore.Derive(S(a, "password"), envelope.Salt);
                try
                {
                    if (kind == "previous")
                    {
                        device = CryptoStore.DecryptStore(envelope, key);
                        Workspace.ValidateRecoveryFiles(device);
                        d = device.Local;
                    }
                    else
                        d = CryptoStore.Decrypt(envelope, key);
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(key);
                }
            }
        }
        if (generation != Workspace.Generation)
            throw new InvalidOperationException("APP_LOCKED");
        if (revision != Workspace.CatalogRevision)
            throw new InvalidOperationException("Der Zielbestand hat sich geändert. Vorschau erneut öffnen.");
        previews.Clear();
        var id = Guid.NewGuid().ToString("N");
        previews[id] = new(d, device, revision, generation, Environment.TickCount64 + 300000, kind == "previous" ? "backup" : kind);
        return new
        {
            id,
            servers = d.Servers.Select(s => new { s.Id, s.Name }),
            keys = d.Keys.Count,
            privateKeys = d.PrivateKeys.Count,
            credentials = d.Credentials.Count,
            notes = d.Servers.Sum(s => s.Notes.Count),
            attachments = d.Attachments.Count,
            restoreImpact = kind == "import" ? null : Workspace.RestoreImpact(device, d),
            replaceImpact = kind == "import" && Workspace.Unlocked
                ? Workspace.Read(local => ServerPackageImport.ReplaceImpact(local, d)) : [],
            conflicts = Workspace.Unlocked
                ? Workspace.Read(local =>
                    ServerPackageImport.Match(local, d).Where(item => item.Existing is not null)
                        .Select(item => item.Source.Name)
                        .ToArray()
                )
                : [],
        };
    }

    PreviewEntry TakePreview(string id, string kind)
    {
        if (
            !previews.TryGetValue(id, out var p)
            || p.Kind != kind
            || p.Generation != Workspace.Generation
            || p.Expires < Environment.TickCount64
        )
            throw new InvalidOperationException("Vorschau ist abgelaufen. Datei erneut öffnen.");
        return p;
    }

    object Import(WorkspaceData incoming, long revision, string mode, bool confirmed, string credentialMode)
    {
        if (mode is not ("copy" or "replace" or "skip") || credentialMode is not ("keep" or "replace"))
            throw new InvalidDataException("Unbekannte Importoption.");
        if (mode == "replace" && !confirmed)
            throw new InvalidOperationException("Ersetzen ausdrücklich bestätigen.");

        void RequirePreviewRevision()
        {
            if (revision != Workspace.CatalogRevision)
                throw new InvalidOperationException("Der Bestand wurde seit der Vorschau geändert. Paket erneut prüfen.");
        }
        if (mode == "skip" && incoming.Servers.Count > 0 && Workspace.Read(d =>
        {
            RequirePreviewRevision();
            return ServerPackageImport.Match(d, incoming).All(item => item.Existing is not null);
        }))
            return new ServerPackageImport.Result(0, 0, incoming.Servers.Count);

        var result = Workspace.Change(d =>
        {
            RequirePreviewRevision();
            return ServerPackageImport.Apply(d, incoming, mode, credentialMode == "keep");
        });
        Broker.RevokeAll();
        return result;
    }

    object ImportSsh(string text, bool confirmed)
    {
        Validation.Text(text, 500000, "SSH-Konfiguration", true);
        var list = new List<Server>();
        Server? current = null;
        foreach (var line in text.Split('\n'))
        {
            var trimmed = line.Trim();
            if (trimmed.StartsWith('#') || trimmed.Length == 0)
                continue;
            var split = trimmed.Split([' ', '\t', '='], 2, StringSplitOptions.RemoveEmptyEntries);
            if (split.Length != 2)
                continue;
            var value = split[1].Trim().Trim('"');
            switch (split[0].ToLowerInvariant())
            {
                case "host":
                    current =
                        value.IndexOfAny(['*', '?', '!', ' ']) < 0
                            ? new Server
                            {
                                Name = value,
                                Host = value,
                                Source = "SSH-Konfiguration",
                            }
                            : null;
                    if (current is not null)
                        list.Add(current);
                    break;
                case "match":
                    current = null;
                    break;
                case "hostname":
                    if (current is not null)
                        current.Host = value;
                    break;
                case "user":
                    if (current is not null)
                        current.User = value;
                    break;
                case "port":
                    if (current is not null && int.TryParse(value, out int port))
                        current.Port = port;
                    break;
                case "identityfile":
                    if (current is not null)
                        current.Network += "Schlüsseldatei aus Import: " + value;
                    break;
            }
        }
        if (!confirmed)
            return new
            {
                servers = list,
                warnings = "Includes, Muster und ausführbare Direktiven werden nicht ausgeführt. Schlüsseldateien werden nicht importiert.",
            };
        return Workspace.Change(d =>
        {
            var serverMap = new Dictionary<string, string>();
            var credentialMap = new Dictionary<string, string>();
            var importedServers = new List<Server>();
            int added = 0;
            foreach (var s in list)
            {
                Validation.Target(s);
                if (
                    d.Servers.Any(x =>
                        x.Name == s.Name
                        || (x.Host == s.Host && x.Port == s.Port && x.User == s.User)
                    )
                )
                    continue;
                d.Servers.Add(s);
                added++;
            }
            return new { added };
        });
    }

    public void Tick()
    {
        foreach (var entry in previews)
            if (entry.Value.Expires <= Environment.TickCount64)
                previews.TryRemove(entry.Key, out _);
        Workspace.Tick();
        Workspace.PollTeam();
        Broker.Expire();
        Workspace.AutomaticBackups();
    }
}
