using System.Security.Cryptography;
using System.Text.Json;
using Organizer.Team;

namespace Organizer;

public sealed partial class Workspace
{
    sealed class TeamActive(Guid profile, TeamState state, string connection)
    {
        public Guid Profile { get; } = profile;
        public TeamState State { get; set; } = state;
        public string Connection { get; set; } = connection;
        public bool OfflineOnly { get; set; }
    }
    sealed record Work(int Generation, CancellationToken Cancel);
    sealed record EditExpectation(string ContextId, long Revision, string Token);
    sealed record EditBase(Guid Profile, int Generation, long Expires, TeamState State);
    sealed class Scope(Action dispose) : IDisposable { public void Dispose() => dispose(); }
    readonly AsyncLocal<EditExpectation?> editExpectation = new();
    readonly Dictionary<string, EditBase> editBases = [];
    TeamActive? selectedTeam;
    string? teamCryptoPath;
    int refreshingTeam;
    long nextTeamRefresh;
    AgeCrypto TeamCrypto => new(teamCryptoPath ?? Path.Combine(AppContext.BaseDirectory, "itop-team-crypto" + (OperatingSystem.IsWindows() ? ".exe" : "")));

    public void ConfigureTeamCrypto(string path) => teamCryptoPath = Path.GetFullPath(path);
    Work BeginWork() { lock (gate) { Require(); return new(generation, workStop.Token); } }
    void Current(Work work)
    {
        work.Cancel.ThrowIfCancellationRequested(); Require();
        if (work.Generation != generation) throw new InvalidOperationException("APP_CONTEXT_CHANGED");
    }
    TeamProfile Profile(Guid id) => store!.Teams.SingleOrDefault(p => p.Id == id)
        ?? throw new InvalidDataException("Lokaler Teamzugang wurde nicht gefunden.");
    string TeamPath(Guid id, string suffix) => Path.Combine(DirectoryPath, "team-" + id.ToString("N") + suffix);
    void WriteTeamFile(Guid id, string suffix, byte[] bytes) => CryptoStore.WriteAtomic(TeamPath(id, suffix), bytes);
    byte[] ReadTeamFile(Guid id, string suffix, int limit = 56_000_000)
    {
        var path = TeamPath(id, suffix); CryptoStore.SafePath(path);
        if (new FileInfo(path).Length > limit) throw new InvalidDataException("Lokale Teamdatei ist zu groß.");
        return File.ReadAllBytes(path);
    }
    static string CacheSuffix(TeamProfile profile) => profile.CacheHash.Length == 0 ? ".cache" : ".cache-" + profile.CacheHash;
    TeamState Cache(TeamProfile profile) => JsonSerializer.Deserialize<TeamState>(ReadTeamFile(profile.Id, CacheSuffix(profile)), TeamJson.Options)
        ?? throw new InvalidDataException("Lokaler Teamstand fehlt.");
    static string OutboxSuffix(TeamPending pending, string kind) => "." + kind + "-" + pending.OperationId.ToString("N");
    public IDisposable ExpectEdit(string context, long revision, string token = "")
    {
        var previous = editExpectation.Value;
        editExpectation.Value = new(context, revision, token);
        return new Scope(() => editExpectation.Value = previous);
    }
    public void RequireEditExpectation(string context, long revision, string token = "")
    {
        lock (gate)
        {
            Require();
            if (selectedTeam is null && (token.Length > 0 || context.Length > 0 && context != "local"))
                throw new TeamFailure(412, "REVISION_CONFLICT", "Der Arbeitsbereich wurde gewechselt. Entwurf im ursprünglichen Arbeitsbereich öffnen.");
            if (selectedTeam is { } active)
            {
                var lease = token.Length > 0 ? EditBaseFor(token) : null;
                if (context != active.Profile.ToString("N") || token.Length > 0 && (lease is null || lease.State.Revision != revision)
                    || token.Length == 0 && revision != active.State.Revision)
                    throw new TeamFailure(412, "REVISION_CONFLICT", "Der Ausgangsstand wurde geändert. Entwurf behalten und Änderungen vergleichen.");
            }
        }
    }
    EditBase? EditBaseFor(string token) => editBases.TryGetValue(token, out var lease) && lease.Generation == generation
        && lease.Profile == selectedTeam?.Profile && lease.Expires > Environment.TickCount64 ? lease : null;
    public object BeginTeamEdit(string context, long revision, long requestId)
    {
        lock (gate)
        {
            RequireEditExpectation(context, revision); DemandWritableTeam();
            if (selectedTeam is null) return new { editToken = "", contextId = "local", baseRevision = 0L, requestId };
            if (Profile(selectedTeam.Profile).Pending is not null || selectedTeam.Connection != "online")
                throw new InvalidOperationException("Vor einer neuen Bearbeitung den Teamvorgang prüfen und den Dienststand aktualisieren.");
            foreach (var id in editBases.Where(p => p.Value.Expires <= Environment.TickCount64).Select(p => p.Key).ToArray()) editBases.Remove(id);
            if (editBases.Count >= 4) throw new InvalidOperationException("Offene Bearbeitungen zuerst schließen.");
            var token = Guid.NewGuid().ToString("N");
            editBases.Add(token, new(selectedTeam.Profile, generation, Environment.TickCount64 + 3600000, selectedTeam.State));
            return new { editToken = token, contextId = context, baseRevision = revision, requestId };
        }
    }
    public void EndTeamEdit(string token) { lock (gate) editBases.Remove(token); }
    public bool Shared { get { lock (gate) return data is not null && selectedTeam is not null; } }
    public void DemandWritableTeam()
    {
        lock (gate)
        {
            Require(); if (selectedTeam is null) return;
            var profile = Profile(selectedTeam.Profile);
            if (profile.Revoked) throw new TeamFailure(401, "ACCESS_DENIED", "Teamzugang wurde entzogen.");
            if (selectedTeam.State.Members.Single(m => m.Id == profile.MemberId).Role == TeamRole.Reader)
                throw new TeamFailure(403, "ROLE_REQUIRED", "Die Rolle Lesen darf den gemeinsamen Bestand nicht ändern.");
        }
    }
    object Context()
    {
        var active = selectedTeam;
        var profile = active is null ? null : Profile(active.Profile);
        var role = active?.State.Members.SingleOrDefault(m => m.Id == profile!.MemberId)?.Role;
        return new
        {
            id = active?.Profile.ToString("N") ?? "local", shared = active is not null,
            name = active?.State.Name ?? "Lokaler Bestand", revision = active?.State.Revision ?? 0,
            memberId = profile?.MemberId,
            connection = profile?.Revoked == true ? "revoked" : active?.Connection ?? "local",
            role = role?.ToString().ToLowerInvariant() ?? "admin", pending = profile?.Pending?.Kind ?? "",
            conflict = profile?.Pending?.Conflict == true,
            pendingDetails = profile?.Pending is { } pending ? new { pending.Kind, pending.TargetId, pending.Name, role = pending.Role.ToString().ToLowerInvariant(), pending.Recipient, pending.BaseRevision, pending.ExpiresAt } : null,
            readOnly = profile?.Revoked == true || profile?.Pending is not null || role == TeamRole.Reader || active is { Connection: not "online" },
            profiles = store!.Teams.Select(p => new
            {
                id = p.Id.ToString("N"), teamId = p.TeamId, p.Name, p.MemberName, p.Address, p.Recipient,
                p.Joined, p.Revoked, pending = p.Pending?.Kind ?? "", pendingInventory = p.Pending?.InventoryDigest is { Length: > 0 },
                cached = File.Exists(TeamPath(p.Id, CacheSuffix(p))),
            }).ToArray(),
            members = (active?.State.Members ?? []).Select(m => new { m.Id, m.Name, role = m.Role.ToString().ToLowerInvariant(), m.Recipient }).ToArray(),
            invitations = (active?.State.Invitations ?? []).Select(i => new { i.Id, i.Name, role = i.Role.ToString().ToLowerInvariant(), i.Recipient, i.ExpiresAt }).ToArray(),
        };
    }
    void SavePersonal(WorkspaceData draft)
    {
        var next = Json.Clone(store!);
        var planChanged = draft.Settings.BackupDirectory != data!.Settings.BackupDirectory
            || draft.Settings.BackupPassphrase != data.Settings.BackupPassphrase;
        if (selectedTeam is null) next.Local = draft;
        else
        {
            next.Local.Settings.IdleMinutes = draft.Settings.IdleMinutes;
            var profile = next.Teams.Single(p => p.Id == selectedTeam.Profile);
            profile.BackupSettings = Json.Clone(draft.Settings);
            profile.HostPins = Json.Clone(draft.HostPins); profile.Audit = Json.Clone(draft.Audit);
        }
        SaveStore(next); data = draft; catalogRevision++;
        if (planChanged) backupFailures.Remove(BackupId(selectedTeam?.Profile));
    }
    T ChangeCore<T>(Func<WorkspaceData, T> action)
    {
        var work = BeginWork(); mutations.Wait(work.Cancel);
        try
        {
            TeamProfile? profile; TeamState? state; TeamState? encryptionState; WorkspaceData draft; T result;
            TeamState? leasedState = null; WorkspaceData? leasedData = null;
            byte[]? before = null; byte[]? after = null;
            try
            {
                lock (gate)
                {
                    Current(work);
                    if (editExpectation.Value is { } initial)
                    {
                        RequireEditExpectation(initial.ContextId, initial.Revision, initial.Token);
                        leasedState = initial.Token.Length > 0 ? EditBaseFor(initial.Token)?.State : null;
                    }
                    profile = selectedTeam is null ? null : Json.Clone(Profile(selectedTeam.Profile));
                }
                if (leasedState is not null) leasedData = Decode(profile!, leasedState, work).GetAwaiter().GetResult();
                lock (gate)
                {
                    Current(work);
                    profile = selectedTeam is null ? null : Json.Clone(Profile(selectedTeam.Profile));
                    state = leasedState ?? selectedTeam?.State;
                    encryptionState = selectedTeam?.State;
                    if (editExpectation.Value is { } expected)
                        RequireEditExpectation(expected.ContextId, expected.Revision, expected.Token);
                    draft = Json.Clone(leasedData ?? data!);
                    if (leasedData is not null)
                    {
                        draft.Settings = Json.Clone(data!.Settings); draft.HostPins = Json.Clone(data.HostPins); draft.Audit = Json.Clone(data.Audit);
                    }
                    result = action(draft); Validation.Check(draft);
                    if (profile is null) { SavePersonal(draft); return result; }
                    before = JsonSerializer.SerializeToUtf8Bytes(SharedPayload.From(leasedData ?? data!), Json.Options);
                    after = JsonSerializer.SerializeToUtf8Bytes(SharedPayload.From(draft), Json.Options);
                    if (before.AsSpan().SequenceEqual(after))
                    {
                        var personal = Json.Clone(data!); personal.Settings = draft.Settings; personal.HostPins = draft.HostPins; personal.Audit = draft.Audit;
                        SavePersonal(personal); return result;
                    }
                    if (profile.Revoked) throw new TeamFailure(401, "ACCESS_DENIED", "Teamzugang wurde entzogen.");
                    var member = selectedTeam!.State.Members.Single(m => m.Id == profile.MemberId);
                    if (member.Role == TeamRole.Reader) throw new TeamFailure(403, "ROLE_REQUIRED", "Die Rolle Lesen darf den gemeinsamen Bestand nicht ändern.");
                    if (profile.Pending is not null) throw new InvalidOperationException("Zuerst den unbestätigten Teamvorgang vergleichen oder erneut prüfen.");
                    if (selectedTeam!.Connection != "online") throw new InvalidOperationException("Offline-Kopie: vor Änderungen den Dienststand aktualisieren.");
                }
                var cipher = TeamCrypto.Encrypt(Recipients(encryptionState!), after!, work.Cancel).GetAwaiter().GetResult();
                var pending = new TeamPending { Kind = "write", BaseRevision = state!.Revision };
                lock (gate)
                {
                    Current(work);
                    PersistPending(profile!.Id, state, pending, cipher);
                    if (editExpectation.Value is { } edited) editBases.Remove(edited.Token);
                }
                try
                {
                    using var client = new TeamClient(profile!.Address);
                    var receipt = client.Write(profile.TeamId, profile.Token, pending.BaseRevision, new(pending.OperationId, cipher), work.Cancel).GetAwaiter().GetResult();
                    var committed = state with { Revision = receipt.Revision, Ciphertext = cipher, Invitations = encryptionState!.Invitations, ServerTime = encryptionState.ServerTime };
                    lock (gate) { Current(work); CommitState(profile.Id, committed, draft, clearPending: true); }
                    return result;
                }
                catch (Exception exception)
                {
                    RecordTeamFailure(profile!.Id, work, exception);
                    throw;
                }
            }
            finally
            {
                if (before is not null) CryptographicOperations.ZeroMemory(before);
                if (after is not null) CryptographicOperations.ZeroMemory(after);
            }
        }
        finally { mutations.Release(); }
    }
    static string[] Recipients(TeamState state) => state.Members.Select(m => m.Recipient)
        .Concat(state.Invitations.Where(i => i.ExpiresAt > state.ServerTime).Select(i => i.Recipient)).Distinct().ToArray();
    static void ValidateTeamState(TeamProfile profile, TeamState state)
    {
        if (state.Id != profile.TeamId || state.Revision < 1 || state.Members is not { Length: >= 1 and <= 64 }
            || state.Ciphertext is null || state.Invitations is not { Length: <= 64 } || state.Members.Select(m => m.Id).Distinct().Count() != state.Members.Length
            || !state.Members.Any(m => m.Id == profile.MemberId && m.Recipient == profile.Recipient))
            throw new InvalidDataException("Teamstand passt nicht zur bestätigten Mitgliedschaft.");
    }
    Task<WorkspaceData> Decode(TeamProfile profile, TeamState state, Work work)
    {
        ValidateTeamState(profile, state);
        return DecodePayload(profile, state.Ciphertext, work.Cancel);
    }
    async Task<WorkspaceData> DecodePayload(TeamProfile profile, byte[] cipher, CancellationToken cancel)
    {
        var plain = await TeamCrypto.Decrypt(profile.Identity, cipher, cancel);
        try
        {
            return (JsonSerializer.Deserialize<SharedPayload>(plain, Json.Options)
                ?? throw new InvalidDataException("Gemeinsamer Bestand fehlt.")).ToData();
        }
        finally { CryptographicOperations.ZeroMemory(plain); }
    }
    // Called under gate, after service acknowledgement and content validation.
    void CommitState(Guid profileId, TeamState state, WorkspaceData content, bool clearPending)
    {
        var next = Json.Clone(store!); var profile = next.Teams.Single(p => p.Id == profileId);
        if (selectedTeam?.Profile == profileId && state.Revision < selectedTeam.State.Revision)
            throw new InvalidDataException("Der Dienst hat einen älteren Stand geliefert. Wiederherstellung ausdrücklich prüfen.");
        profile.Name = state.Name; profile.MemberName = state.Members.Single(m => m.Id == profile.MemberId).Name;
        profile.Joined = true; profile.Revoked = false;
        if (clearPending && profile.Pending is { Kind: "invite" } invitation)
        {
            profile.IssuedInvitations.RemoveAll(i => i.Id == invitation.TargetId);
            profile.IssuedInvitations.Add(new() { Id = invitation.TargetId, Token = invitation.InvitationToken });
        }
        profile.IssuedInvitations.RemoveAll(i => !state.Invitations.Any(p => p.Id == i.Id));
        if (clearPending) { profile.Pending = null; comparisonSession = null; }
        var cacheBytes = JsonSerializer.SerializeToUtf8Bytes(state, TeamJson.Options);
        profile.CacheHash = Convert.ToHexStringLower(SHA256.HashData(cacheBytes));
        WriteTeamFile(profileId, CacheSuffix(profile), cacheBytes);
        SaveStore(next);
        if (selectedTeam?.Profile == profileId)
        {
            content.HostPins = Json.Clone(profile.HostPins); content.Audit = Json.Clone(profile.Audit);
            content.Settings = TeamSettings(profile);
            selectedTeam.State = state; selectedTeam.Connection = "online"; selectedTeam.OfflineOnly = false; data = content;
        }
        catalogRevision++;
    }
    void RecordTeamFailure(Guid id, Work work, Exception exception)
    {
        bool revoke = false;
        lock (gate)
        {
            if (data is null || generation != work.Generation || work.Cancel.IsCancellationRequested) return;
            var next = Json.Clone(store!); var profile = next.Teams.Single(p => p.Id == id);
            if (exception is TeamFailure { Status: 412 } && profile.Pending is { } pending) pending.Conflict = true;
            if (exception is TeamFailure { Status: 401 } && profile.Joined) { profile.Revoked = true; revoke = true; }
            SaveStore(next);
            if (selectedTeam?.Profile == id) selectedTeam.Connection = revoke ? "revoked" : exception is TeamFailure { Status: 412 } ? "conflict" : "offline";
            catalogRevision++;
            if (revoke) { generation++; editBases.Clear(); comparisonSession = null; }
        }
        if (revoke) ContextChanged?.Invoke();
    }
    public async Task<object> PrepareTeam()
    {
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            var identity = await TeamCrypto.Identity(work.Cancel);
            lock (gate)
            {
                Current(work);
                var profile = new TeamProfile { Identity = identity.Identity, Recipient = identity.Recipient, Token = TeamStoreToken(), BackupSettings = new Settings() };
                var next = Json.Clone(store!); next.Teams.Add(profile); SaveStore(next); catalogRevision++;
                return new { id = profile.Id.ToString("N"), profile.Recipient };
            }
        }
        finally { mutations.Release(); }
    }
    static string TeamStoreToken() => Convert.ToHexStringLower(RandomNumberGenerator.GetBytes(32));
    static string TokenHash(string token) => Convert.ToHexStringLower(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(token)));
    public async Task<object> CreateTeam(Guid profileId, string address, string name, string memberName, string bootstrap, bool shareLocal,
        InventorySelection? inventory = null, string inventoryDigest = "", bool confirmed = false)
    {
        address = TeamClient.ValidateAddress(address).AbsoluteUri;
        Validation.Text(name, 128, "Arbeitsbereich", true); Validation.Text(memberName, 128, "Mitglied", true);
        if (name.Any(char.IsControl) || memberName.Any(char.IsControl)) throw new InvalidDataException("Namen dürfen keine Steuerzeichen enthalten.");
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            TeamProfile profile; byte[] cipher;
            lock (gate)
            {
                Current(work); profile = Json.Clone(Profile(profileId));
                if (profile.Joined || profile.Pending is { Kind: not "create" }) throw new InvalidOperationException("Einen neuen vorbereiteten Zugang wählen.");
                if (inventory is not null || profile.Pending?.InventoryDigest is { Length: > 0 })
                {
                    if (!confirmed || shareLocal)
                        throw new InvalidOperationException("Die geprüfte Inventarfreigabe separat und ausdrücklich bestätigen.");
                    if (inventory is not null && profile.Pending is { } pending
                        && (pending.InventoryDigest.Length == 0 || pending.InventoryDigest != inventoryDigest))
                        throw new InvalidOperationException("Die vorbereitete Freigabe gehört zu einer anderen Auswahl.");
                }
                if (profile.Pending is not null && (profile.Address != address || profile.Name != name || profile.MemberName != memberName))
                    throw new InvalidOperationException("Unbestätigte Einrichtung mit denselben Angaben erneut prüfen.");
            }
            if (profile.Pending is null)
            {
                byte[] plain;
                lock (gate)
                {
                    Current(work);
                    var payload = inventory is null ? SharedPayload.From(shareLocal ? store!.Local : new WorkspaceData())
                        : ProjectInventory(profileId, inventory);
                    plain = JsonSerializer.SerializeToUtf8Bytes(payload, Json.Options);
                }
                try
                {
                    if (inventory is not null && Convert.ToHexStringLower(SHA256.HashData(plain)) != inventoryDigest)
                        throw new InvalidOperationException("Die Inventarvorschau passt nicht mehr zur Auswahl. Vorschau erneut prüfen.");
                    cipher = await TeamCrypto.Encrypt([profile.Recipient], plain, work.Cancel);
                }
                finally { CryptographicOperations.ZeroMemory(plain); }
                profile.Address = address; profile.Name = name; profile.MemberName = memberName; profile.TeamId = Guid.NewGuid();
                profile.Pending = new TeamPending { Kind = "create", InventoryDigest = inventory is null ? "" : inventoryDigest };
                lock (gate)
                {
                    Current(work); WriteTeamFile(profileId, OutboxSuffix(profile.Pending, "draft"), cipher);
                    var next = Json.Clone(store!); next.Teams[next.Teams.FindIndex(p => p.Id == profileId)] = profile; SaveStore(next); catalogRevision++;
                }
            }
            else cipher = ReadTeamFile(profileId, OutboxSuffix(profile.Pending, "draft"), 41_000_000);
            using var client = new TeamClient(address);
            var state = await client.Create(new(profile.TeamId, name, profile.MemberId, memberName, profile.Recipient, TokenHash(profile.Token), cipher), bootstrap, work.Cancel);
            var content = await Decode(profile, state, work);
            lock (gate) { Current(work); CommitState(profileId, state, content, clearPending: true); return Context(); }
        }
        finally { mutations.Release(); }
    }
    public sealed record InvitationCode(string Address, Guid TeamId, Guid InvitationId, string Token);
    static InvitationCode ReadInvitationCode(string invitationCode)
    {
        InvitationCode code;
        try { code = Json.Read<InvitationCode>(invitationCode); }
        catch (JsonException) { throw new InvalidDataException("Das Einladungsformat ist ungültig."); }
        _ = TeamClient.ValidateAddress(code.Address);
        if (code.TeamId == Guid.Empty || code.InvitationId == Guid.Empty || code.Token is not { Length: 64 } || !code.Token.All(Uri.IsHexDigit))
            throw new InvalidDataException("Einladung ist unvollständig.");
        return code;
    }
    public static object PreviewInvitation(string invitationCode, long requestId)
    {
        var code=ReadInvitationCode(invitationCode);
        return new { requestId, address=TeamClient.ValidateAddress(code.Address).AbsoluteUri,
            fingerprint=Convert.ToHexStringLower(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(invitationCode))) };
    }
    public async Task<object> JoinTeam(Guid profileId, string invitationCode)
    {
        var code=ReadInvitationCode(invitationCode);
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            TeamProfile profile;
            lock (gate)
            {
                Current(work); profile = Json.Clone(Profile(profileId));
                if (profile.Joined || profile.Pending is { Kind: not "join" }) throw new InvalidOperationException("Einen neuen vorbereiteten Zugang wählen.");
                if (profile.Pending is not null && (profile.Address != code.Address || profile.TeamId != code.TeamId || profile.Pending.TargetId != code.InvitationId || profile.Pending.InvitationToken != code.Token))
                    throw new InvalidOperationException("Unbestätigten Beitritt mit derselben Einladung erneut prüfen.");
                profile.Address = code.Address; profile.TeamId = code.TeamId;
                profile.Pending = new TeamPending { Kind = "join", TargetId = code.InvitationId, InvitationToken = code.Token };
                var next = Json.Clone(store!); next.Teams[next.Teams.FindIndex(p => p.Id == profileId)] = profile; SaveStore(next); catalogRevision++;
            }
            using var client = new TeamClient(code.Address);
            await client.Accept(code.TeamId, code.InvitationId, code.Token, new(profile.MemberId, TokenHash(profile.Token), profile.Recipient), work.Cancel);
            var state = await client.Get(code.TeamId, profile.Token, work.Cancel);
            var content = await Decode(profile, state, work);
            lock (gate) { Current(work); CommitState(profileId, state, content, clearPending: true); return Context(); }
        }
        finally { mutations.Release(); }
    }
    public async Task<object> SelectTeam(Guid? id, bool offline = false)
    {
        // Explicit context switches cancel in-flight writes before waiting for serialization.
        workStop.Cancel();
        lock (gate) { Require(); workStop = new CancellationTokenSource(); generation++; editBases.Clear(); comparisonSession = null; }
        ContextChanged?.Invoke();
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            if (id is null)
            {
                lock (gate) { Current(work); selectedTeam = null; data = store!.Local; catalogRevision++; return Snapshot(); }
            }
            TeamProfile profile;
            lock (gate) { Current(work); profile = Json.Clone(Profile(id.Value)); }
            if (!profile.Joined) throw new InvalidOperationException("Einrichtung oder Beitritt zuerst abschließen.");
            TeamState state;
            if (offline) state = Cache(profile);
            else
            {
                try { using var client = new TeamClient(profile.Address); state = await client.Get(profile.TeamId, profile.Token, work.Cancel); }
                catch (Exception exception) { RecordTeamFailure(profile.Id, work, exception); throw; }
            }
            var content = await Decode(profile, state, work);
            lock (gate)
            {
                Current(work); selectedTeam = new(profile.Id, state, offline ? "offline" : "online") { OfflineOnly = offline };
                if (!offline) CommitState(profile.Id, state, content, clearPending: false);
                else
                {
                    content.HostPins = Json.Clone(profile.HostPins); content.Audit = Json.Clone(profile.Audit);
                    content.Settings = TeamSettings(profile); data = content; catalogRevision++;
                }
                return Snapshot();
            }
        }
        finally { mutations.Release(); }
    }
    public async Task<object> RefreshTeam()
    {
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try { await RefreshCore(work); lock (gate) { Current(work); if (selectedTeam is not null) selectedTeam.OfflineOnly = false; return Snapshot(); } }
        finally { mutations.Release(); }
    }
    async Task RefreshCore(Work work)
    {
        TeamProfile profile;
        lock (gate) { Current(work); if (selectedTeam is null) return; profile = Json.Clone(Profile(selectedTeam.Profile)); }
        try
        {
            using var client = new TeamClient(profile.Address);
            var head = await client.Head(profile.TeamId, profile.Token, work.Cancel);
            lock (gate)
            {
                Current(work);
                if (selectedTeam is { } active && head.Revision == active.State.Revision)
                {
                    if (!head.Members.SequenceEqual(active.State.Members)) throw new InvalidDataException("Mitglieder wurden ohne neue Revision verändert.");
                    var changed = active.Connection != "online" || !head.Invitations.SequenceEqual(active.State.Invitations);
                    active.State = active.State with { Invitations = head.Invitations, ServerTime = head.ServerTime };
                    active.Connection = "online";
                    if (changed) catalogRevision++;
                    return;
                }
            }
            var state = await client.Get(profile.TeamId, profile.Token, work.Cancel);
            var content = await Decode(profile, state, work);
            lock (gate) { Current(work); CommitState(profile.Id, state, content, clearPending: false); }
        }
        catch (Exception exception) { RecordTeamFailure(profile.Id, work, exception); throw; }
    }
    public async Task VerifyTeamAccess()
    {
        lock (gate) { Require(); if (selectedTeam is null) return; }
        await RefreshTeam();
        lock (gate) { Require(); if (selectedTeam is not null && Profile(selectedTeam.Profile).Revoked) throw new InvalidOperationException("Teamzugang wurde entzogen."); }
    }
    public void DemandReadableTeam()
    {
        lock (gate) { Require(); if (selectedTeam is not null && Profile(selectedTeam.Profile).Revoked) throw new InvalidOperationException("Teamzugang wurde entzogen. Lokalen Bestand wählen oder neu beitreten."); }
    }
    public void PollTeam()
    {
        lock (gate)
        {
            if (data is null || selectedTeam is null || selectedTeam.OfflineOnly || Environment.TickCount64 < nextTeamRefresh || Interlocked.CompareExchange(ref refreshingTeam, 1, 0) != 0) return;
            nextTeamRefresh = Environment.TickCount64 + 5000;
        }
        _ = Task.Run(async () =>
        {
            try
            {
                var work = BeginWork();
                if (!await mutations.WaitAsync(0, work.Cancel)) return;
                try { await RefreshCore(work); }
                finally { mutations.Release(); }
            }
            catch (Exception) { }
            finally { Interlocked.Exchange(ref refreshingTeam, 0); }
        });
    }
}
