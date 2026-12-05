using System.Security.Cryptography;
using System.Text.Json;
using Organizer.Team;

namespace Organizer;

public sealed partial class Workspace
{
    async Task<(TeamProfile Profile, TeamState Base, WorkspaceData Before, WorkspaceData Mine, TeamState Latest, WorkspaceData Theirs)>
        ConflictData(Work work)
    {
        TeamProfile profile;
        lock (gate)
        {
            Current(work);
            if (selectedTeam is null) throw new InvalidOperationException("Gemeinsamen Arbeitsbereich auswählen.");
            profile = Json.Clone(Profile(selectedTeam.Profile));
            if (profile.Pending is not { Kind: "write" }) throw new InvalidOperationException("Kein Datenentwurf zum Vergleichen vorhanden.");
        }
        var original = JsonSerializer.Deserialize<TeamState>(ReadTeamFile(profile.Id, OutboxSuffix(profile.Pending, "base")), TeamJson.Options)
            ?? throw new InvalidDataException("Ausgangsstand des Entwurfs fehlt.");
        if (original.Id != profile.TeamId || original.Revision != profile.Pending.BaseRevision)
            throw new InvalidDataException("Ausgangsstand passt nicht zum Entwurf.");
        var before = await Decode(profile, original, work);
        var mine = await Decode(profile, original with { Ciphertext = ReadTeamFile(profile.Id, OutboxSuffix(profile.Pending, "draft"), 41_000_000) }, work);
        try
        {
            using var client = new TeamClient(profile.Address);
            var latest = await client.Get(profile.TeamId, profile.Token, work.Cancel);
            var theirs = await Decode(profile, latest, work);
            return (profile, original, before, mine, latest, theirs);
        }
        catch (Exception exception) { RecordTeamFailure(profile.Id, work, exception); throw; }
    }
    public async Task<object> CompareTeamDraft()
    {
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            var conflict = await ConflictData(work);
            var comparison = SharedMerge.Compare(conflict.Before, conflict.Mine, conflict.Theirs);
            var session = new ComparisonSession(Guid.NewGuid(), conflict.Profile.Id, work.Generation, conflict.Profile.Pending!.OperationId,
                conflict.Base.Revision, conflict.Latest.Revision, new TeamComparisonView(comparison));
            var page = ComparisonPage(session, 0, 0);
            lock (gate)
            {
                Current(work); CommitState(conflict.Profile.Id, conflict.Latest, conflict.Theirs, clearPending: false);
                comparisonSession = session;
                return page;
            }
        }
        finally { mutations.Release(); }
    }
    public async Task<object> ResolveTeamDraft(Guid pendingId, long remoteRevision, Dictionary<string, string> choices, bool confirmed, Guid? comparisonId = null)
    {
        if (!confirmed) throw new InvalidOperationException("Geprüfte Zusammenführung ausdrücklich übernehmen.");
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            if (comparisonId is { } id)
            {
                lock (gate)
                {
                    Current(work); var session = ComparisonFor(id);
                    pendingId = session.PendingId; remoteRevision = session.RemoteRevision; choices = session.View.Choices();
                }
            }
            var conflict = await ConflictData(work);
            if (conflict.Profile.Pending!.OperationId != pendingId || conflict.Latest.Revision != remoteRevision)
                throw new TeamFailure(412, "REVISION_CONFLICT", "Der Dienststand wurde erneut geändert. Vergleich aktualisieren; der Entwurf bleibt erhalten.");
            if (conflict.Latest.Members.Single(m => m.Id == conflict.Profile.MemberId).Role == TeamRole.Reader)
                throw new TeamFailure(403, "ROLE_REQUIRED", "Die Rolle Lesen darf keinen Entwurf übernehmen.");
            var merged = SharedMerge.Resolve(conflict.Before, conflict.Mine, conflict.Theirs, choices);
            var plain = JsonSerializer.SerializeToUtf8Bytes(SharedPayload.From(merged), Json.Options);
            byte[] cipher;
            try { cipher = await TeamCrypto.Encrypt(Recipients(conflict.Latest), plain, work.Cancel); }
            finally { CryptographicOperations.ZeroMemory(plain); }
            var pending = new TeamPending { Kind = "write", BaseRevision = conflict.Latest.Revision };
            lock (gate) { Current(work); PersistPending(conflict.Profile.Id, conflict.Latest, pending, cipher); }
            try { return await SendMemberChange(conflict.Profile, conflict.Latest, pending, cipher, work); }
            catch (Exception exception) { RecordTeamFailure(conflict.Profile.Id, work, exception); throw; }
        }
        finally { mutations.Release(); }
    }
}
